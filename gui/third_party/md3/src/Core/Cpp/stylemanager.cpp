#include "stylemanager.h"
#include <QCoreApplication>
#include <QGuiApplication>
#include <QSettings>
#include <QStyleHints>

// Material Color Utilities headers
#include "scheme/scheme_tonal_spot.h"
#include "cam/hct.h"

using namespace material_color_utilities;

StyleManager::StyleManager(QObject *parent)
    : QObject(parent)
    , m_isDarkTheme(true)
    , m_seedColor(QColor("#00D4B4"))
{
    QSettings settings("XPtera", "X-Ptera");
    if (settings.contains("theme/isDarkTheme")) {
        m_isDarkTheme = settings.value("theme/isDarkTheme", true).toBool();
    } else if (const QStyleHints *styleHints = QGuiApplication::styleHints()) {
        m_isDarkTheme = (styleHints->colorScheme() == Qt::ColorScheme::Dark);
    }

    const QString savedSeed = settings.value("theme/seedColor").toString();
    if (!savedSeed.isEmpty() && QColor::isValidColorName(savedSeed)) {
        m_seedColor = QColor(savedSeed);
    }
    updateScheme();

    m_persistTimer.setSingleShot(true);
    m_persistTimer.setInterval(250);
    connect(&m_persistTimer, &QTimer::timeout, this, &StyleManager::flushSeedPersistence);
    if (auto *app = QCoreApplication::instance()) {
        connect(app, &QCoreApplication::aboutToQuit, this, &StyleManager::flushSeedPersistence);
    }
}

StyleManager::~StyleManager()
{
    if (m_persistTimer.isActive()) {
        m_persistTimer.stop();
        flushSeedPersistence();
    }
}

void StyleManager::setPersistEnabled(bool enabled)
{
    if (m_persistEnabled == enabled)
        return;
    m_persistEnabled = enabled;
    if (!m_persistEnabled) {
        m_persistTimer.stop();
    }
    emit persistEnabledChanged();
}

bool StyleManager::isDarkTheme() const
{
    return m_isDarkTheme;
}

void StyleManager::setIsDarkTheme(bool isDark)
{
    if (m_isDarkTheme == isDark)
        return;

    m_isDarkTheme = isDark;
    if (m_persistEnabled) {
        QSettings settings("XPtera", "X-Ptera");
        settings.setValue("theme/isDarkTheme", m_isDarkTheme);
    }
    emit isDarkThemeChanged();
    if (m_isDarkTheme) {
        if (m_darkScheme.isEmpty()) {
            m_darkScheme = generateScheme(m_seedColor.rgba(), true);
            emit darkSchemeChanged();
        }
        m_currentScheme = m_darkScheme;
    } else {
        if (m_lightScheme.isEmpty()) {
            m_lightScheme = generateScheme(m_seedColor.rgba(), false);
            emit lightSchemeChanged();
        }
        m_currentScheme = m_lightScheme;
    }
    emit currentSchemeChanged();
}

QColor StyleManager::seedColor() const
{
    return m_seedColor;
}

void StyleManager::setSeedColor(const QColor &color)
{
    if (m_seedColor == color)
        return;

    m_seedColor = color;
    if (m_persistEnabled) {
        // Debounce Registry/ini writes during continuous HCT slider drags.
        m_persistTimer.start();
    }
    emit seedColorChanged();
    updateScheme();
}

void StyleManager::flushSeedPersistence()
{
    if (!m_persistEnabled)
        return;
    m_persistTimer.stop();
    QSettings settings("XPtera", "X-Ptera");
    settings.setValue("theme/seedColor", m_seedColor.name(QColor::HexRgb));
}

double StyleManager::hctHue() const
{
    Hct hct(m_seedColor.rgba());
    return hct.get_hue();
}

double StyleManager::hctChroma() const
{
    Hct hct(m_seedColor.rgba());
    return hct.get_chroma();
}

double StyleManager::hctTone() const
{
    Hct hct(m_seedColor.rgba());
    return hct.get_tone();
}

QVariantMap StyleManager::currentScheme() const
{
    return m_currentScheme;
}

QVariantMap StyleManager::lightScheme() const
{
    return m_lightScheme;
}

QVariantMap StyleManager::darkScheme() const
{
    return m_darkScheme;
}

void StyleManager::setSeedColorHct(double hue, double chroma, double tone)
{
    Hct hct(hue, chroma, tone);
    Argb argb = hct.ToInt();
    setSeedColor(QColor::fromRgba(argb));
}

void StyleManager::updateScheme()
{
    uint32_t argb = m_seedColor.rgba();
    m_lightScheme.clear();
    m_darkScheme.clear();

    if (m_isDarkTheme) {
        m_darkScheme = generateScheme(argb, true);
        m_currentScheme = m_darkScheme;
        emit darkSchemeChanged();
    } else {
        m_lightScheme = generateScheme(argb, false);
        m_currentScheme = m_lightScheme;
        emit lightSchemeChanged();
    }
    emit currentSchemeChanged();
}

static inline QColor toColor(Argb argb) {
    return QColor::fromRgba(argb);
}

QVariantMap StyleManager::generateScheme(uint32_t argb, bool isDark)
{
    const Hct seedHct(argb);
    const double seedHue = seedHct.get_hue();
    auto faintTint = [seedHue](double tone, double chroma) {
        return toColor(Hct(seedHue, chroma, tone).ToInt());
    };

    SchemeTonalSpot scheme(seedHct, isDark, 0.0);
    QVariantMap map;

    map["primary"] = toColor(scheme.GetPrimary());
    map["onPrimaryColor"] = toColor(scheme.GetOnPrimary());
    map["primaryContainer"] = toColor(scheme.GetPrimaryContainer());
    map["onPrimaryContainerColor"] = toColor(scheme.GetOnPrimaryContainer());
    map["secondary"] = toColor(scheme.GetSecondary());
    map["onSecondaryColor"] = toColor(scheme.GetOnSecondary());
    map["secondaryContainer"] = toColor(scheme.GetSecondaryContainer());
    map["onSecondaryContainerColor"] = toColor(scheme.GetOnSecondaryContainer());
    map["tertiary"] = toColor(scheme.GetTertiary());
    map["onTertiaryColor"] = toColor(scheme.GetOnTertiary());
    map["tertiaryContainer"] = toColor(scheme.GetTertiaryContainer());
    map["onTertiaryContainerColor"] = toColor(scheme.GetOnTertiaryContainer());
    map["error"] = toColor(scheme.GetError());
    map["onErrorColor"] = toColor(scheme.GetOnError());
    map["errorContainer"] = toColor(scheme.GetErrorContainer());
    map["onErrorContainerColor"] = toColor(scheme.GetOnErrorContainer());

    // Pure white / pure OLED black main canvas; whisper-faint theme tint on sidebar & cards
    map["background"] = isDark ? QColor("#000000") : QColor("#FFFFFF");
    map["onBackgroundColor"] = isDark ? QColor("#FFFFFF") : QColor("#111111");
    map["surface"] = isDark ? QColor("#000000") : QColor("#FFFFFF");
    map["onSurfaceColor"] = isDark ? QColor("#FFFFFF") : QColor("#111111");
    map["surfaceVariant"] = isDark ? faintTint(8.0, 3.5) : faintTint(97.0, 3.5);
    map["onSurfaceVariantColor"] = isDark ? QColor("#B0B0B0") : QColor("#565656");
    map["outline"] = isDark ? faintTint(30.0, 4.0) : faintTint(76.0, 4.0);
    map["outlineVariant"] = isDark ? faintTint(18.0, 4.5) : faintTint(90.5, 4.5);
    map["shadow"] = toColor(scheme.GetShadow());
    map["scrim"] = toColor(scheme.GetScrim());
    map["inverseSurface"] = isDark ? QColor("#FFFFFF") : QColor("#000000");
    map["inverseOnSurface"] = isDark ? QColor("#000000") : QColor("#FFFFFF");
    map["inversePrimary"] = toColor(scheme.GetInversePrimary());
    map["surfaceDim"] = isDark ? QColor("#000000") : QColor("#FFFFFF");
    map["surfaceBright"] = isDark ? QColor("#000000") : QColor("#FFFFFF");
    map["surfaceContainerLowest"] = isDark ? QColor("#000000") : QColor("#FFFFFF");
    map["surfaceContainerLow"] = isDark ? faintTint(5.5, 3.2) : faintTint(98.5, 3.2);
    map["surfaceContainer"] = isDark ? faintTint(7.5, 4.0) : faintTint(97.5, 4.0);
    map["surfaceContainerHigh"] = isDark ? faintTint(9.5, 5.2) : faintTint(96.0, 5.2);
    map["surfaceContainerHighest"] = isDark ? faintTint(14.5, 5.5) : faintTint(93.5, 5.5);

    return map;
}
