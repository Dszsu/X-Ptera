#include "stylemanager.h"
#include <QGuiApplication>
#include <QSettings>
#include <QStyleHints>

// Material Color Utilities headers
#include "scheme/scheme_vibrant.h"
#include "cam/hct.h"

using namespace material_color_utilities;

StyleManager::StyleManager(QObject *parent)
    : QObject(parent)
    , m_isDarkTheme(true)
    , m_seedColor(QColor("#00D4B4"))
{
    QSettings settings("YiLong16X", "ControlCenter");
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
}

void StyleManager::setPersistEnabled(bool enabled)
{
    if (m_persistEnabled == enabled)
        return;
    m_persistEnabled = enabled;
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
        QSettings settings("YiLong16X", "ControlCenter");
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
        QSettings settings("YiLong16X", "ControlCenter");
        settings.setValue("theme/seedColor", m_seedColor.name(QColor::HexRgb));
    }
    emit seedColorChanged();
    updateScheme();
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
    SchemeVibrant scheme(Hct(argb), isDark, 0.0);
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
    map["background"] = toColor(scheme.GetBackground());
    map["onBackgroundColor"] = toColor(scheme.GetOnBackground());
    map["surface"] = toColor(scheme.GetSurface());
    map["onSurfaceColor"] = toColor(scheme.GetOnSurface());
    map["surfaceVariant"] = toColor(scheme.GetSurfaceVariant());
    map["onSurfaceVariantColor"] = toColor(scheme.GetOnSurfaceVariant());
    map["outline"] = toColor(scheme.GetOutline());
    map["outlineVariant"] = toColor(scheme.GetOutlineVariant());
    map["shadow"] = toColor(scheme.GetShadow());
    map["scrim"] = toColor(scheme.GetScrim());
    map["inverseSurface"] = toColor(scheme.GetInverseSurface());
    map["inverseOnSurface"] = toColor(scheme.GetInverseOnSurface());
    map["inversePrimary"] = toColor(scheme.GetInversePrimary());
    map["surfaceDim"] = toColor(scheme.GetSurfaceDim());
    map["surfaceBright"] = toColor(scheme.GetSurfaceBright());
    map["surfaceContainerLowest"] = toColor(scheme.GetSurfaceContainerLowest());
    map["surfaceContainerLow"] = toColor(scheme.GetSurfaceContainerLow());
    map["surfaceContainer"] = toColor(scheme.GetSurfaceContainer());
    map["surfaceContainerHigh"] = toColor(scheme.GetSurfaceContainerHigh());
    map["surfaceContainerHighest"] = toColor(scheme.GetSurfaceContainerHighest());

    return map;
}
