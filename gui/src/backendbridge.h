#ifndef BACKENDBRIDGE_H
#define BACKENDBRIDGE_H

#include <QObject>
#include <QHash>
#include <QStringList>
#include <QThread>
#include <QVariant>
#include <atomic>
#include <cstdint>
#include <functional>
#include <memory>

class FfiWorker;
class QTimer;

class BackendBridge : public QObject
{
    Q_OBJECT
    // Identity & Connection
    Q_PROPERTY(bool ready READ ready NOTIFY settingsChanged)
    Q_PROPERTY(bool busy READ busy NOTIFY busyChanged)
    Q_PROPERTY(QString backend READ backend NOTIFY settingsChanged)
    Q_PROPERTY(QString cpuName READ cpuName NOTIFY settingsChanged)
    Q_PROPERTY(QString ecVersion READ ecVersion NOTIFY settingsChanged)
    Q_PROPERTY(QString ssid READ ssid NOTIFY settingsChanged)
    Q_PROPERTY(int skuId READ skuId NOTIFY settingsChanged)
    Q_PROPERTY(QString phase READ phase NOTIFY settingsChanged)
    Q_PROPERTY(bool dGpuOnline READ dGpuOnline NOTIFY settingsChanged)

    // Fast live telemetry (in-process zero-JSON FFI, split signals to minimize QML binding churn)
    Q_PROPERTY(QString mode READ mode NOTIFY modeStateChanged)
    Q_PROPERTY(bool quickCool READ quickCool NOTIFY modeStateChanged)
    Q_PROPERTY(int cpuTemperature READ cpuTemperature NOTIFY telemetryChanged)
    Q_PROPERTY(int cpuUtilization READ cpuUtilization NOTIFY telemetryChanged)
    Q_PROPERTY(bool cpuPowerAvailable READ cpuPowerAvailable NOTIFY telemetryChanged)
    Q_PROPERTY(double cpuPowerWatts READ cpuPowerWatts NOTIFY telemetryChanged)
    Q_PROPERTY(int cpuClockMhz READ cpuClockMhz NOTIFY telemetryChanged)
    Q_PROPERTY(int gpuTemperature READ gpuTemperature NOTIFY telemetryChanged)
    Q_PROPERTY(int cpuFan READ cpuFan NOTIFY telemetryChanged)
    Q_PROPERTY(int gpuFan READ gpuFan NOTIFY telemetryChanged)
    Q_PROPERTY(int cpuFanMax READ cpuFanMax NOTIFY gpuIdentityChanged)
    Q_PROPERTY(int gpuFanMax READ gpuFanMax NOTIFY gpuIdentityChanged)
    Q_PROPERTY(int batteryPercent READ batteryPercent NOTIFY powerStateChanged)
    Q_PROPERTY(bool acOnline READ acOnline NOTIFY powerStateChanged)
    Q_PROPERTY(bool chargeMode READ chargeMode NOTIFY powerStateChanged)
    Q_PROPERTY(bool gpuAvailable READ gpuAvailable NOTIFY gpuIdentityChanged)
    Q_PROPERTY(QString gpuName READ gpuName NOTIFY gpuIdentityChanged)
    Q_PROPERTY(double gpuPowerWatts READ gpuPowerWatts NOTIFY telemetryChanged)
    Q_PROPERTY(double gpuPowerLimitWatts READ gpuPowerLimitWatts NOTIFY gpuIdentityChanged)
    Q_PROPERTY(int gpuCoreClock READ gpuCoreClock NOTIFY telemetryChanged)
    Q_PROPERTY(int gpuMemClock READ gpuMemClock NOTIFY telemetryChanged)
    Q_PROPERTY(int gpuUtilization READ gpuUtilization NOTIFY telemetryChanged)
    Q_PROPERTY(QVariantList cpuTempHistory READ cpuTempHistory NOTIFY telemetryChanged)
    Q_PROPERTY(QVariantList gpuTempHistory READ gpuTempHistory NOTIFY telemetryChanged)

    // Settings (synced on startup, manual refresh, and after writes)
    Q_PROPERTY(int spl READ spl NOTIFY settingsChanged)
    Q_PROPERTY(int sppt READ sppt NOTIFY settingsChanged)
    Q_PROPERTY(int fppt READ fppt NOTIFY settingsChanged)
    Q_PROPERTY(int tjmax READ tjmax NOTIFY settingsChanged)
    Q_PROPERTY(bool tjmaxEnabled READ tjmaxEnabled NOTIFY settingsChanged)
    Q_PROPERTY(QVariantList fanCurve READ fanCurve NOTIFY settingsChanged)
    Q_PROPERTY(QString fanSensitivity READ fanSensitivity NOTIFY settingsChanged)
    Q_PROPERTY(QString batteryHealth READ batteryHealth NOTIFY settingsChanged)
    Q_PROPERTY(bool usbCharging READ usbCharging NOTIFY settingsChanged)
    Q_PROPERTY(bool autoPowerOn READ autoPowerOn NOTIFY settingsChanged)
    Q_PROPERTY(bool ecSleepEnabled READ ecSleepEnabled NOTIFY settingsChanged)
    Q_PROPERTY(int ecSleepDays READ ecSleepDays NOTIFY settingsChanged)
    Q_PROPERTY(QString gpuMode READ gpuMode NOTIFY settingsChanged)

    // Lighting & Keyboard locks
    Q_PROPERTY(bool lightEnabled READ lightEnabled NOTIFY settingsChanged)
    Q_PROPERTY(int lightBrightness READ lightBrightness NOTIFY settingsChanged)
    Q_PROPERTY(int lightRed READ lightRed NOTIFY settingsChanged)
    Q_PROPERTY(int lightGreen READ lightGreen NOTIFY settingsChanged)
    Q_PROPERTY(int lightBlue READ lightBlue NOTIFY settingsChanged)
    Q_PROPERTY(QString lightEffect READ lightEffect NOTIFY settingsChanged)
    Q_PROPERTY(bool lightColorSpecify READ lightColorSpecify NOTIFY settingsChanged)
    Q_PROPERTY(int lightSleepSeconds READ lightSleepSeconds NOTIFY settingsChanged)
    Q_PROPERTY(bool winKeyLocked READ winKeyLocked NOTIFY settingsChanged)
    Q_PROPERTY(bool fnKeyLocked READ fnKeyLocked NOTIFY settingsChanged)

    // Diagnostics & Compatibility Hints
    Q_PROPERTY(QString message READ message NOTIFY settingsChanged)
    Q_PROPERTY(QStringList log READ log NOTIFY logChanged)
    Q_PROPERTY(bool officialAppRunning READ officialAppRunning NOTIFY diagnosticsChanged)
    Q_PROPERTY(bool fanCurveTempsMalformed READ fanCurveTempsMalformed NOTIFY settingsChanged)
    Q_PROPERTY(bool fanCurveSpeedsMalformed READ fanCurveSpeedsMalformed NOTIFY settingsChanged)
    Q_PROPERTY(QString fanCurveAnomalyHint READ fanCurveAnomalyHint NOTIFY settingsChanged)
    Q_PROPERTY(bool osdEnabled READ osdEnabled NOTIFY osdEnabledChanged)
    Q_PROPERTY(bool autoStartEnabled READ autoStartEnabled NOTIFY autoStartEnabledChanged)
    Q_PROPERTY(bool bluetoothAvailable READ bluetoothAvailable NOTIFY deviceTogglesChanged)
    Q_PROPERTY(bool bluetoothEnabled READ bluetoothEnabled NOTIFY deviceTogglesChanged)
    Q_PROPERTY(bool touchpadAvailable READ touchpadAvailable NOTIFY deviceTogglesChanged)
    Q_PROPERTY(bool touchpadEnabled READ touchpadEnabled NOTIFY deviceTogglesChanged)
    Q_PROPERTY(bool cameraAvailable READ cameraAvailable NOTIFY deviceTogglesChanged)
    Q_PROPERTY(bool cameraEnabled READ cameraEnabled NOTIFY deviceTogglesChanged)
    Q_PROPERTY(bool numLockEnabled READ numLockEnabled NOTIFY deviceTogglesChanged)

public:
    explicit BackendBridge(QObject *parent = nullptr);
    ~BackendBridge() override;

    bool ready() const { return m_ready; }
    bool busy() const { return m_busy; }
    QString backend() const { return m_backend; }
    QString cpuName() const { return m_cpuName; }
    QString ecVersion() const { return m_ecVersion; }
    QString ssid() const { return m_ssid; }
    int skuId() const { return m_skuId; }
    QString phase() const { return m_phase; }
    bool dGpuOnline() const { return m_dGpuOnline; }

    QString mode() const { return m_mode; }
    bool quickCool() const { return m_quickCool; }
    int cpuTemperature() const { return m_cpuTemperature; }
    int cpuUtilization() const { return m_cpuUtilization; }
    bool cpuPowerAvailable() const { return m_cpuPowerAvailable; }
    double cpuPowerWatts() const { return m_cpuPowerWatts; }
    int cpuClockMhz() const { return m_cpuClockMhz; }
    int gpuTemperature() const { return m_gpuTemperature; }
    int cpuFan() const { return m_cpuFan; }
    int gpuFan() const { return m_gpuFan; }
    int cpuFanMax() const { return m_cpuFanMax; }
    int gpuFanMax() const { return m_gpuFanMax; }
    int batteryPercent() const { return m_batteryPercent; }
    bool acOnline() const { return m_acOnline; }
    bool chargeMode() const { return m_chargeMode; }
    bool gpuAvailable() const { return m_gpuAvailable; }
    QString gpuName() const { return m_gpuName; }
    double gpuPowerWatts() const { return m_gpuPowerWatts; }
    double gpuPowerLimitWatts() const { return m_gpuPowerLimitWatts; }
    int gpuCoreClock() const { return m_gpuCoreClock; }
    int gpuMemClock() const { return m_gpuMemClock; }
    int gpuUtilization() const { return m_gpuUtilization; }
    QVariantList cpuTempHistory() const { return m_cpuTempHistory; }
    QVariantList gpuTempHistory() const { return m_gpuTempHistory; }

    int spl() const { return m_spl; }
    int sppt() const { return m_sppt; }
    int fppt() const { return m_fppt; }
    int tjmax() const { return m_tjmax; }
    bool tjmaxEnabled() const { return m_tjmaxEnabled; }
    QVariantList fanCurve() const { return m_fanCurve; }
    QString fanSensitivity() const { return m_fanSensitivity; }
    QString batteryHealth() const { return m_batteryHealth; }
    bool usbCharging() const { return m_usbCharging; }
    bool autoPowerOn() const { return m_autoPowerOn; }
    bool ecSleepEnabled() const { return m_ecSleepEnabled; }
    int ecSleepDays() const { return m_ecSleepDays; }
    QString gpuMode() const { return m_gpuMode; }

    bool lightEnabled() const { return m_lightEnabled; }
    int lightBrightness() const { return m_lightBrightness; }
    int lightRed() const { return m_lightRed; }
    int lightGreen() const { return m_lightGreen; }
    int lightBlue() const { return m_lightBlue; }
    QString lightEffect() const { return m_lightEffect; }
    bool lightColorSpecify() const { return m_lightColorSpecify; }
    int lightSleepSeconds() const { return m_lightSleepSeconds; }
    bool winKeyLocked() const { return m_winKeyLocked; }
    bool fnKeyLocked() const { return m_fnKeyLocked; }

    QString message() const { return m_message; }
    QStringList log() const { return m_log; }
    bool officialAppRunning() const { return m_officialAppRunning; }
    bool fanCurveTempsMalformed() const { return m_fanCurveTempsMalformed; }
    bool fanCurveSpeedsMalformed() const { return m_fanCurveSpeedsMalformed; }
    QString fanCurveAnomalyHint() const { return m_fanCurveAnomalyHint; }
    bool osdEnabled() const { return m_osdEnabled; }
    bool autoStartEnabled() const { return m_autoStartEnabled; }
    bool bluetoothAvailable() const { return m_bluetoothAvailable; }
    bool bluetoothEnabled() const { return m_bluetoothEnabled; }
    bool touchpadAvailable() const { return m_touchpadAvailable; }
    bool touchpadEnabled() const { return m_touchpadEnabled; }
    bool cameraAvailable() const { return m_cameraAvailable; }
    bool cameraEnabled() const { return m_cameraEnabled; }
    bool numLockEnabled() const { return m_numLockEnabled; }

    Q_INVOKABLE void refresh();
    Q_INVOKABLE void refreshTelemetry(bool includeGpuDetail = true);
    Q_INVOKABLE void setPerformanceMode(const QString &mode);
    Q_INVOKABLE void setPowerLimits(int spl, int sppt, int fppt, int tjmax, bool tjmaxEnabled);
    Q_INVOKABLE void setQuickCool(bool enabled);
    Q_INVOKABLE void setBatteryHealth(const QString &mode);
    Q_INVOKABLE void setLight(bool enabled, int brightness, int red, int green, int blue,
                              const QString &effect, bool colorSpecify);
    Q_INVOKABLE void resetLight();
    Q_INVOKABLE void setLightSleepSeconds(int seconds);
    Q_INVOKABLE void setUsbCharging(bool enabled);
    Q_INVOKABLE void setWinKeyLock(bool enabled);
    Q_INVOKABLE void setFnKeyLock(bool enabled);
    Q_INVOKABLE void setAutoPowerOn(bool enabled);
    Q_INVOKABLE void setFanCurve(const QVariantList &curve);
    Q_INVOKABLE void repairFanCurve(const QVariantList &curve);
    Q_INVOKABLE void resetFanCurveDefault();
    Q_INVOKABLE void setFanSensitivity(const QString &mode);
    Q_INVOKABLE void setEcSleep(bool enabled, int days);
    Q_INVOKABLE void setGpuMode(const QString &mode);
    Q_INVOKABLE void restartSystem();
    Q_INVOKABLE void clearLog();
    Q_INVOKABLE void setOsdEnabled(bool enabled);
    Q_INVOKABLE void setAutoStartEnabled(bool enabled);
    Q_INVOKABLE void refreshSilent();
    Q_INVOKABLE void refreshDeviceToggles();
    Q_INVOKABLE void refreshCameraToggle();
    Q_INVOKABLE void setBluetoothEnabled(bool enabled);
    Q_INVOKABLE void setTouchpadEnabled(bool enabled);
    Q_INVOKABLE void setCameraEnabled(bool enabled);
    Q_INVOKABLE void setNumLockEnabled(bool enabled);

signals:
    void telemetryChanged();
    void modeStateChanged();
    void powerStateChanged();
    void gpuIdentityChanged();
    void settingsChanged();
    void busyChanged();
    void logChanged();
    void diagnosticsChanged();
    void osdEnabledChanged();
    void autoStartEnabledChanged();
    void deviceTogglesChanged();
    void iccExternalChanged();
    void powerResumeDetected();
    void toastRequested(const QString &text, bool isError);
    void modeOsdRequested(const QString &kind, const QString &mode, bool quickCool);

private:
    friend class FfiWorker;
    struct DeviceToggleGuard {
        std::atomic<uint64_t> latestSeq{0};
        int inflight = 0;
        qint64 holdUntilMs = 0;
        bool hasBaseline = false;
        bool baselineValue = false;

        bool isSettling(qint64 nowMs) const {
            return inflight > 0 || nowMs < holdUntilMs;
        }
    };

    struct OpKeyState {
        std::shared_ptr<std::atomic<uint64_t>> latestSeq = std::make_shared<std::atomic<uint64_t>>(0);
        int inflight = 0;
        std::function<void()> baselineRollback;
    };

    void setBusyCount(int delta);
    static bool isBatteryPerformanceMode(const QString &mode);
    static bool isAcPerformanceMode(const QString &mode);
    void applyPerformanceModeInternal(const QString &mode, bool showOsd);
    bool reconcileModeForPowerState(bool acOnline, bool chargeMode, bool powerTransition, bool chargeTransition, bool allowOsd);
    void emitModeOsd(const QString &kind, const QString &mode, bool quickCool);
    void handleHardwareModeEvent(uint32_t pmode, uint64_t eventWriteSeq);
    void handleExternalModeChange(uint8_t modeCode, bool quickCool, uint64_t polledWriteSeq);
    void handleNumLockEvent(bool enabled);
    void handleSysEvent(uint32_t kind, int32_t value);
    void dispatchDeviceToggle(DeviceToggleGuard &guard,
                              bool &stateMember,
                              bool *availMember,
                              bool enabled,
                              std::function<int(bool)> setFn,
                              std::function<int()> getFn,
                              int settleWaitMs,
                              qint64 holdAfterMs,
                              const QString &logTag,
                              const QString &failToast,
                              std::function<void(bool actual, bool baselineChanged)> onFinalSuccess = nullptr);
    void writeFanCurveInternal(const QVariantList &curve, bool repairSpeeds);
    void updateOfficialAppRunning(bool running);
    void updateFanCurveAnomalyState(bool logOnDetect);
    void dispatchOptimisticWrite(const QString &opKey,
                                 const QString &logLabel,
                                 std::function<void()> rollbackFn,
                                 std::function<int(void *, char **)> workerFn,
                                 bool resyncOnSuccess = false);
    void parseStatus(const QByteArray &output, bool pushHistory = true, bool logAnomaly = true);
    void parseTelemetry(const QByteArray &output);
    void applyCpuTelemetry(const QJsonObject &cpu);
    void applyGpuTelemetry(const QJsonObject &gpu);
    void pushTempHistory(int cpuTemp, int gpuTemp);
    void appendLog(const QString &message);

    QThread m_workerThread;
    FfiWorker *m_worker = nullptr;
    QTimer *m_powerSyncTimer = nullptr;
    int m_inflightWrites = 0;
    uint64_t m_writeSeq = 0;
    qint64 m_modeHoldUntilMs = 0;
    QHash<QString, OpKeyState> m_opKeys;
    std::atomic<bool> m_telemetryPending{false};
    std::atomic<bool> m_silentRefreshPending{false};
    std::atomic<bool> m_deviceTogglesPending{false};
    DeviceToggleGuard m_btGuard;
    DeviceToggleGuard m_tpGuard;
    DeviceToggleGuard m_camGuard;
    DeviceToggleGuard m_numGuard;
    qint64 m_lastOsdMs = 0;
    QString m_lastOsdKey;
    bool m_osdEnabled = true;
    bool m_autoStartEnabled = false;
    bool m_bluetoothAvailable = false;
    bool m_bluetoothEnabled = false;
    bool m_touchpadAvailable = false;
    bool m_touchpadEnabled = true;
    bool m_cameraAvailable = false;
    bool m_cameraEnabled = true;
    bool m_numLockEnabled = false;
    bool m_busy = false;
    bool m_ready = false;
    bool m_hasPowerState = false;
    bool m_isScreenshotMode = false;
    QString m_lastAcMode = QStringLiteral("Balanced");

    QString m_backend;
    QString m_cpuName;
    QString m_ecVersion;
    QString m_ssid;
    int m_skuId = 0;
    QString m_phase;
    bool m_dGpuOnline = false;

    QString m_mode;
    bool m_quickCool = false;
    int m_cpuTemperature = 0;
    int m_cpuUtilization = 0;
    bool m_cpuPowerAvailable = false;
    double m_cpuPowerWatts = 0.0;
    int m_cpuClockMhz = 0;
    int m_gpuTemperature = 0;
    int m_cpuFan = 0;
    int m_gpuFan = 0;
    int m_cpuFanMax = 0;
    int m_gpuFanMax = 0;
    int m_batteryPercent = 0;
    bool m_acOnline = true;
    bool m_chargeMode = true;
    bool m_gpuAvailable = false;
    QString m_gpuName;
    double m_gpuPowerWatts = 0.0;
    double m_gpuPowerLimitWatts = 0.0;
    int m_gpuCoreClock = 0;
    int m_gpuMemClock = 0;
    int m_gpuUtilization = 0;
    QVariantList m_cpuTempHistory;
    QVariantList m_gpuTempHistory;

    int m_spl = 65;
    int m_sppt = 65;
    int m_fppt = 85;
    int m_tjmax = 95;
    bool m_tjmaxEnabled = false;
    QVariantList m_fanCurve;
    QString m_fanSensitivity = "Default";
    QString m_batteryHealth = "Standard";
    bool m_usbCharging = false;
    bool m_autoPowerOn = false;
    bool m_ecSleepEnabled = false;
    int m_ecSleepDays = 3;
    QString m_gpuMode = "Hybrid";

    bool m_lightEnabled = false;
    int m_lightBrightness = 100;
    int m_lightRed = 38;
    int m_lightGreen = 167;
    int m_lightBlue = 145;
    QString m_lightEffect = "Always";
    bool m_lightColorSpecify = true;
    int m_lightSleepSeconds = 0;
    bool m_winKeyLocked = false;
    bool m_fnKeyLocked = false;

    QString m_message;
    QStringList m_log;
    bool m_officialAppRunning = false;
    bool m_fanCurveTempsMalformed = false;
    bool m_fanCurveSpeedsMalformed = false;
    QString m_fanCurveAnomalyHint;
    bool m_loggedCurveAnomaly = false;
};

#endif
