#ifndef DISPLAYCONTROLLER_H
#define DISPLAYCONTROLLER_H

#include <QObject>
#include <QStringList>
#include <QVariantList>
#include <array>
#include <cstdint>

class QNetworkAccessManager;
class QTimer;

struct ColorEnhancePreset {
    int brightness = 50;      // 30..100 (default 50 -> 1.0x)
    int temperature = 6500;   // 4000..20000 K
    double saturation = 1.0;  // 0.0..5.0
    double contrast = 1.0;    // 0.2..5.0
    double gamma = 1.0;       // 0.1..2.5
    int red = 128;            // 70..245 (default 128 -> 1.0x)
    int green = 128;
    int blue = 128;
};

class DisplayController : public QObject
{
    Q_OBJECT
    // Refresh rate & AC/DC auto-switching
    Q_PROPERTY(QVariantList refreshRates READ refreshRates NOTIFY refreshChanged)
    Q_PROPERTY(int currentRefreshRate READ currentRefreshRate NOTIFY refreshChanged)
    Q_PROPERTY(bool autoRefreshSwitch READ autoRefreshSwitch NOTIFY refreshChanged)

    // Color Enhancement (Gamma LUT, matching official ControlCenter 6 presets + 8 sliders)
    Q_PROPERTY(bool colorEnhanceSupported READ colorEnhanceSupported CONSTANT)
    Q_PROPERTY(bool colorEnhanceEnabled READ colorEnhanceEnabled NOTIFY colorChanged)
    Q_PROPERTY(int colorPresetIndex READ colorPresetIndex NOTIFY colorChanged)
    Q_PROPERTY(QStringList colorPresetNames READ colorPresetNames CONSTANT)
    Q_PROPERTY(int brightness READ brightness NOTIFY colorChanged)
    Q_PROPERTY(int temperature READ temperature NOTIFY colorChanged)
    Q_PROPERTY(double saturation READ saturation NOTIFY colorChanged)
    Q_PROPERTY(double contrast READ contrast NOTIFY colorChanged)
    Q_PROPERTY(double gamma READ gamma NOTIFY colorChanged)
    Q_PROPERTY(int red READ red NOTIFY colorChanged)
    Q_PROPERTY(int green READ green NOTIFY colorChanged)
    Q_PROPERTY(int blue READ blue NOTIFY colorChanged)

    // Color Calibration / ICC profiles
    Q_PROPERTY(QStringList iccProfileNames READ iccProfileNames NOTIFY iccChanged)
    Q_PROPERTY(QString activeIccProfile READ activeIccProfile NOTIFY iccChanged)
    Q_PROPERTY(QString factoryIccProfile READ factoryIccProfile NOTIFY iccChanged)
    Q_PROPERTY(bool calibrationActive READ calibrationActive NOTIFY iccChanged)
    Q_PROPERTY(bool calibrationBusy READ calibrationBusy NOTIFY iccChanged)
    Q_PROPERTY(bool canApplyCalibration READ canApplyCalibration NOTIFY iccChanged)
    Q_PROPERTY(QString biosSerial READ biosSerial CONSTANT)

public:
    explicit DisplayController(bool allowApplyOnStartup, QObject *parent = nullptr);

    QVariantList refreshRates() const { return m_refreshRates; }
    int currentRefreshRate() const { return m_currentRefreshRate; }
    bool autoRefreshSwitch() const { return m_autoRefreshSwitch; }

    bool colorEnhanceSupported() const { return m_colorEnhanceSupported; }
    bool colorEnhanceEnabled() const { return m_colorEnhanceEnabled; }
    int colorPresetIndex() const { return m_colorPresetIndex; }
    QStringList colorPresetNames() const;
    int brightness() const { return currentPreset().brightness; }
    int temperature() const { return currentPreset().temperature; }
    double saturation() const { return currentPreset().saturation; }
    double contrast() const { return currentPreset().contrast; }
    double gamma() const { return currentPreset().gamma; }
    int red() const { return currentPreset().red; }
    int green() const { return currentPreset().green; }
    int blue() const { return currentPreset().blue; }

    QStringList iccProfileNames() const { return m_iccNames; }
    QString activeIccProfile() const { return m_activeIccName; }
    QString factoryIccProfile() const { return m_factoryIccName; }
    bool calibrationActive() const { return m_calibrationActive; }
    bool calibrationBusy() const { return m_calibrationBusy; }
    bool canApplyCalibration() const;
    QString biosSerial() const { return m_biosSerial; }

    Q_INVOKABLE void refreshDisplayInfo();
    Q_INVOKABLE void setRefreshRate(int hz);
    Q_INVOKABLE void setAutoRefreshSwitch(bool enabled, bool currentAcOnline);

    Q_INVOKABLE void setColorEnhanceEnabled(bool enabled);
    Q_INVOKABLE void setColorPresetIndex(int index);
    Q_INVOKABLE void setColorParams(int brightness, int temperature, double saturation,
                                    double contrast, double gamma, int red, int green, int blue);
    Q_INVOKABLE void resetColorEnhance();

    Q_INVOKABLE void applyStandardCalibration();
    Q_INVOKABLE void applyFactoryCalibration();
    Q_INVOKABLE void applyIccProfileByIndex(int index);

    void handlePowerStateChanged(bool acOnline);
    void onPowerResume();

signals:
    void refreshChanged();
    void colorChanged();
    void iccChanged();
    void toastRequested(const QString &text, bool isError);

private:
    const ColorEnhancePreset &currentPreset() const;
    ColorEnhancePreset &currentPresetMut();
    void loadDefaultPresets();
    void loadPersistedSettings();
    void savePresets();
    void applyCurrentGamma();
    void restoreOriginalGamma();
    void applyAutoRefreshForPower(bool acOnline);
    int targetAutoRefreshRate(bool acOnline) const;
    int queryCurrentRefreshRateOnly() const;
    bool applyRefreshRateInternal(int hz, bool isAuto);
    void scheduleAutoRefreshRetry(int delayMs = -1);
    void queryIccProfiles();
    QString findFactoryProfilePath(QString *outName = nullptr) const;
    bool applyCalibrationFromPath(const QString &filePath, const QString &fileName);
    void fetchAndApplyOfficialCalibration();

    QVariantList m_refreshRates;
    int m_currentRefreshRate = 0;
    bool m_autoRefreshSwitch = true;
    bool m_allowAutoApply = true;
    bool m_lastKnownAcOnline = true;
    bool m_hasPowerState = false;
    QTimer *m_autoRefreshRetryTimer = nullptr;
    int m_autoRefreshRetryCount = 0;
    qint64 m_lastAutoApplyMs = 0;

    bool m_colorEnhanceSupported = true;
    bool m_colorEnhanceEnabled = false;
    int m_colorPresetIndex = 0;
    std::array<ColorEnhancePreset, 6> m_presets;
    bool m_hasOriginalRamp = false;
    std::array<uint16_t, 768> m_originalRamp{};

    QString m_biosSerial;
    QStringList m_iccNames;
    QStringList m_iccPaths;
    QString m_activeIccName;
    QString m_activeIccPath;
    QString m_factoryIccName;
    bool m_calibrationActive = false;
    bool m_calibrationBusy = false;
    QNetworkAccessManager *m_nam = nullptr;
};

#endif
