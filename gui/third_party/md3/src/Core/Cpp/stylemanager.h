#ifndef STYLEMANAGER_H
#define STYLEMANAGER_H

#include <QObject>
#include <QColor>
#include <QTimer>
#include <QVariantMap>
#include <QtQml/qqml.h>

class StyleManager : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON
    Q_PROPERTY(bool isDarkTheme READ isDarkTheme WRITE setIsDarkTheme NOTIFY isDarkThemeChanged)
    Q_PROPERTY(QColor seedColor READ seedColor WRITE setSeedColor NOTIFY seedColorChanged)
    Q_PROPERTY(bool persistEnabled READ persistEnabled WRITE setPersistEnabled NOTIFY persistEnabledChanged)
    Q_PROPERTY(double hctHue READ hctHue NOTIFY seedColorChanged)
    Q_PROPERTY(double hctChroma READ hctChroma NOTIFY seedColorChanged)
    Q_PROPERTY(double hctTone READ hctTone NOTIFY seedColorChanged)
    Q_PROPERTY(QVariantMap currentScheme READ currentScheme NOTIFY currentSchemeChanged)
    Q_PROPERTY(QVariantMap lightScheme READ lightScheme NOTIFY lightSchemeChanged)
    Q_PROPERTY(QVariantMap darkScheme READ darkScheme NOTIFY darkSchemeChanged)

public:
    explicit StyleManager(QObject *parent = nullptr);
    ~StyleManager() override;

    bool isDarkTheme() const;
    void setIsDarkTheme(bool isDark);

    QColor seedColor() const;
    void setSeedColor(const QColor &color);

    bool persistEnabled() const { return m_persistEnabled; }
    void setPersistEnabled(bool enabled);

    double hctHue() const;
    double hctChroma() const;
    double hctTone() const;

    QVariantMap currentScheme() const;
    QVariantMap lightScheme() const;
    QVariantMap darkScheme() const;

    Q_INVOKABLE void setSeedColorHct(double hue, double chroma, double tone);

signals:
    void isDarkThemeChanged();
    void seedColorChanged();
    void persistEnabledChanged();
    void currentSchemeChanged();
    void lightSchemeChanged();
    void darkSchemeChanged();

private:
    void updateScheme();
    void flushSeedPersistence();
    QVariantMap generateScheme(uint32_t argb, bool isDark);

    bool m_isDarkTheme;
    QColor m_seedColor;
    bool m_persistEnabled = true;
    QTimer m_persistTimer;
    QVariantMap m_currentScheme;
    QVariantMap m_lightScheme;
    QVariantMap m_darkScheme;
};

#endif // STYLEMANAGER_H
