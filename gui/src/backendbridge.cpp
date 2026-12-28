#include "backendbridge.h"

#include <QCoreApplication>
#include <QDateTime>
#include <QDir>
#include <QElapsedTimer>
#include <QFile>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLibrary>
#include <QMetaObject>
#include <QProcess>
#include <QSettings>
#include <QStandardPaths>
#include <QTimer>
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <vector>

#ifdef Q_OS_WINDOWS
#ifndef NOMINMAX
#define NOMINMAX
#endif
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#include <tlhelp32.h>
#endif

namespace {

struct XPteraTelemetryRaw {
    uint8_t performance_mode_code;
    uint8_t quick_cool;
    uint8_t cpu_temperature;
    uint8_t gpu_temperature;
    uint8_t battery_percent;
    uint8_t ac_online;
    uint8_t gpu_available;
    uint8_t gpu_utilization;
    uint8_t cpu_utilization;
    uint8_t cpu_power_available;
    uint16_t cpu_rpm;
    uint16_t gpu_rpm;
    uint16_t cpu_max_rpm;
    uint16_t gpu_max_rpm;
    uint8_t charge_mode;
    uint8_t _reserved_pad;
    uint32_t cpu_clock_mhz;
    uint32_t gpu_core_clock_mhz;
    uint32_t gpu_mem_clock_mhz;
    float cpu_power_watts;
    float gpu_power_watts;
    float gpu_power_limit_watts;
    char gpu_name[96];
};

static QString modeNameFromCode(uint8_t code)
{
    switch (code) {
    case 0: return QStringLiteral("Quiet");
    case 1: return QStringLiteral("Balanced");
    case 2: return QStringLiteral("Performance");
    case 3: return QStringLiteral("Custom");
    case 4: return QStringLiteral("QuietBattery");
    case 5: return QStringLiteral("BalancedBattery");
    default: return QString();
    }
}

static QString modeFamily(const QString &mode)
{
    if (mode == QLatin1String("Quiet") || mode == QLatin1String("QuietBattery")) {
        return QStringLiteral("quiet");
    }
    if (mode == QLatin1String("Balanced") || mode == QLatin1String("BalancedBattery")) {
        return QStringLiteral("balanced");
    }
    if (mode == QLatin1String("Performance")) {
        return QStringLiteral("performance");
    }
    if (mode == QLatin1String("Custom")) {
        return QStringLiteral("custom");
    }
    return mode.toLower();
}

using FnFreeString = void (*)(char *);
using FnOpen = void *(*)(char **);
using FnClose = void (*)(void *);
using FnJsonQuery = int (*)(void *, char **, char **);
using FnTelemetryRaw = int (*)(void *, bool, XPteraTelemetryRaw *, char **);
using FnPollModeFast = int (*)(void *, uint8_t *, uint8_t *);
using FnSetStr = int (*)(void *, const char *, char **);
using FnSetBool = int (*)(void *, bool, char **);
using FnSetPower = int (*)(void *, uint8_t, uint8_t, uint8_t, uint8_t, bool, char **);
using FnSetLight = int (*)(void *, bool, uint8_t, uint8_t, uint8_t, uint8_t, const char *, bool, char **);
using FnReset = int (*)(void *, char **);
using FnSetU16 = int (*)(void *, uint16_t, char **);
using FnSetFanCurve = int (*)(void *, const uint8_t *, size_t, char **);
using FnSetEcSleep = int (*)(void *, bool, uint8_t, char **);
using FnModeEventCb = void (*)(uint32_t, void *);
using FnModeWatcherStart = void *(*)(FnModeEventCb, void *);
using FnModeWatcherStop = void (*)(void *);
using FnNumLockCb = void (*)(bool, void *);
using FnNumLockWatcherStart = void *(*)(FnNumLockCb, void *);
using FnNumLockWatcherStop = void (*)(void *);
using FnSysEventCb = void (*)(uint32_t, int32_t, void *);
using FnSysWatchStart = void *(*)(FnSysEventCb, void *);
using FnSysWatchStop = void (*)(void *);
using FnGetToggle = int32_t (*)();
using FnSetToggle = int32_t (*)(bool);

struct FfiApi {
    QLibrary lib;
    void *handle = nullptr;
    void *mode_watcher = nullptr;
    void *numlock_watcher = nullptr;
    void *sys_watcher = nullptr;

    FnFreeString free_string = nullptr;
    FnOpen open = nullptr;
    FnClose close = nullptr;
    FnJsonQuery status_json = nullptr;
    FnJsonQuery telemetry_json = nullptr;
    FnTelemetryRaw telemetry_raw = nullptr;
    FnPollModeFast poll_mode_fast = nullptr;
    FnSetStr set_mode = nullptr;
    FnSetBool set_quick_cool = nullptr;
    FnSetPower set_power_limits = nullptr;
    FnSetStr set_battery_health = nullptr;
    FnSetLight set_light = nullptr;
    FnReset reset_light = nullptr;
    FnSetU16 set_light_sleep = nullptr;
    FnSetBool set_usb_charging = nullptr;
    FnSetBool set_win_key_lock = nullptr;
    FnSetBool set_fn_key_lock = nullptr;
    FnSetBool set_auto_power_on = nullptr;
    FnSetFanCurve set_fan_curve = nullptr;
    FnSetStr set_fan_sensitivity = nullptr;
    FnSetEcSleep set_ec_sleep = nullptr;
    FnSetStr set_gpu_mode = nullptr;
    FnModeWatcherStart mode_watcher_start = nullptr;
    FnModeWatcherStop mode_watcher_stop = nullptr;
    FnNumLockWatcherStart numlock_watcher_start = nullptr;
    FnNumLockWatcherStop numlock_watcher_stop = nullptr;
    FnSysWatchStart sys_watch_start = nullptr;
    FnSysWatchStop sys_watch_stop = nullptr;
    FnGetToggle get_bluetooth = nullptr;
    FnSetToggle set_bluetooth = nullptr;
    FnGetToggle get_touchpad = nullptr;
    FnSetToggle set_touchpad = nullptr;
    FnGetToggle get_camera = nullptr;
    FnSetToggle set_camera = nullptr;
    FnGetToggle get_numlock = nullptr;
    FnSetToggle set_numlock = nullptr;

    QString takeString(char *ptr) const {
        if (!ptr) return {};
        QString out = QString::fromUtf8(ptr);
        if (free_string) free_string(ptr);
        return out;
    }

    QByteArray takeBytes(char *ptr) const {
        if (!ptr) return {};
        QByteArray out(ptr);
        if (free_string) free_string(ptr);
        return out;
    }

    bool ensureOpen(QString &errOut) {
        if (handle) return true;

        if (!lib.isLoaded()) {
            const QByteArray env = qgetenv("XPTERA_FFI");
            QStringList candidates;
            if (!env.isEmpty()) candidates << QString::fromUtf8(env);
#ifdef Q_OS_WINDOWS
            candidates << (QCoreApplication::applicationDirPath() + "/xptera_ffi.dll")
                       << "xptera_ffi";
#else
            candidates << (QCoreApplication::applicationDirPath() + "/libxptera_ffi.so")
                       << (QCoreApplication::applicationDirPath() + "/../lib/x86_64-linux-gnu/libxptera_ffi.so")
                       << (QCoreApplication::applicationDirPath() + "/../lib/libxptera_ffi.so")
                       << "/usr/lib/x86_64-linux-gnu/libxptera_ffi.so"
                       << "/usr/local/lib/libxptera_ffi.so"
                       << "/usr/lib/libxptera_ffi.so"
                       << "xptera_ffi";
#endif
            bool loaded = false;
            for (const QString &path : candidates) {
                lib.setFileName(path);
                if (lib.load()) {
                    loaded = true;
                    break;
                }
            }
            if (!loaded) {
                errOut = QString("无法加载原生动态库 xptera_ffi: %1").arg(lib.errorString());
                return false;
            }

            free_string = reinterpret_cast<FnFreeString>(lib.resolve("xptera_free_string"));
            open = reinterpret_cast<FnOpen>(lib.resolve("xptera_open"));
            close = reinterpret_cast<FnClose>(lib.resolve("xptera_close"));
            status_json = reinterpret_cast<FnJsonQuery>(lib.resolve("xptera_status_json"));
            telemetry_json = reinterpret_cast<FnJsonQuery>(lib.resolve("xptera_telemetry_json"));
            telemetry_raw = reinterpret_cast<FnTelemetryRaw>(lib.resolve("xptera_telemetry_raw"));
            poll_mode_fast = reinterpret_cast<FnPollModeFast>(lib.resolve("xptera_poll_mode_fast"));
            set_mode = reinterpret_cast<FnSetStr>(lib.resolve("xptera_set_mode"));
            set_quick_cool = reinterpret_cast<FnSetBool>(lib.resolve("xptera_set_quick_cool"));
            set_power_limits = reinterpret_cast<FnSetPower>(lib.resolve("xptera_set_power_limits"));
            set_battery_health = reinterpret_cast<FnSetStr>(lib.resolve("xptera_set_battery_health"));
            set_light = reinterpret_cast<FnSetLight>(lib.resolve("xptera_set_light"));
            reset_light = reinterpret_cast<FnReset>(lib.resolve("xptera_reset_light"));
            set_light_sleep = reinterpret_cast<FnSetU16>(lib.resolve("xptera_set_light_sleep"));
            set_usb_charging = reinterpret_cast<FnSetBool>(lib.resolve("xptera_set_usb_charging"));
            set_win_key_lock = reinterpret_cast<FnSetBool>(lib.resolve("xptera_set_win_key_lock"));
            set_fn_key_lock = reinterpret_cast<FnSetBool>(lib.resolve("xptera_set_fn_key_lock"));
            set_auto_power_on = reinterpret_cast<FnSetBool>(lib.resolve("xptera_set_auto_power_on"));
            set_fan_curve = reinterpret_cast<FnSetFanCurve>(lib.resolve("xptera_set_fan_curve"));
            set_fan_sensitivity = reinterpret_cast<FnSetStr>(lib.resolve("xptera_set_fan_sensitivity"));
            set_ec_sleep = reinterpret_cast<FnSetEcSleep>(lib.resolve("xptera_set_ec_sleep"));
            set_gpu_mode = reinterpret_cast<FnSetStr>(lib.resolve("xptera_set_gpu_mode"));
            mode_watcher_start = reinterpret_cast<FnModeWatcherStart>(lib.resolve("xptera_mode_watcher_start"));
            mode_watcher_stop = reinterpret_cast<FnModeWatcherStop>(lib.resolve("xptera_mode_watcher_stop"));
            numlock_watcher_start = reinterpret_cast<FnNumLockWatcherStart>(lib.resolve("xptera_numlock_watcher_start"));
            numlock_watcher_stop = reinterpret_cast<FnNumLockWatcherStop>(lib.resolve("xptera_numlock_watcher_stop"));
            sys_watch_start = reinterpret_cast<FnSysWatchStart>(lib.resolve("xptera_sys_watch_start"));
            sys_watch_stop = reinterpret_cast<FnSysWatchStop>(lib.resolve("xptera_sys_watch_stop"));
            get_bluetooth = reinterpret_cast<FnGetToggle>(lib.resolve("xptera_get_bluetooth"));
            set_bluetooth = reinterpret_cast<FnSetToggle>(lib.resolve("xptera_set_bluetooth"));
            get_touchpad = reinterpret_cast<FnGetToggle>(lib.resolve("xptera_get_touchpad"));
            set_touchpad = reinterpret_cast<FnSetToggle>(lib.resolve("xptera_set_touchpad"));
            get_camera = reinterpret_cast<FnGetToggle>(lib.resolve("xptera_get_camera"));
            set_camera = reinterpret_cast<FnSetToggle>(lib.resolve("xptera_set_camera"));
            get_numlock = reinterpret_cast<FnGetToggle>(lib.resolve("xptera_get_numlock"));
            set_numlock = reinterpret_cast<FnSetToggle>(lib.resolve("xptera_set_numlock"));

            if (!open || !close || !free_string || !status_json || !telemetry_json) {
                errOut = "xptera_ffi 导出符号不完整";
                return false;
            }
        }

        char *err = nullptr;
        handle = open(&err);
        if (!handle) {
            errOut = takeString(err);
            if (errOut.isEmpty()) errOut = "初始化硬件后端失败";
            return false;
        }
        return true;
    }

    void stopModeWatcher() {
        if (mode_watcher && mode_watcher_stop) {
            mode_watcher_stop(mode_watcher);
            mode_watcher = nullptr;
        }
    }

    void stopNumLockWatcher() {
        if (numlock_watcher && numlock_watcher_stop) {
            numlock_watcher_stop(numlock_watcher);
            numlock_watcher = nullptr;
        }
    }

    void stopSysWatcher() {
        if (sys_watcher && sys_watch_stop) {
            sys_watch_stop(sys_watcher);
            sys_watcher = nullptr;
        }
    }

    ~FfiApi() {
        stopSysWatcher();
        stopNumLockWatcher();
        stopModeWatcher();
        if (handle && close) {
            close(handle);
            handle = nullptr;
        }
    }
};

bool isOfficialControlCenterRunning()
{
#ifdef Q_OS_WINDOWS
    HANDLE snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (snap == INVALID_HANDLE_VALUE) {
        return false;
    }
    PROCESSENTRY32W entry{};
    entry.dwSize = sizeof(entry);
    bool found = false;
    if (Process32FirstW(snap, &entry)) {
        do {
            if (_wcsicmp(entry.szExeFile, L"ControlCenter.exe") == 0) {
                found = true;
                break;
            }
        } while (Process32NextW(snap, &entry));
    }
    CloseHandle(snap);
    return found;
#else
    return false;
#endif
}

#ifdef Q_OS_WINDOWS
constexpr wchar_t kAutoStartRunKey[] = L"Software\\Microsoft\\Windows\\CurrentVersion\\Run";
constexpr wchar_t kAutoStartApprovedKey[] =
    L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run";
constexpr wchar_t kAutoStartValueName[] = L"X-Ptera";

QString desiredWindowsAutoStartCommand()
{
    const QString exe = QDir::toNativeSeparators(QCoreApplication::applicationFilePath());
    return QStringLiteral("\"%1\" --tray").arg(exe);
}

bool queryOsAutoStartEnabled(QString *existingCmdOut = nullptr)
{
    DWORD type = 0;
    DWORD cbData = 0;
    LONG rc = RegGetValueW(HKEY_CURRENT_USER, kAutoStartRunKey, kAutoStartValueName,
                           RRF_RT_REG_SZ, &type, nullptr, &cbData);
    if (rc != ERROR_SUCCESS || cbData <= sizeof(wchar_t)) {
        return false;
    }
    std::vector<wchar_t> buf(cbData / sizeof(wchar_t) + 1, 0);
    rc = RegGetValueW(HKEY_CURRENT_USER, kAutoStartRunKey, kAutoStartValueName,
                      RRF_RT_REG_SZ, &type, buf.data(), &cbData);
    if (rc != ERROR_SUCCESS) {
        return false;
    }
    const QString cmd = QString::fromWCharArray(buf.data()).trimmed();
    if (cmd.isEmpty()) {
        return false;
    }
    if (existingCmdOut) {
        *existingCmdOut = cmd;
    }

    // Respect Windows Task Manager / Settings "StartupApproved" disable state (byte 0 == 0x03).
    BYTE approved[12]{};
    DWORD approvedLen = sizeof(approved);
    if (RegGetValueW(HKEY_CURRENT_USER, kAutoStartApprovedKey, kAutoStartValueName,
                     RRF_RT_REG_BINARY, nullptr, approved, &approvedLen) == ERROR_SUCCESS
        && approvedLen >= 1 && (approved[0] == 0x03 || approved[0] == 0x01)) {
        return false;
    }
    return true;
}

bool applyOsAutoStart(bool enabled, QString &errOut)
{
    if (enabled) {
        HKEY hKey = nullptr;
        LONG rc = RegCreateKeyExW(HKEY_CURRENT_USER, kAutoStartRunKey, 0, nullptr, 0,
                                  KEY_SET_VALUE, nullptr, &hKey, nullptr);
        if (rc != ERROR_SUCCESS) {
            errOut = QStringLiteral("无法写入 Windows 开机自启注册表 (code=%1)").arg(rc);
            return false;
        }
        const std::wstring cmd = desiredWindowsAutoStartCommand().toStdWString();
        const DWORD bytes = static_cast<DWORD>((cmd.size() + 1) * sizeof(wchar_t));
        rc = RegSetValueExW(hKey, kAutoStartValueName, 0, REG_SZ,
                            reinterpret_cast<const BYTE *>(cmd.c_str()), bytes);
        RegCloseKey(hKey);
        if (rc != ERROR_SUCCESS) {
            errOut = QStringLiteral("写入开机自启项失败 (code=%1)").arg(rc);
            return false;
        }

        // Clear any prior Task Manager disabled override so re-enabling takes effect immediately.
        HKEY hApproved = nullptr;
        if (RegOpenKeyExW(HKEY_CURRENT_USER, kAutoStartApprovedKey, 0, KEY_SET_VALUE, &hApproved) == ERROR_SUCCESS) {
            RegDeleteValueW(hApproved, kAutoStartValueName);
            RegCloseKey(hApproved);
        }
        return true;
    }

    HKEY hKey = nullptr;
    LONG rc = RegOpenKeyExW(HKEY_CURRENT_USER, kAutoStartRunKey, 0, KEY_SET_VALUE, &hKey);
    if (rc == ERROR_FILE_NOT_FOUND) {
        return true;
    }
    if (rc != ERROR_SUCCESS) {
        errOut = QStringLiteral("无法打开开机自启注册表项 (code=%1)").arg(rc);
        return false;
    }
    rc = RegDeleteValueW(hKey, kAutoStartValueName);
    RegCloseKey(hKey);
    if (rc != ERROR_SUCCESS && rc != ERROR_FILE_NOT_FOUND) {
        errOut = QStringLiteral("移除开机自启项失败 (code=%1)").arg(rc);
        return false;
    }
    return true;
}
#elif defined(Q_OS_LINUX)
QString linuxAutoStartDesktopPath()
{
    QString cfg = qEnvironmentVariable("XDG_CONFIG_HOME");
    if (cfg.isEmpty()) {
        cfg = QStandardPaths::writableLocation(QStandardPaths::ConfigLocation);
    }
    if (cfg.isEmpty()) {
        cfg = QDir::homePath() + QStringLiteral("/.config");
    }
    return cfg + QStringLiteral("/autostart/x-ptera.desktop");
}

bool queryOsAutoStartEnabled(QString *existingCmdOut = nullptr)
{
    QFile f(linuxAutoStartDesktopPath());
    if (!f.exists() || !f.open(QIODevice::ReadOnly | QIODevice::Text)) {
        return false;
    }
    const QString text = QString::fromUtf8(f.readAll());
    bool disabled = false;
    for (const QString &line : text.split('\n')) {
        const QString trimmed = line.trimmed();
        if (trimmed.compare(QLatin1String("Hidden=true"), Qt::CaseInsensitive) == 0
            || trimmed.compare(QLatin1String("X-GNOME-Autostart-enabled=false"), Qt::CaseInsensitive) == 0) {
            disabled = true;
        } else if (existingCmdOut && trimmed.startsWith(QLatin1String("Exec="))) {
            *existingCmdOut = trimmed.mid(5).trimmed();
        }
    }
    return !disabled;
}

bool applyOsAutoStart(bool enabled, QString &errOut)
{
    const QString path = linuxAutoStartDesktopPath();
    if (!enabled) {
        if (!QFile::exists(path) || QFile::remove(path)) {
            return true;
        }
        errOut = QStringLiteral("无法移除自启文件: %1").arg(path);
        return false;
    }

    const QFileInfo fi(path);
    if (!QDir().mkpath(fi.absolutePath())) {
        errOut = QStringLiteral("无法创建自启目录: %1").arg(fi.absolutePath());
        return false;
    }
    QFile f(path);
    if (!f.open(QIODevice::WriteOnly | QIODevice::Truncate | QIODevice::Text)) {
        errOut = QStringLiteral("无法写入自启文件: %1").arg(path);
        return false;
    }
    const QString exe = QCoreApplication::applicationFilePath();
    const QByteArray content = QStringLiteral(
        "[Desktop Entry]\n"
        "Type=Application\n"
        "Version=1.0\n"
        "Name=X-Ptera\n"
        "Comment=Mechrevo YiLong 16X Hardware Control Center\n"
        "Exec=\"%1\" --tray\n"
        "Icon=x-ptera\n"
        "Terminal=false\n"
        "Categories=System;Utility;\n"
        "X-GNOME-Autostart-enabled=true\n"
    ).arg(exe).toUtf8();
    if (f.write(content) != content.size()) {
        errOut = QStringLiteral("写入自启文件不完整");
        return false;
    }
    return true;
}
#else
bool queryOsAutoStartEnabled(QString * = nullptr) { return false; }
bool applyOsAutoStart(bool, QString &errOut)
{
    errOut = QStringLiteral("当前平台不支持开机自启动");
    return false;
}
#endif

bool fanTempsMonotonic(const QVariantList &curve, const QString &upKey, bool allowTailSentinel)
{
    if (curve.size() != 10) {
        return false;
    }
    int prev = 0;
    bool hitTerminal = false;
    for (int step = 0; step < 10; ++step) {
        const int raw = curve.at(step).toMap().value(upKey).toInt();
        if (allowTailSentinel && step > 0 && raw >= 200) {
            hitTerminal = true;
            continue;
        }
        const int up = (step == 9 && (raw >= 200 || raw == 0)) ? 100 : raw;
        if (hitTerminal || up < 10 || up > 100 || up <= prev) {
            return false;
        }
        prev = up;
    }
    return true;
}

bool fanSpeedsMonotonic(const QVariantList &curve, const QString &speedKey)
{
    if (curve.size() != 10) {
        return false;
    }
    int prev = 0;
    for (int step = 0; step < 10; ++step) {
        const int speed = curve.at(step).toMap().value(speedKey).toInt();
        if (speed < 0 || speed < prev) {
            return false;
        }
        prev = speed;
    }
    return true;
}

void sanitizeFanCurveData(const QVariantList &input,
                          bool fixSpeeds,
                          QVariantList &outCurve,
                          std::vector<uint8_t> &outBytes,
                          bool &fixedTemps,
                          bool &fixedSpeeds)
{
    const bool fixCpuTemps = !fanTempsMonotonic(input, "cpu_up", false);
    const bool fixGpuTemps = !fanTempsMonotonic(input, "gpu_up", false);
    fixedTemps = fixCpuTemps || fixGpuTemps;
    fixedSpeeds = false;

    outCurve.clear();
    outCurve.reserve(10);
    for (int step = 0; step < 10; ++step) {
        QVariantMap row = input.at(step).toMap();
        const int canonDown = (step == 0) ? 0 : (step * 10 - 5);
        const int canonUp = (step == 9) ? 255 : ((step + 1) * 10);
        if (fixCpuTemps) {
            row.insert("cpu_down", canonDown);
            row.insert("cpu_up", canonUp);
        }
        if (fixGpuTemps) {
            row.insert("gpu_down", canonDown);
            row.insert("gpu_up", canonUp);
        }
        outCurve.append(row);
    }

    if (fixSpeeds) {
        auto repairChannel = [&](const QString &key) {
            QVariantMap s0 = outCurve[0].toMap();
            QVariantMap s1 = outCurve[1].toMap();
            if (s0.value(key).toInt() > s1.value(key).toInt()) {
                s0.insert(key, 0);
                outCurve[0] = s0;
                fixedSpeeds = true;
            }
            int prev = outCurve[0].toMap().value(key).toInt();
            for (int step = 1; step < 10; ++step) {
                QVariantMap row = outCurve[step].toMap();
                const int val = row.value(key).toInt();
                if (val < prev) {
                    row.insert(key, prev);
                    outCurve[step] = row;
                    fixedSpeeds = true;
                } else {
                    prev = val;
                }
            }
        };
        repairChannel("cpu_speed");
        repairChannel("gpu_speed");
    }

    outBytes.assign(90, 0);
    for (int step = 0; step < 10; ++step) {
        const QVariantMap row = outCurve.at(step).toMap();
        const int b = step * 9;
        outBytes[b] = static_cast<uint8_t>(std::clamp(row.value("cpu_speed").toInt(), 0, 255));
        outBytes[b + 1] = static_cast<uint8_t>(std::clamp(row.value("gpu_speed").toInt(), 0, 255));
        outBytes[b + 3] = static_cast<uint8_t>(std::clamp(row.value("cpu_down").toInt(), 0, 255));
        outBytes[b + 4] = static_cast<uint8_t>(std::clamp(row.value("cpu_up").toInt(), 0, 255));
        outBytes[b + 5] = static_cast<uint8_t>(std::clamp(row.value("gpu_down").toInt(), 0, 255));
        outBytes[b + 6] = static_cast<uint8_t>(std::clamp(row.value("gpu_up").toInt(), 0, 255));
    }
}

} // namespace

class FfiWorker : public QObject
{
    Q_OBJECT
public:
    FfiApi api;
    QElapsedTimer officialCheckTimer;
    bool lastOfficialRunning = false;
    BackendBridge *bridge = nullptr;
    std::atomic<int> inflightWrites{0};
    std::atomic<uint64_t> writeSeq{0};
    std::atomic<bool> osdEnabled{true};
    QTimer *modePollTimer = nullptr;
    uint8_t lastPolledMode = 0xFF;
    uint8_t lastPolledQuick = 0xFF;

    static void onWmiModeEvent(uint32_t pmode, void *userData) {
        auto *self = static_cast<FfiWorker *>(userData);
        if (!self || !self->bridge || !self->osdEnabled.load()) {
            return;
        }
        const uint64_t seq = self->writeSeq.load();
        QMetaObject::invokeMethod(
            self->bridge,
            [b = self->bridge, pmode, seq]() { b->handleHardwareModeEvent(pmode, seq); },
            Qt::QueuedConnection);
    }

    static void onNumLockEvent(bool enabled, void *userData) {
        auto *self = static_cast<FfiWorker *>(userData);
        if (!self || !self->bridge || !self->osdEnabled.load()) {
            return;
        }
        QMetaObject::invokeMethod(
            self->bridge,
            [b = self->bridge, enabled]() { b->handleNumLockEvent(enabled); },
            Qt::QueuedConnection);
    }

    static void onSysEvent(uint32_t kind, int32_t value, void *userData) {
        auto *self = static_cast<FfiWorker *>(userData);
        if (!self || !self->bridge) {
            return;
        }
        QMetaObject::invokeMethod(
            self->bridge,
            [b = self->bridge, kind, value]() { b->handleSysEvent(kind, value); },
            Qt::QueuedConnection);
    }

    void ensureSysWatcherStarted() {
        if (bridge && !api.sys_watcher && api.sys_watch_start) {
            api.sys_watcher = api.sys_watch_start(&FfiWorker::onSysEvent, this);
        }
    }

    void syncOsdWatchers() {
        if (!bridge || !osdEnabled.load()) {
            if (modePollTimer) {
                modePollTimer->stop();
            }
            lastPolledMode = 0xFF;
            lastPolledQuick = 0xFF;
            api.stopModeWatcher();
            api.stopNumLockWatcher();
            return;
        }
        if (!api.mode_watcher && api.mode_watcher_start) {
            api.mode_watcher = api.mode_watcher_start(&FfiWorker::onWmiModeEvent, this);
        }
        if (!api.numlock_watcher && api.numlock_watcher_start) {
            api.numlock_watcher = api.numlock_watcher_start(&FfiWorker::onNumLockEvent, this);
        }
        if (api.poll_mode_fast) {
            if (!modePollTimer) {
                modePollTimer = new QTimer(this);
                modePollTimer->setInterval(1000);
                connect(modePollTimer, &QTimer::timeout, this, [this]() {
                    if (!bridge || !osdEnabled.load() || !api.handle || !api.poll_mode_fast || inflightWrites.load() > 0) {
                        return;
                    }
                    uint8_t modeCode = 0xFF;
                    uint8_t quick = 0;
                    if (api.poll_mode_fast(api.handle, &modeCode, &quick) != 0) {
                        return;
                    }
                    if (lastPolledMode == 0xFF) {
                        lastPolledMode = modeCode;
                        lastPolledQuick = quick;
                        return;
                    }
                    if (modeCode == lastPolledMode && quick == lastPolledQuick) {
                        return;
                    }
                    lastPolledMode = modeCode;
                    lastPolledQuick = quick;
                    const uint64_t polledSeq = writeSeq.load();
                    QMetaObject::invokeMethod(
                        bridge,
                        [b = bridge, modeCode, q = (quick != 0), polledSeq]() {
                            b->handleExternalModeChange(modeCode, q, polledSeq);
                        },
                        Qt::QueuedConnection);
                });
            }
            if (!modePollTimer->isActive()) {
                lastPolledMode = 0xFF;
                lastPolledQuick = 0xFF;
                modePollTimer->start();
            }
        }
    }

    void stopAllWatchers() {
        bridge = nullptr;
        osdEnabled.store(false);
        if (modePollTimer) {
            modePollTimer->stop();
        }
        api.stopSysWatcher();
        api.stopNumLockWatcher();
        api.stopModeWatcher();
    }

    bool checkOfficialRunning(bool force) {
        if (force || !officialCheckTimer.isValid() || officialCheckTimer.elapsed() >= 30000) {
            lastOfficialRunning = isOfficialControlCenterRunning();
            officialCheckTimer.restart();
        }
        return lastOfficialRunning;
    }
};

BackendBridge::BackendBridge(QObject *parent)
    : QObject(parent)
{
    QSettings settings;
    m_isScreenshotMode = QCoreApplication::arguments().contains(QStringLiteral("--screenshot"));
    m_osdEnabled = settings.value(QStringLiteral("osd/enabled"), true).toBool();
    QString existingCmd;
    m_autoStartEnabled = queryOsAutoStartEnabled(&existingCmd);
    // Keep the registered executable path fresh if the app was moved/reinstalled (skip under --screenshot).
    if (m_autoStartEnabled && !m_isScreenshotMode) {
#ifdef Q_OS_WINDOWS
        if (existingCmd.compare(desiredWindowsAutoStartCommand(), Qt::CaseInsensitive) != 0) {
            QString ignored;
            applyOsAutoStart(true, ignored);
        }
#elif defined(Q_OS_LINUX)
        const QString desiredExec = QStringLiteral("\"%1\" --tray").arg(QCoreApplication::applicationFilePath());
        if (existingCmd != desiredExec) {
            QString ignored;
            applyOsAutoStart(true, ignored);
        }
#endif
    }

    m_powerSyncTimer = new QTimer(this);
    m_powerSyncTimer->setSingleShot(true);
    m_powerSyncTimer->setInterval(120);
    connect(m_powerSyncTimer, &QTimer::timeout, this, [this]() {
        if (m_ready) {
            refreshTelemetry(false);
        }
    });

    m_worker = new FfiWorker();
    m_worker->bridge = this;
    m_worker->osdEnabled.store(m_osdEnabled);
    m_worker->moveToThread(&m_workerThread);
    connect(&m_workerThread, &QThread::finished, m_worker, &QObject::deleteLater);
    m_workerThread.start();
}

BackendBridge::~BackendBridge()
{
    if (m_workerThread.isRunning() && m_worker) {
        QMetaObject::invokeMethod(
            m_worker,
            [w = m_worker]() { w->stopAllWatchers(); },
            Qt::BlockingQueuedConnection);
    }
    m_workerThread.quit();
    m_workerThread.wait(3000);
}

void BackendBridge::setOsdEnabled(bool enabled)
{
    if (m_osdEnabled == enabled) {
        return;
    }
    m_osdEnabled = enabled;
    QSettings settings;
    settings.setValue(QStringLiteral("osd/enabled"), enabled);
    emit osdEnabledChanged();

    if (m_worker) {
        m_worker->osdEnabled.store(enabled);
        QMetaObject::invokeMethod(
            m_worker,
            [w = m_worker]() {
                if (w->osdEnabled.load()) {
                    QString err;
                    w->api.ensureOpen(err);
                }
                w->syncOsdWatchers();
            },
            Qt::QueuedConnection);
    }
    appendLog(enabled ? QStringLiteral("[OK] osd-overlay on") : QStringLiteral("[OK] osd-overlay off"));
}

void BackendBridge::setAutoStartEnabled(bool enabled)
{
    if (m_autoStartEnabled == enabled) {
        return;
    }
    QString err;
    if (!applyOsAutoStart(enabled, err)) {
        appendLog(QStringLiteral("[ERROR] autostart: %1").arg(err));
        emit toastRequested(err, true);
        emit autoStartEnabledChanged();
        return;
    }
    m_autoStartEnabled = enabled;
    emit autoStartEnabledChanged();
    appendLog(enabled ? QStringLiteral("[OK] autostart on (--tray)") : QStringLiteral("[OK] autostart off"));
}

void BackendBridge::handleSysEvent(uint32_t kind, int32_t value)
{
    if (kind == 4) {
        emit iccExternalChanged();
        return;
    }
    if (kind == 5) { // OS AC/Battery power-source change (works even when hidden/--tray)
        if (m_powerSyncTimer) {
            m_powerSyncTimer->start();
        }
        return;
    }
    if (kind == 6) { // Linux logind PrepareForSleep(false) resume event
        emit powerResumeDetected();
        return;
    }
    const qint64 now = QDateTime::currentMSecsSinceEpoch();
    bool changed = false;
    if (kind == 1) { // Bluetooth Radio::StateChanged / Linux rfkill
        if (m_btGuard.isSettling(now)) return;
        const bool nextEn = (value == 1);
        if (!m_bluetoothAvailable || m_bluetoothEnabled != nextEn) {
            m_bluetoothAvailable = true;
            m_bluetoothEnabled = nextEn;
            changed = true;
        }
    } else if (kind == 2) { // PrecisionTouchPad registry notification
        if (m_tpGuard.isSettling(now)) return;
        const bool nextAvail = (value >= 0);
        const bool nextEn = nextAvail ? (value == 1) : m_touchpadEnabled;
        const bool stateChanged = nextAvail && (m_touchpadEnabled != nextEn);
        if (m_touchpadAvailable != nextAvail || m_touchpadEnabled != nextEn) {
            m_touchpadAvailable = nextAvail;
            m_touchpadEnabled = nextEn;
            changed = true;
        }
        if (stateChanged && m_osdEnabled) {
            emitModeOsd(QStringLiteral("touchPad"), QString(), m_touchpadEnabled);
        }
    } else if (kind == 3) { // Camera
        if (m_camGuard.isSettling(now)) return;
        const bool nextAvail = (value >= 0);
        const bool nextEn = nextAvail ? (value == 1) : m_cameraEnabled;
        if (m_cameraAvailable != nextAvail || m_cameraEnabled != nextEn) {
            m_cameraAvailable = nextAvail;
            m_cameraEnabled = nextEn;
            changed = true;
        }
    }
    if (changed) {
        emit deviceTogglesChanged();
    }
}

void BackendBridge::refreshCameraToggle()
{
    const qint64 now = QDateTime::currentMSecsSinceEpoch();
    if (!m_worker || m_camGuard.isSettling(now)) return;
    const uint64_t camSeq = m_camGuard.latestSeq.load();
    QMetaObject::invokeMethod(m_worker, [this, camSeq]() {
        if (camSeq != m_camGuard.latestSeq.load()) return;
        QString err;
        int32_t cam = -1;
        if (m_worker->api.ensureOpen(err) && m_worker->api.get_camera) {
            cam = m_worker->api.get_camera();
        }
        QMetaObject::invokeMethod(this, [this, cam, camSeq]() {
            const qint64 nowDone = QDateTime::currentMSecsSinceEpoch();
            if (m_camGuard.isSettling(nowDone) || camSeq != m_camGuard.latestSeq.load()) return;
            const bool nextAvail = (cam >= 0);
            const bool nextEn = nextAvail ? (cam == 1) : m_cameraEnabled;
            if (m_cameraAvailable != nextAvail || m_cameraEnabled != nextEn) {
                m_cameraAvailable = nextAvail;
                m_cameraEnabled = nextEn;
                emit deviceTogglesChanged();
            }
        }, Qt::QueuedConnection);
    }, Qt::QueuedConnection);
}

void BackendBridge::refreshDeviceToggles()
{
    const qint64 now = QDateTime::currentMSecsSinceEpoch();
    if (!m_worker) return;
    if (m_btGuard.isSettling(now) && m_tpGuard.isSettling(now)
        && m_camGuard.isSettling(now) && m_numGuard.isSettling(now)) {
        return;
    }
    if (m_deviceTogglesPending.exchange(true)) return;
    const uint64_t btSeq = m_btGuard.latestSeq.load();
    const uint64_t tpSeq = m_tpGuard.latestSeq.load();
    const uint64_t camSeq = m_camGuard.latestSeq.load();
    const uint64_t numSeq = m_numGuard.latestSeq.load();

    QMetaObject::invokeMethod(m_worker, [this, btSeq, tpSeq, camSeq, numSeq]() {
        QString err;
        int32_t bt = -1, tp = -1, cam = -1, num = -1;
        if (m_worker->api.ensureOpen(err)) {
            m_worker->ensureSysWatcherStarted();
            if (m_worker->api.get_bluetooth) bt = m_worker->api.get_bluetooth();
            if (m_worker->api.get_touchpad) tp = m_worker->api.get_touchpad();
            if (m_worker->api.get_camera) cam = m_worker->api.get_camera();
            if (m_worker->api.get_numlock) num = m_worker->api.get_numlock();
        }
        QMetaObject::invokeMethod(this, [this, bt, tp, cam, num, btSeq, tpSeq, camSeq, numSeq]() {
            m_deviceTogglesPending.store(false);
            const qint64 nowDone = QDateTime::currentMSecsSinceEpoch();
            bool changed = false;

            if (!m_btGuard.isSettling(nowDone) && btSeq == m_btGuard.latestSeq.load()) {
                const bool nextAvail = (bt >= 0);
                const bool nextEn = nextAvail ? (bt == 1) : m_bluetoothEnabled;
                if (m_bluetoothAvailable != nextAvail || m_bluetoothEnabled != nextEn) {
                    m_bluetoothAvailable = nextAvail;
                    m_bluetoothEnabled = nextEn;
                    changed = true;
                }
            }
            if (!m_tpGuard.isSettling(nowDone) && tpSeq == m_tpGuard.latestSeq.load()) {
                const bool nextAvail = (tp >= 0);
                const bool nextEn = nextAvail ? (tp == 1) : m_touchpadEnabled;
                if (m_touchpadAvailable != nextAvail || m_touchpadEnabled != nextEn) {
                    m_touchpadAvailable = nextAvail;
                    m_touchpadEnabled = nextEn;
                    changed = true;
                }
            }
            if (!m_camGuard.isSettling(nowDone) && camSeq == m_camGuard.latestSeq.load()) {
                const bool nextAvail = (cam >= 0);
                const bool nextEn = nextAvail ? (cam == 1) : m_cameraEnabled;
                if (m_cameraAvailable != nextAvail || m_cameraEnabled != nextEn) {
                    m_cameraAvailable = nextAvail;
                    m_cameraEnabled = nextEn;
                    changed = true;
                }
            }
            if (!m_numGuard.isSettling(nowDone) && numSeq == m_numGuard.latestSeq.load()) {
                const bool nextEn = (num >= 0) ? (num == 1) : m_numLockEnabled;
                if (m_numLockEnabled != nextEn) {
                    m_numLockEnabled = nextEn;
                    changed = true;
                }
            }
            if (changed) {
                emit deviceTogglesChanged();
            }
        }, Qt::QueuedConnection);
    }, Qt::QueuedConnection);
}

void BackendBridge::dispatchDeviceToggle(DeviceToggleGuard &guard,
                                         bool &stateMember,
                                         bool *availMember,
                                         bool enabled,
                                         std::function<int(bool)> setFn,
                                         std::function<int()> getFn,
                                         int settleWaitMs,
                                         qint64 holdAfterMs,
                                         const QString &logTag,
                                         const QString &failToast,
                                         std::function<void(bool actual, bool baselineChanged)> onFinalSuccess)
{
    if (!m_worker) return;
    if (!guard.hasBaseline && guard.inflight == 0) {
        guard.baselineValue = stateMember;
        guard.hasBaseline = true;
    }
    const uint64_t seq = guard.latestSeq.fetch_add(1) + 1;
    ++guard.inflight;
    if (stateMember != enabled) {
        stateMember = enabled;
        emit deviceTogglesChanged();
    }

    QMetaObject::invokeMethod(
        m_worker,
        [this, &guard, &stateMember, availMember, seq, enabled,
         setFn = std::move(setFn), getFn = std::move(getFn),
         settleWaitMs, holdAfterMs, logTag, failToast, onFinalSuccess = std::move(onFinalSuccess)]() {
            // Coalesce superseded queued toggles (e.g. ON -> OFF -> ON while job 1 is still running).
            if (seq != guard.latestSeq.load()) {
                QMetaObject::invokeMethod(this, [&guard, seq]() {
                    guard.inflight = std::max(0, guard.inflight - 1);
                    if (seq == guard.latestSeq.load() && guard.inflight == 0) {
                        guard.hasBaseline = false;
                    }
                }, Qt::QueuedConnection);
                return;
            }

            QString err;
            int32_t rc = -1;
            if (m_worker->api.ensureOpen(err) && setFn) {
                rc = setFn(enabled);
            }

            int32_t actual = -1;
            if (seq == guard.latestSeq.load() && getFn) {
                if (rc == 0 && settleWaitMs > 0) {
                    const int targetVal = enabled ? 1 : 0;
                    const int stepMs = 30;
                    for (int waited = 0; waited < settleWaitMs; waited += stepMs) {
                        if (seq != guard.latestSeq.load()) break;
                        QThread::msleep(stepMs);
                        actual = getFn();
                        if (actual == targetVal) break;
                    }
                }
                if (actual < 0 && seq == guard.latestSeq.load()) {
                    actual = getFn();
                }
            }

            QMetaObject::invokeMethod(
                this,
                [this, &guard, &stateMember, availMember, seq, rc, actual,
                 holdAfterMs, logTag, failToast, onFinalSuccess]() {
                    guard.inflight = std::max(0, guard.inflight - 1);
                    // A newer click owns the UI now — skip intermediate readback so the switch never bounces.
                    if (seq != guard.latestSeq.load()) {
                        return;
                    }

                    const bool baseline = guard.hasBaseline ? guard.baselineValue : stateMember;
                    guard.hasBaseline = false;
                    guard.holdUntilMs = QDateTime::currentMSecsSinceEpoch() + holdAfterMs;

                    const bool prevUiState = stateMember;
                    bool nextAvail = availMember ? *availMember : true;
                    bool nextState = stateMember;
                    if (actual >= 0) {
                        nextAvail = true;
                        nextState = (actual == 1);
                    } else if (rc != 0) {
                        nextState = baseline;
                    }
                    const bool uiChanged = (nextState != prevUiState)
                                        || (availMember && *availMember != nextAvail);
                    if (availMember) {
                        *availMember = nextAvail;
                    }
                    stateMember = nextState;
                    if (uiChanged) {
                        emit deviceTogglesChanged();
                    }

                    if (rc == 0) {
                        appendLog(QStringLiteral("[OK] %1 %2")
                                      .arg(logTag, nextState ? QStringLiteral("on") : QStringLiteral("off")));
                        if (onFinalSuccess) {
                            onFinalSuccess(nextState, nextState != baseline);
                        }
                    } else if (rc == -3) {
                        appendLog(QStringLiteral("[INFO] %1 toggle canceled").arg(logTag));
                    } else {
                        appendLog(QStringLiteral("[ERROR] %1 toggle failed").arg(logTag));
                        emit toastRequested(failToast, true);
                    }
                },
                Qt::QueuedConnection);
        },
        Qt::QueuedConnection);
}

void BackendBridge::setBluetoothEnabled(bool enabled)
{
    dispatchDeviceToggle(
        m_btGuard, m_bluetoothEnabled, &m_bluetoothAvailable, enabled,
        [this](bool on) { return m_worker->api.set_bluetooth ? m_worker->api.set_bluetooth(on) : -1; },
        [this]() { return m_worker->api.get_bluetooth ? m_worker->api.get_bluetooth() : -1; },
        0, 800, QStringLiteral("bluetooth"), QStringLiteral("切换蓝牙开关失败"));
}

void BackendBridge::setTouchpadEnabled(bool enabled)
{
    dispatchDeviceToggle(
        m_tpGuard, m_touchpadEnabled, &m_touchpadAvailable, enabled,
        [this](bool on) { return m_worker->api.set_touchpad ? m_worker->api.set_touchpad(on) : -1; },
        [this]() { return m_worker->api.get_touchpad ? m_worker->api.get_touchpad() : -1; },
        300, 800, QStringLiteral("touchpad"), QStringLiteral("切换触摸板失败"),
        [this](bool actual, bool baselineChanged) {
            if (baselineChanged) {
                emitModeOsd(QStringLiteral("touchPad"), QString(), actual);
            }
        });
}

void BackendBridge::setCameraEnabled(bool enabled)
{
    dispatchDeviceToggle(
        m_camGuard, m_cameraEnabled, &m_cameraAvailable, enabled,
        [this](bool on) { return m_worker->api.set_camera ? m_worker->api.set_camera(on) : -1; },
        [this]() { return m_worker->api.get_camera ? m_worker->api.get_camera() : -1; },
        0, 1500, QStringLiteral("camera"), QStringLiteral("切换网络摄像头失败"));
}

void BackendBridge::setNumLockEnabled(bool enabled)
{
    dispatchDeviceToggle(
        m_numGuard, m_numLockEnabled, nullptr, enabled,
        [this](bool on) { return m_worker->api.set_numlock ? m_worker->api.set_numlock(on) : -1; },
        [this]() { return m_worker->api.get_numlock ? m_worker->api.get_numlock() : -1; },
        150, 600, QStringLiteral("numlock"), QStringLiteral("切换数字键盘锁定失败"),
        [this](bool actual, bool baselineChanged) {
            if (baselineChanged) {
                emitModeOsd(QStringLiteral("numLock"), QString(), actual);
            }
        });
}

void BackendBridge::emitModeOsd(const QString &kind, const QString &mode, bool quickCool)
{
    if (!m_osdEnabled) {
        return;
    }
    const qint64 now = QDateTime::currentMSecsSinceEpoch();
    const QString key = kind + "|" + modeFamily(mode) + "|" + (quickCool ? "1" : "0");
    if (key == m_lastOsdKey && (now - m_lastOsdMs) < 700) {
        return;
    }
    m_lastOsdKey = key;
    m_lastOsdMs = now;
    emit modeOsdRequested(kind, mode, quickCool);
}

void BackendBridge::handleNumLockEvent(bool enabled)
{
    const qint64 now = QDateTime::currentMSecsSinceEpoch();
    if (m_numGuard.isSettling(now)) {
        return;
    }
    if (m_numLockEnabled != enabled) {
        m_numLockEnabled = enabled;
        emit deviceTogglesChanged();
    }
    if (!m_osdEnabled) {
        return;
    }
    emit modeOsdRequested(QStringLiteral("numLock"), QString(), enabled);
}

void BackendBridge::handleExternalModeChange(uint8_t modeCode, bool quickCool, uint64_t polledWriteSeq)
{
    const qint64 now = QDateTime::currentMSecsSinceEpoch();
    if (!m_ready || m_inflightWrites > 0 || polledWriteSeq != m_writeSeq || now < m_modeHoldUntilMs) {
        return;
    }
    const QString prevMode = m_mode;
    const bool prevQuick = m_quickCool;
    const QString nextMode = modeNameFromCode(modeCode);
    if (nextMode.isEmpty()) {
        return;
    }
    if (nextMode == prevMode && quickCool == prevQuick) {
        return;
    }
    m_mode = nextMode;
    m_quickCool = quickCool;
    if (m_chargeMode && isAcPerformanceMode(m_mode)) {
        m_lastAcMode = m_mode;
    }
    emit modeStateChanged();

    if (modeFamily(m_mode) != modeFamily(prevMode)) {
        emitModeOsd(QStringLiteral("mode"), m_mode, m_quickCool);
        refresh();
    } else if (m_quickCool != prevQuick) {
        emitModeOsd(QStringLiteral("quickCool"), m_mode, m_quickCool);
    }
}

void BackendBridge::handleHardwareModeEvent(uint32_t /*pmode*/, uint64_t eventWriteSeq)
{
    const qint64 now = QDateTime::currentMSecsSinceEpoch();
    if (m_inflightWrites > 0 || eventWriteSeq != m_writeSeq || now < m_modeHoldUntilMs) {
        return;
    }
    // Authoritatively read EC mode & quick-cool state right after BIOS Acpi_ModeEvent fires
    QMetaObject::invokeMethod(
        m_worker,
        [this, eventWriteSeq]() {
            if (eventWriteSeq != m_worker->writeSeq.load() || m_worker->inflightWrites.load() > 0) {
                return;
            }
            QString err;
            uint8_t modeCode = 0xFF;
            uint8_t quick = 0;
            bool ok = false;
            if (m_worker->api.ensureOpen(err) && m_worker->api.poll_mode_fast) {
                if (m_worker->api.poll_mode_fast(m_worker->api.handle, &modeCode, &quick) == 0) {
                    m_worker->lastPolledMode = modeCode;
                    m_worker->lastPolledQuick = quick;
                    ok = true;
                }
            }
            if (!ok) {
                return;
            }
            QMetaObject::invokeMethod(
                this,
                [this, modeCode, q = (quick != 0), eventWriteSeq]() {
                    const qint64 nowDone = QDateTime::currentMSecsSinceEpoch();
                    if (m_inflightWrites > 0 || eventWriteSeq != m_writeSeq || nowDone < m_modeHoldUntilMs) {
                        return;
                    }
                    const QString prevMode = m_mode;
                    const bool prevQuick = m_quickCool;
                    const QString nextMode = modeNameFromCode(modeCode);
                    if (!nextMode.isEmpty()) {
                        m_mode = nextMode;
                        if (m_chargeMode && isAcPerformanceMode(m_mode)) {
                            m_lastAcMode = m_mode;
                        }
                    }
                    m_quickCool = q;
                    emit modeStateChanged();

                    if (m_quickCool != prevQuick && modeFamily(m_mode) == modeFamily(prevMode)) {
                        emitModeOsd(QStringLiteral("quickCool"), m_mode, m_quickCool);
                    } else if (!m_mode.isEmpty()) {
                        emitModeOsd(QStringLiteral("mode"), m_mode, m_quickCool);
                    }
                    if (!prevMode.isEmpty() && m_mode != prevMode) {
                        refresh();
                    }
                },
                Qt::QueuedConnection);
        },
        Qt::QueuedConnection);
}

void BackendBridge::setBusyCount(int delta)
{
    m_inflightWrites = std::max(0, m_inflightWrites + delta);
    if (m_worker) {
        m_worker->inflightWrites.store(m_inflightWrites);
    }
    const bool nextBusy = m_inflightWrites > 0;
    if (nextBusy != m_busy) {
        m_busy = nextBusy;
        emit busyChanged();
    }
}

void BackendBridge::refreshSilent()
{
    if (!m_worker || m_inflightWrites > 0) return;
    if (m_silentRefreshPending.exchange(true)) return;
    const uint64_t opSeq = m_writeSeq;
    QMetaObject::invokeMethod(m_worker, [this, opSeq]() {
        QString err;
        QByteArray json;
        bool ok = false;
        if (m_worker->api.ensureOpen(err)) {
            char *out = nullptr;
            char *cerr = nullptr;
            if (m_worker->api.status_json(m_worker->api.handle, &out, &cerr) == 0) {
                json = m_worker->api.takeBytes(out);
                ok = true;
            } else {
                m_worker->api.takeString(cerr);
            }
        }
        const bool officialRunning = m_worker->checkOfficialRunning(false);
        QMetaObject::invokeMethod(this, [this, ok, json, officialRunning, opSeq]() {
            m_silentRefreshPending.store(false);
            updateOfficialAppRunning(officialRunning);
            if (ok && m_writeSeq == opSeq && m_inflightWrites == 0) {
                parseStatus(json, false, false);
            }
        }, Qt::QueuedConnection);
    }, Qt::QueuedConnection);
}

void BackendBridge::refresh()
{
    refreshDeviceToggles();
    setBusyCount(+1);
    const uint64_t opSeq = m_writeSeq;
    QMetaObject::invokeMethod(m_worker, [this, opSeq]() {
        QString err;
        QByteArray json;
        bool ok = false;
        if (m_worker->api.ensureOpen(err)) {
            m_worker->syncOsdWatchers();
            char *out = nullptr;
            char *cerr = nullptr;
            if (m_worker->api.status_json(m_worker->api.handle, &out, &cerr) == 0) {
                json = m_worker->api.takeBytes(out);
                ok = true;
            } else {
                err = m_worker->api.takeString(cerr);
            }
        }
        const bool officialRunning = m_worker->checkOfficialRunning(true);
        QMetaObject::invokeMethod(this, [this, ok, json, err, officialRunning, opSeq]() {
            setBusyCount(-1);
            updateOfficialAppRunning(officialRunning);
            if (ok) {
                if (m_writeSeq == opSeq && m_inflightWrites == 0) {
                    parseStatus(json);
                }
            } else {
                appendLog(QString("[ERROR] status: %1").arg(err));
                m_message = err;
                emit settingsChanged();
                emit toastRequested(err, true);
            }
        }, Qt::QueuedConnection);
    }, Qt::QueuedConnection);
}

void BackendBridge::refreshTelemetry(bool includeGpuDetail)
{
    if (m_inflightWrites > 0 || m_telemetryPending.exchange(true)) {
        return;
    }
    const uint64_t opSeq = m_writeSeq;
    QMetaObject::invokeMethod(m_worker, [this, includeGpuDetail, opSeq]() {
        QString err;
        bool ok = false;
        bool usedRaw = false;
        XPteraTelemetryRaw raw{};
        QByteArray json;
        if (m_worker->api.ensureOpen(err)) {
            char *cerr = nullptr;
            if (m_worker->api.telemetry_raw) {
                if (m_worker->api.telemetry_raw(m_worker->api.handle, includeGpuDetail, &raw, &cerr) == 0) {
                    ok = true;
                    usedRaw = true;
                } else {
                    m_worker->api.takeString(cerr);
                }
            } else {
                char *out = nullptr;
                if (m_worker->api.telemetry_json(m_worker->api.handle, &out, &cerr) == 0) {
                    json = m_worker->api.takeBytes(out);
                    ok = true;
                } else {
                    m_worker->api.takeString(cerr);
                }
            }
        }
        const bool officialRunning = m_worker->checkOfficialRunning(false);
        QMetaObject::invokeMethod(this, [this, ok, usedRaw, raw, includeGpuDetail, json, officialRunning, opSeq]() {
            m_telemetryPending.store(false);
            updateOfficialAppRunning(officialRunning);
            // Ignore stale telemetry if a user write started or is currently in-flight
            if (ok && m_inflightWrites == 0 && m_writeSeq == opSeq) {
                if (usedRaw) {
                    const QString prevMode = m_mode;
                    const bool prevQuickCool = m_quickCool;
                    const QString nextMode = modeNameFromCode(raw.performance_mode_code);
                    const bool nextQuickCool = raw.quick_cool != 0;
                    const bool modeChanged = (!nextMode.isEmpty() && nextMode != m_mode) || (nextQuickCool != m_quickCool);
                    if (!nextMode.isEmpty()) m_mode = nextMode;
                    m_quickCool = nextQuickCool;

                    const bool prevPowerKnown = m_hasPowerState;
                    const bool prevAc = m_acOnline;
                    const bool prevCharge = m_chargeMode;
                    const bool nextAc = raw.ac_online != 0;
                    const bool nextCharge = raw.charge_mode != 0;
                    const int nextBat = static_cast<int>(raw.battery_percent);
                    const bool pwrChanged = !m_hasPowerState || (nextAc != m_acOnline) || (nextCharge != m_chargeMode) || (nextBat != m_batteryPercent);
                    const bool powerTransition = prevPowerKnown && (nextAc != prevAc);
                    const bool chargeTransition = prevPowerKnown && (nextCharge != prevCharge);
                    m_acOnline = nextAc;
                    m_chargeMode = nextCharge;
                    m_batteryPercent = nextBat;
                    m_hasPowerState = true;

                    bool gpuIdChanged = false;
                    if (raw.cpu_max_rpm > 0 && static_cast<int>(raw.cpu_max_rpm) != m_cpuFanMax) {
                        m_cpuFanMax = static_cast<int>(raw.cpu_max_rpm);
                        gpuIdChanged = true;
                    }
                    if (raw.gpu_max_rpm > 0 && static_cast<int>(raw.gpu_max_rpm) != m_gpuFanMax) {
                        m_gpuFanMax = static_cast<int>(raw.gpu_max_rpm);
                        gpuIdChanged = true;
                    }

                    m_cpuTemperature = static_cast<int>(raw.cpu_temperature);
                    m_cpuUtilization = static_cast<int>(raw.cpu_utilization);
                    m_cpuPowerAvailable = raw.cpu_power_available != 0;
                    m_cpuPowerWatts = static_cast<double>(raw.cpu_power_watts);
                    m_cpuClockMhz = static_cast<int>(raw.cpu_clock_mhz);
                    m_gpuTemperature = static_cast<int>(raw.gpu_temperature);
                    m_cpuFan = static_cast<int>(raw.cpu_rpm);
                    m_gpuFan = static_cast<int>(raw.gpu_rpm);

                    if (includeGpuDetail) {
                        const bool nextAvail = raw.gpu_available != 0;
                        const QString nextName = QString::fromUtf8(raw.gpu_name, static_cast<qsizetype>(strnlen(raw.gpu_name, sizeof(raw.gpu_name))));
                        const double nextLim = static_cast<double>(raw.gpu_power_limit_watts);
                        if (nextAvail != m_gpuAvailable || nextName != m_gpuName || std::abs(nextLim - m_gpuPowerLimitWatts) > 0.05) {
                            m_gpuAvailable = nextAvail;
                            m_gpuName = nextName;
                            m_gpuPowerLimitWatts = nextLim;
                            gpuIdChanged = true;
                        }
                        m_gpuPowerWatts = static_cast<double>(raw.gpu_power_watts);
                        m_gpuCoreClock = static_cast<int>(raw.gpu_core_clock_mhz);
                        m_gpuMemClock = static_cast<int>(raw.gpu_mem_clock_mhz);
                        m_gpuUtilization = static_cast<int>(raw.gpu_utilization);
                    }

                    pushTempHistory(m_cpuTemperature, m_gpuTemperature);

                    if (modeChanged) emit modeStateChanged();
                    if (pwrChanged) emit powerStateChanged();
                    if (gpuIdChanged) emit gpuIdentityChanged();
                    emit telemetryChanged();

                    const bool autoSwitched = reconcileModeForPowerState(
                        m_acOnline, m_chargeMode, powerTransition, chargeTransition, m_ready);
                    if (!autoSwitched && m_ready && !prevMode.isEmpty()) {
                        if (modeFamily(m_mode) != modeFamily(prevMode)) {
                            emitModeOsd(QStringLiteral("mode"), m_mode, m_quickCool);
                            refresh();
                        } else if (m_quickCool != prevQuickCool) {
                            emitModeOsd(QStringLiteral("quickCool"), m_mode, m_quickCool);
                        } else if (m_mode != prevMode) {
                            refresh();
                        }
                    }
                } else {
                    parseTelemetry(json);
                }
            }
        }, Qt::QueuedConnection);
    }, Qt::QueuedConnection);
}

void BackendBridge::dispatchOptimisticWrite(const QString &opKey,
                                            const QString &logLabel,
                                            std::function<void()> rollbackFn,
                                            std::function<int(void *, char **)> workerFn,
                                            bool resyncOnSuccess)
{
    setBusyCount(+1);
    const uint64_t opSeq = ++m_writeSeq;
    if (m_worker) {
        m_worker->writeSeq.store(opSeq);
    }

    OpKeyState &st = m_opKeys[opKey];
    const uint64_t keySeqVal = st.latestSeq->fetch_add(1) + 1;
    if (st.inflight == 0) {
        st.baselineRollback = rollbackFn;
    }
    ++st.inflight;
    std::shared_ptr<std::atomic<uint64_t>> keySeq = st.latestSeq;

    QMetaObject::invokeMethod(
        m_worker,
        [this, opKey, logLabel, rollbackFn = std::move(rollbackFn), workerFn = std::move(workerFn),
         resyncOnSuccess, opSeq, keySeq, keySeqVal]() {
            if (keySeqVal != keySeq->load()) {
                QMetaObject::invokeMethod(
                    this,
                    [this, opKey, keySeq, keySeqVal]() {
                        auto it = m_opKeys.find(opKey);
                        if (it != m_opKeys.end()) {
                            it->inflight = std::max(0, it->inflight - 1);
                            if (keySeqVal == keySeq->load() && it->inflight == 0) {
                                it->baselineRollback = nullptr;
                            }
                        }
                        setBusyCount(-1);
                    },
                    Qt::QueuedConnection);
                return;
            }

            QString err;
            QByteArray statusJson;
            bool ok = false;
            if (m_worker->api.ensureOpen(err)) {
                char *cerr = nullptr;
                if (workerFn(m_worker->api.handle, &cerr) == 0) {
                    ok = true;
                    if (resyncOnSuccess && keySeqVal == keySeq->load()) {
                        char *out = nullptr;
                        char *serr = nullptr;
                        if (m_worker->api.status_json(m_worker->api.handle, &out, &serr) == 0) {
                            statusJson = m_worker->api.takeBytes(out);
                        } else {
                            m_worker->api.takeString(serr);
                        }
                    }
                } else {
                    err = m_worker->api.takeString(cerr);
                    if (keySeqVal == keySeq->load()) {
                        char *out = nullptr;
                        char *serr = nullptr;
                        if (m_worker->api.status_json(m_worker->api.handle, &out, &serr) == 0) {
                            statusJson = m_worker->api.takeBytes(out);
                        } else {
                            m_worker->api.takeString(serr);
                        }
                    }
                }
            }

            QMetaObject::invokeMethod(
                this,
                [this, opKey, ok, statusJson, err, logLabel, rollbackFn, opSeq, keySeq, keySeqVal]() {
                    std::function<void()> baseRollback;
                    auto it = m_opKeys.find(opKey);
                    if (it != m_opKeys.end()) {
                        it->inflight = std::max(0, it->inflight - 1);
                        if (keySeqVal == keySeq->load()) {
                            baseRollback = std::move(it->baselineRollback);
                            it->baselineRollback = nullptr;
                        }
                    }
                    setBusyCount(-1);

                    // Newer click for this exact control owns the UI — never roll back or snap UI back!
                    if (keySeqVal != keySeq->load()) {
                        return;
                    }

                    if (opKey == QLatin1String("mode") || opKey == QLatin1String("quick-cool")) {
                        m_modeHoldUntilMs = QDateTime::currentMSecsSinceEpoch() + 800;
                    }

                    if (ok) {
                        appendLog(QString("[OK] %1").arg(logLabel));
                        if (!statusJson.isEmpty() && m_inflightWrites == 0 && m_writeSeq == opSeq) {
                            parseStatus(statusJson);
                        }
                    } else {
                        appendLog(QString("[ERROR] %1: %2").arg(logLabel, err));
                        if (!statusJson.isEmpty() && m_inflightWrites == 0 && m_writeSeq == opSeq) {
                            parseStatus(statusJson);
                        } else if (baseRollback) {
                            baseRollback();
                        } else if (rollbackFn) {
                            rollbackFn();
                        }
                        emit toastRequested(err.isEmpty() ? (logLabel + " 执行失败，已恢复原状态") : err, true);
                    }
                },
                Qt::QueuedConnection);
        },
        Qt::QueuedConnection);
}

bool BackendBridge::isBatteryPerformanceMode(const QString &mode)
{
    return mode == QLatin1String("QuietBattery") || mode == QLatin1String("BalancedBattery");
}

bool BackendBridge::isAcPerformanceMode(const QString &mode)
{
    return mode == QLatin1String("Quiet")
        || mode == QLatin1String("Balanced")
        || mode == QLatin1String("Performance")
        || mode == QLatin1String("Custom");
}

void BackendBridge::setPerformanceMode(const QString &mode)
{
    applyPerformanceModeInternal(mode, true);
}

void BackendBridge::applyPerformanceModeInternal(const QString &mode, bool showOsd)
{
    const QString prevMode = m_mode;
    const QString lower = mode.trimmed().toLower();
    QString ffiMode = lower;
    if (lower == QLatin1String("quiet") || lower == QLatin1String("quiet-battery") || lower == QLatin1String("quietbattery")) {
        m_mode = m_chargeMode ? QStringLiteral("Quiet") : QStringLiteral("QuietBattery");
        ffiMode = QStringLiteral("quiet");
    } else if (lower == QLatin1String("balanced") || lower == QLatin1String("balanced-battery") || lower == QLatin1String("balancedbattery")) {
        m_mode = m_chargeMode ? QStringLiteral("Balanced") : QStringLiteral("BalancedBattery");
        ffiMode = QStringLiteral("balanced");
    } else if (lower == QLatin1String("performance")) {
        if (m_chargeMode) {
            m_mode = QStringLiteral("Performance");
            ffiMode = QStringLiteral("performance");
        } else {
            m_mode = QStringLiteral("QuietBattery");
            ffiMode = QStringLiteral("quiet");
        }
    } else if (lower == QLatin1String("custom")) {
        if (m_chargeMode) {
            m_mode = QStringLiteral("Custom");
            ffiMode = QStringLiteral("custom");
        } else {
            m_mode = QStringLiteral("QuietBattery");
            ffiMode = QStringLiteral("quiet");
        }
    }
    if (m_chargeMode && isAcPerformanceMode(m_mode)) {
        m_lastAcMode = m_mode;
    }
    m_modeHoldUntilMs = QDateTime::currentMSecsSinceEpoch() + 2500;
    emit modeStateChanged();
    if (showOsd) {
        emitModeOsd(QStringLiteral("mode"), m_mode, m_quickCool);
    }

    const QByteArray modeUtf8 = ffiMode.toUtf8();
    dispatchOptimisticWrite(
        QStringLiteral("mode"),
        QString("set-mode %1").arg(ffiMode),
        [this, prevMode]() {
            m_mode = prevMode;
            emit modeStateChanged();
        },
        [this, modeUtf8](void *h, char **cerr) {
            return m_worker->api.set_mode(h, modeUtf8.constData(), cerr);
        },
        true);
}

bool BackendBridge::reconcileModeForPowerState(bool acOnline,
                                               bool chargeMode,
                                               bool powerTransition,
                                               bool chargeTransition,
                                               bool allowOsd)
{
    if (m_isScreenshotMode || m_inflightWrites > 0 || m_officialAppRunning) {
        return false;
    }
    if (chargeMode) {
        if (!powerTransition && !chargeTransition && isAcPerformanceMode(m_mode)) {
            m_lastAcMode = m_mode;
        }
        if (powerTransition || chargeTransition || isBatteryPerformanceMode(m_mode)) {
            const QString target = isAcPerformanceMode(m_lastAcMode)
                ? m_lastAcMode
                : QStringLiteral("Balanced");
            if (m_mode != target) {
                applyPerformanceModeInternal(target, allowOsd);
                return true;
            }
        }
    } else if (acOnline) {
        // External PD / low-power adapter: EC restricts BRAM[96] to 4/5 while OS reports AC online.
        if (powerTransition || chargeTransition || isAcPerformanceMode(m_mode)) {
            if (m_mode != QLatin1String("BalancedBattery")) {
                applyPerformanceModeInternal(QStringLiteral("balanced"), allowOsd);
                return true;
            }
        }
    } else {
        if (powerTransition || isAcPerformanceMode(m_mode)) {
            if (m_mode != QLatin1String("QuietBattery")) {
                applyPerformanceModeInternal(QStringLiteral("quiet"), allowOsd);
                return true;
            }
        }
    }
    return false;
}

void BackendBridge::setPowerLimits(int spl, int sppt, int fppt, int tjmax, bool tjmaxEnabled)
{
    const int prevSpl = m_spl, prevSppt = m_sppt, prevFppt = m_fppt, prevTjmax = m_tjmax;
    const bool prevTjEn = m_tjmaxEnabled;

    m_spl = spl;
    m_sppt = sppt;
    m_fppt = fppt;
    m_tjmax = tjmax;
    m_tjmaxEnabled = tjmaxEnabled;
    emit settingsChanged();

    dispatchOptimisticWrite(
        QStringLiteral("power-limits"),
        QString("set-power %1/%2/%3W tj=%4(%5)").arg(spl).arg(sppt).arg(fppt).arg(tjmax).arg(tjmaxEnabled),
        [this, prevSpl, prevSppt, prevFppt, prevTjmax, prevTjEn]() {
            m_spl = prevSpl;
            m_sppt = prevSppt;
            m_fppt = prevFppt;
            m_tjmax = prevTjmax;
            m_tjmaxEnabled = prevTjEn;
            emit settingsChanged();
        },
        [this, spl, sppt, fppt, tjmax, tjmaxEnabled](void *h, char **cerr) {
            return m_worker->api.set_power_limits(
                h, static_cast<uint8_t>(spl), static_cast<uint8_t>(sppt),
                static_cast<uint8_t>(fppt), static_cast<uint8_t>(tjmax), tjmaxEnabled, cerr);
        });
}

void BackendBridge::setQuickCool(bool enabled)
{
    const bool prev = m_quickCool;
    m_quickCool = enabled;
    emit modeStateChanged();
    emitModeOsd(QStringLiteral("quickCool"), m_mode, m_quickCool);

    dispatchOptimisticWrite(
        QStringLiteral("quick-cool"),
        enabled ? "quick-cool on" : "quick-cool off",
        [this, prev]() {
            m_quickCool = prev;
            emit modeStateChanged();
        },
        [this, enabled](void *h, char **cerr) {
            return m_worker->api.set_quick_cool(h, enabled, cerr);
        });
}

void BackendBridge::setBatteryHealth(const QString &mode)
{
    const QString prev = m_batteryHealth;
    if (mode == "standard") m_batteryHealth = "Standard";
    else if (mode == "balanced") m_batteryHealth = "Balanced";
    else if (mode == "long-life") m_batteryHealth = "LongLife";
    emit settingsChanged();

    const QByteArray modeUtf8 = mode.toUtf8();
    dispatchOptimisticWrite(
        QStringLiteral("battery-health"),
        "set-battery " + mode,
        [this, prev]() {
            m_batteryHealth = prev;
            emit settingsChanged();
        },
        [this, modeUtf8](void *h, char **cerr) {
            return m_worker->api.set_battery_health(h, modeUtf8.constData(), cerr);
        });
}

void BackendBridge::setLight(bool enabled, int brightness, int red, int green, int blue,
                             const QString &effect, bool colorSpecify)
{
    const bool prevEn = m_lightEnabled;
    const int prevBr = m_lightBrightness;
    const int prevR = m_lightRed, prevG = m_lightGreen, prevB = m_lightBlue;
    const QString prevEff = m_lightEffect;
    const bool prevSpec = m_lightColorSpecify;

    const int clBr = std::clamp(brightness, 0, 100);
    const int clR = std::clamp(red, 0, 255);
    const int clG = std::clamp(green, 0, 255);
    const int clB = std::clamp(blue, 0, 255);
    QString normEff = "Always";
    const QString lower = effect.toLower();
    if (lower == "breath") normEff = "Breath";
    else if (lower == "gradualchange" || lower == "gradual-change") normEff = "GradualChange";

    m_lightEnabled = enabled;
    m_lightBrightness = clBr;
    m_lightRed = clR;
    m_lightGreen = clG;
    m_lightBlue = clB;
    m_lightEffect = normEff;
    m_lightColorSpecify = colorSpecify;
    emit settingsChanged();

    const QByteArray effectUtf8 = normEff.toLower().toUtf8();
    dispatchOptimisticWrite(
        QStringLiteral("light"),
        QString("set-light %1 %2% rgb(%3,%4,%5) %6(%7)")
            .arg(enabled ? "on" : "off").arg(clBr).arg(clR).arg(clG).arg(clB).arg(normEff).arg(colorSpecify),
        [this, prevEn, prevBr, prevR, prevG, prevB, prevEff, prevSpec]() {
            m_lightEnabled = prevEn;
            m_lightBrightness = prevBr;
            m_lightRed = prevR;
            m_lightGreen = prevG;
            m_lightBlue = prevB;
            m_lightEffect = prevEff;
            m_lightColorSpecify = prevSpec;
            emit settingsChanged();
        },
        [this, enabled, clBr, clR, clG, clB, effectUtf8, colorSpecify](void *h, char **cerr) {
            return m_worker->api.set_light(
                h, enabled, static_cast<uint8_t>(clBr), static_cast<uint8_t>(clR),
                static_cast<uint8_t>(clG), static_cast<uint8_t>(clB),
                effectUtf8.constData(), colorSpecify, cerr);
        });
}

void BackendBridge::resetLight()
{
    const bool prevEn = m_lightEnabled;
    const int prevBr = m_lightBrightness;
    const int prevR = m_lightRed, prevG = m_lightGreen, prevB = m_lightBlue;
    const QString prevEff = m_lightEffect;
    const bool prevSpec = m_lightColorSpecify;
    const int prevSleep = m_lightSleepSeconds;

    // Official Reset defaults: GradualChange, RGB(38,167,145), 100%, auto-sleep=0
    m_lightEnabled = true;
    m_lightBrightness = 100;
    m_lightRed = 38;
    m_lightGreen = 167;
    m_lightBlue = 145;
    m_lightEffect = "GradualChange";
    m_lightColorSpecify = false;
    m_lightSleepSeconds = 0;
    emit settingsChanged();

    dispatchOptimisticWrite(
        QStringLiteral("light"),
        "reset-light",
        [this, prevEn, prevBr, prevR, prevG, prevB, prevEff, prevSpec, prevSleep]() {
            m_lightEnabled = prevEn;
            m_lightBrightness = prevBr;
            m_lightRed = prevR;
            m_lightGreen = prevG;
            m_lightBlue = prevB;
            m_lightEffect = prevEff;
            m_lightColorSpecify = prevSpec;
            m_lightSleepSeconds = prevSleep;
            emit settingsChanged();
        },
        [this](void *h, char **cerr) {
            return m_worker->api.reset_light(h, cerr);
        },
        /*resyncOnSuccess=*/true);
}

void BackendBridge::setLightSleepSeconds(int seconds)
{
    const int prev = m_lightSleepSeconds;
    const uint16_t units = static_cast<uint16_t>(std::clamp(seconds, 0, 65535));
    m_lightSleepSeconds = static_cast<int>(units);
    emit settingsChanged();

    dispatchOptimisticWrite(
        QStringLiteral("light-sleep"),
        QString("set-light-sleep %1").arg(units),
        [this, prev]() {
            m_lightSleepSeconds = prev;
            emit settingsChanged();
        },
        [this, units](void *h, char **cerr) {
            return m_worker->api.set_light_sleep(h, units, cerr);
        });
}

void BackendBridge::setUsbCharging(bool enabled)
{
    const bool prev = m_usbCharging;
    m_usbCharging = enabled;
    emit settingsChanged();

    dispatchOptimisticWrite(
        QStringLiteral("usb-charging"),
        enabled ? "usb-charging on" : "usb-charging off",
        [this, prev]() {
            m_usbCharging = prev;
            emit settingsChanged();
        },
        [this, enabled](void *h, char **cerr) {
            return m_worker->api.set_usb_charging(h, enabled, cerr);
        });
}

void BackendBridge::setWinKeyLock(bool enabled)
{
    const bool prev = m_winKeyLocked;
    m_winKeyLocked = enabled;
    emit settingsChanged();

    dispatchOptimisticWrite(
        QStringLiteral("win-key-lock"),
        enabled ? "win-key-lock on" : "win-key-lock off",
        [this, prev]() {
            m_winKeyLocked = prev;
            emit settingsChanged();
        },
        [this, enabled](void *h, char **cerr) {
            return m_worker->api.set_win_key_lock(h, enabled, cerr);
        });
}

void BackendBridge::setFnKeyLock(bool enabled)
{
    const bool prev = m_fnKeyLocked;
    m_fnKeyLocked = enabled;
    emit settingsChanged();

    dispatchOptimisticWrite(
        QStringLiteral("fn-key-lock"),
        enabled ? "fn-key-lock on" : "fn-key-lock off",
        [this, prev]() {
            m_fnKeyLocked = prev;
            emit settingsChanged();
        },
        [this, enabled](void *h, char **cerr) {
            return m_worker->api.set_fn_key_lock(h, enabled, cerr);
        });
}

void BackendBridge::setAutoPowerOn(bool enabled)
{
    const bool prev = m_autoPowerOn;
    m_autoPowerOn = enabled;
    emit settingsChanged();

    dispatchOptimisticWrite(
        QStringLiteral("auto-power-on"),
        enabled ? "auto-power-on on" : "auto-power-on off",
        [this, prev]() {
            m_autoPowerOn = prev;
            emit settingsChanged();
        },
        [this, enabled](void *h, char **cerr) {
            return m_worker->api.set_auto_power_on(h, enabled, cerr);
        });
}

void BackendBridge::updateOfficialAppRunning(bool running)
{
    if (m_officialAppRunning == running) {
        return;
    }
    m_officialAppRunning = running;
    appendLog(running
                  ? "[WARN] 检测到官方 ControlCenter.exe 正在后台运行，可能互相覆盖或串改 EC 数据"
                  : "[INFO] 后台官方 ControlCenter.exe 已退出");
    emit diagnosticsChanged();
}

void BackendBridge::updateFanCurveAnomalyState(bool logOnDetect)
{
    const bool inCustom = (m_mode == "Custom");
    const bool tempsBad = inCustom && !m_fanCurve.isEmpty()
        && (!fanTempsMonotonic(m_fanCurve, "cpu_up", false) || !fanTempsMonotonic(m_fanCurve, "gpu_up", false));
    const bool speedsBad = inCustom && !m_fanCurve.isEmpty()
        && (!fanSpeedsMonotonic(m_fanCurve, "cpu_speed") || !fanSpeedsMonotonic(m_fanCurve, "gpu_speed"));

    m_fanCurveTempsMalformed = tempsBad;
    m_fanCurveSpeedsMalformed = speedsBad;

    if (tempsBad && speedsBad) {
        m_fanCurveAnomalyHint = "检测到 EC 风扇温控阈值与档位转速存在串档异常（常见于官方控制台并发写入 EC 导致），当前已按标准温度轴兼容显示。";
    } else if (tempsBad) {
        m_fanCurveAnomalyHint = "检测到 EC 温控节点非单调/越界（常见于官方控制台并发写入串档），当前已自动按 10~100°C 标准轴兼容显示。";
    } else if (speedsBad) {
        m_fanCurveAnomalyHint = "检测到 EC 风扇档位转速存在倒挂（例如 0 档高于 1 档），可能由官方控制台并发写入串档或跨软件冲突引起。";
    } else {
        m_fanCurveAnomalyHint.clear();
        m_loggedCurveAnomaly = false;
    }

    if ((tempsBad || speedsBad) && logOnDetect && !m_loggedCurveAnomaly) {
        m_loggedCurveAnomaly = true;
        appendLog(QString("[WARN] %1").arg(m_fanCurveAnomalyHint));
    }
}

void BackendBridge::writeFanCurveInternal(const QVariantList &curve, bool repairSpeeds)
{
    if (curve.size() != 10) {
        emit toastRequested("风扇曲线数据无效（需 10 档）", true);
        return;
    }

    QVariantList sanitized;
    std::vector<uint8_t> bytes;
    bool fixedTemps = false;
    bool fixedSpeeds = false;
    sanitizeFanCurveData(curve, repairSpeeds, sanitized, bytes, fixedTemps, fixedSpeeds);

    const QVariantList prevCurve = m_fanCurve;
    m_fanCurve = sanitized;
    updateFanCurveAnomalyState(false);
    emit settingsChanged();

    dispatchOptimisticWrite(
        QStringLiteral("fan-curve"),
        repairSpeeds ? "repair-fan-curve" : "set-fan-curve",
        [this, prevCurve]() {
            m_fanCurve = prevCurve;
            updateFanCurveAnomalyState(false);
            emit settingsChanged();
        },
        [this, bytes = std::move(bytes)](void *h, char **cerr) {
            return m_worker->api.set_fan_curve(h, bytes.data(), bytes.size(), cerr);
        },
        false);
}

void BackendBridge::setFanCurve(const QVariantList &curve)
{
    writeFanCurveInternal(curve, false);
}

void BackendBridge::repairFanCurve(const QVariantList &curve)
{
    writeFanCurveInternal(curve, true);
}

void BackendBridge::resetFanCurveDefault()
{
    // Scale default curve proportionally from EC-reported hardware fan ceiling (never hardcode SKU RPMs)
    const int cpuMax = m_cpuFanMax > 0 ? m_cpuFanMax : 5000;
    const int gpuMax = m_gpuFanMax > 0 ? m_gpuFanMax : 5000;
    const int pctCurve[10] = {0, 40, 40, 44, 48, 56, 65, 75, 86, 96};

    QVariantList curve;
    for (int i = 0; i < 10; ++i) {
        QVariantMap row;
        const int cpuRaw = std::min(cpuMax / 100, static_cast<int>(std::lround(cpuMax * pctCurve[i] / 10000.0)));
        const int gpuRaw = std::min(gpuMax / 100, static_cast<int>(std::lround(gpuMax * pctCurve[i] / 10000.0)));
        const int down = (i == 0) ? 0 : (i * 10 - 5);
        const int up = (i == 9) ? 255 : ((i + 1) * 10);
        row.insert("cpu_speed", cpuRaw);
        row.insert("gpu_speed", gpuRaw);
        row.insert("cpu_down", down);
        row.insert("cpu_up", up);
        row.insert("gpu_down", down);
        row.insert("gpu_up", up);
        curve.append(row);
    }
    setFanCurve(curve);
}

void BackendBridge::setFanSensitivity(const QString &mode)
{
    const QString prev = m_fanSensitivity;
    const QString lower = mode.toLower();
    if (lower == "default") m_fanSensitivity = "Default";
    else if (lower == "fast") m_fanSensitivity = "Fast";
    else if (lower == "slow") m_fanSensitivity = "Slow";
    emit settingsChanged();

    const QByteArray modeUtf8 = lower.toUtf8();
    dispatchOptimisticWrite(
        QStringLiteral("fan-sensitivity"),
        "set-fan-sensitivity " + lower,
        [this, prev]() {
            m_fanSensitivity = prev;
            emit settingsChanged();
        },
        [this, modeUtf8](void *h, char **cerr) {
            return m_worker->api.set_fan_sensitivity(h, modeUtf8.constData(), cerr);
        });
}

void BackendBridge::setEcSleep(bool enabled, int days)
{
    const bool prevEn = m_ecSleepEnabled;
    const int prevDays = m_ecSleepDays;
    // EC 01.09 (0xD1C7) accepts 1..60 days (values outside 1..60 fall back to 3)
    const uint8_t d = static_cast<uint8_t>(std::clamp(days, 1, 60));

    m_ecSleepEnabled = enabled;
    m_ecSleepDays = static_cast<int>(d);
    emit settingsChanged();

    dispatchOptimisticWrite(
        QStringLiteral("ec-sleep"),
        QString("set-ec-sleep %1 %2d").arg(enabled ? "on" : "off").arg(d),
        [this, prevEn, prevDays]() {
            m_ecSleepEnabled = prevEn;
            m_ecSleepDays = prevDays;
            emit settingsChanged();
        },
        [this, enabled, d](void *h, char **cerr) {
            return m_worker->api.set_ec_sleep(h, enabled, d, cerr);
        });
}

void BackendBridge::setGpuMode(const QString &mode)
{
    const QString prev = m_gpuMode;
    const QString lower = mode.toLower();
    if (lower == "hybrid") m_gpuMode = "Hybrid";
    else if (lower == "discrete") m_gpuMode = "Discrete";
    else if (lower == "integrated") m_gpuMode = "Integrated";
    emit settingsChanged();

    const QByteArray modeUtf8 = lower.toUtf8();
    dispatchOptimisticWrite(
        QStringLiteral("gpu-mode"),
        "set-gpu-mode " + lower,
        [this, prev]() {
            m_gpuMode = prev;
            emit settingsChanged();
        },
        [this, modeUtf8](void *h, char **cerr) {
            return m_worker->api.set_gpu_mode(h, modeUtf8.constData(), cerr);
        });
}

void BackendBridge::restartSystem()
{
#ifdef Q_OS_WINDOWS
    QProcess::startDetached("shutdown", {"/r", "/t", "0"});
#else
    QProcess::startDetached("systemctl", {"reboot"});
#endif
}

void BackendBridge::clearLog()
{
    m_log.clear();
    emit logChanged();
}

void BackendBridge::appendLog(const QString &message)
{
    const QString ts = QDateTime::currentDateTime().toString("HH:mm:ss");
    m_log.prepend(QString("[%1] %2").arg(ts, message));
    if (m_log.size() > 200) {
        m_log.removeLast();
    }
    emit logChanged();
}

void BackendBridge::applyCpuTelemetry(const QJsonObject &cpu)
{
    m_cpuUtilization = cpu.value("utilization_percent").toInt();
    m_cpuPowerAvailable = cpu.value("power_available").toBool();
    m_cpuPowerWatts = cpu.value("power_watts").toDouble();
    m_cpuClockMhz = cpu.value("clock_mhz").toInt();
}

void BackendBridge::applyGpuTelemetry(const QJsonObject &gpu)
{
    m_gpuAvailable = gpu.value("available").toBool();
    m_gpuName = gpu.value("name").toString();
    m_gpuPowerWatts = gpu.value("power_watts").toDouble();
    m_gpuPowerLimitWatts = gpu.value("power_limit_watts").toDouble();
    m_gpuCoreClock = gpu.value("graphics_clock_mhz").toInt();
    m_gpuMemClock = gpu.value("memory_clock_mhz").toInt();
    m_gpuUtilization = gpu.value("utilization_percent").toInt();
}

void BackendBridge::pushTempHistory(int cpuTemp, int gpuTemp)
{
    constexpr int kMaxPoints = 30;
    m_cpuTempHistory.append(cpuTemp);
    if (m_cpuTempHistory.size() > kMaxPoints) {
        m_cpuTempHistory.removeFirst();
    }
    m_gpuTempHistory.append(gpuTemp);
    if (m_gpuTempHistory.size() > kMaxPoints) {
        m_gpuTempHistory.removeFirst();
    }
}

void BackendBridge::parseTelemetry(const QByteArray &output)
{
    QJsonParseError error{};
    const QJsonDocument document = QJsonDocument::fromJson(output, &error);
    if (error.error != QJsonParseError::NoError || !document.isObject()) {
        return;
    }
    const QJsonObject tel = document.object().value("telemetry").toObject();
    const QJsonObject thermal = tel.value("thermal_state").toObject();
    const QJsonObject fan = tel.value("fan_state").toObject();
    const QJsonObject power = tel.value("power_state").toObject();
    const QJsonObject cpu = tel.value("cpu_telemetry").toObject();
    const QJsonObject gpu = tel.value("gpu_telemetry").toObject();

    const bool prevPowerKnown = m_hasPowerState;
    const bool prevAc = m_acOnline;
    const bool prevCharge = m_chargeMode;
    const QString prevMode = m_mode;
    m_mode = tel.value("performance_mode").toString();
    m_quickCool = tel.value("quick_cool").toBool();
    m_cpuTemperature = thermal.value("cpu_temperature").toInt();
    m_gpuTemperature = thermal.value("gpu_temperature").toInt();
    m_cpuFan = fan.value("cpu_rpm").toInt();
    m_gpuFan = fan.value("gpu_rpm").toInt();
    if (fan.value("cpu_max_rpm").toInt() > 0) m_cpuFanMax = fan.value("cpu_max_rpm").toInt();
    if (fan.value("gpu_max_rpm").toInt() > 0) m_gpuFanMax = fan.value("gpu_max_rpm").toInt();
    m_batteryPercent = power.value("battery_percent").toInt();
    m_acOnline = power.value("ac_online").toBool();
    m_chargeMode = power.value("charge_mode").toBool(m_acOnline);
    m_hasPowerState = true;
    const bool powerTransition = prevPowerKnown && (m_acOnline != prevAc);
    const bool chargeTransition = prevPowerKnown && (m_chargeMode != prevCharge);
    applyCpuTelemetry(cpu);
    applyGpuTelemetry(gpu);
    pushTempHistory(m_cpuTemperature, m_gpuTemperature);

    emit modeStateChanged();
    emit powerStateChanged();
    emit gpuIdentityChanged();
    emit telemetryChanged();
    const bool autoSwitched = reconcileModeForPowerState(
        m_acOnline, m_chargeMode, powerTransition, chargeTransition, m_ready);
    if (!autoSwitched && !prevMode.isEmpty() && m_mode != prevMode) {
        // Switching modes changes EC fan table, RPM ceilings, and custom-mode state
        refresh();
    }
}

void BackendBridge::parseStatus(const QByteArray &output, bool pushHistory, bool logAnomaly)
{
    QJsonParseError error{};
    const QJsonDocument document = QJsonDocument::fromJson(output, &error);
    if (error.error != QJsonParseError::NoError || !document.isObject()) {
        m_message = "invalid backend JSON";
        emit settingsChanged();
        return;
    }

    const QJsonObject root = document.object();
    m_backend = root.value("backend").toString();
    const QJsonObject status = root.value("status").toObject();
    const QJsonObject thermal = status.value("thermal_state").toObject();
    const QJsonObject fan = status.value("fan_state").toObject();
    const QJsonObject limits = status.value("power_limits").toObject();
    const QJsonObject power = status.value("power_state").toObject();
    const QJsonObject machine = status.value("machine_info").toObject();
    const QJsonObject light = status.value("light_state").toObject();
    const QJsonObject fanCurve = status.value("fan_curve").toObject();
    const QJsonObject ecSleep = status.value("ec_sleep").toObject();
    const QJsonObject cpu = status.value("cpu_telemetry").toObject();
    const QJsonObject gpu = status.value("gpu_telemetry").toObject();

    const bool prevPowerKnown = m_hasPowerState;
    const bool prevAc = m_acOnline;
    const bool prevCharge = m_chargeMode;
    m_mode = status.value("performance_mode").toString();
    m_quickCool = status.value("quick_cool").toBool();
    m_cpuTemperature = thermal.value("cpu_temperature").toInt();
    m_gpuTemperature = thermal.value("gpu_temperature").toInt();
    m_cpuFan = fan.value("cpu_rpm").toInt();
    m_gpuFan = fan.value("gpu_rpm").toInt();
    m_cpuFanMax = fan.value("cpu_max_rpm").toInt();
    m_gpuFanMax = fan.value("gpu_max_rpm").toInt();
    m_batteryPercent = power.value("battery_percent").toInt();
    m_acOnline = power.value("ac_online").toBool();
    m_chargeMode = power.value("charge_mode").toBool(m_acOnline);
    m_hasPowerState = true;
    const bool powerTransition = prevPowerKnown && (m_acOnline != prevAc);
    const bool chargeTransition = prevPowerKnown && (m_chargeMode != prevCharge);
    applyCpuTelemetry(cpu);
    applyGpuTelemetry(gpu);
    if (pushHistory) {
        pushTempHistory(m_cpuTemperature, m_gpuTemperature);
    }

    m_cpuName = machine.value("cpu_name").toString();
    m_ecVersion = machine.value("ec_version").toString();
    const QJsonValue ssidVal = machine.value("ssid");
    if (ssidVal.isDouble()) {
        m_ssid = QString("0x%1").arg(ssidVal.toInt(), 4, 16, QChar('0')).toUpper();
    } else if (ssidVal.isString()) {
        m_ssid = ssidVal.toString();
    } else {
        m_ssid = "--";
    }
    m_skuId = machine.value("sku_id").toInt();
    m_phase = machine.value("phase").toString();
    m_dGpuOnline = machine.value("dgpu_online").toBool();

    m_spl = limits.value("spl").toInt();
    m_sppt = limits.value("sppt").toInt();
    m_fppt = limits.value("fppt").toInt();
    m_tjmax = limits.value("tjmax").toInt();
    m_tjmaxEnabled = limits.value("tjmax_enabled").toBool();
    m_batteryHealth = status.value("battery_health").toString();
    m_usbCharging = status.value("usb_charging").toBool();
    m_autoPowerOn = status.value("auto_power_on").toBool();
    m_gpuMode = status.value("gpu_mode").toString();
    m_fanSensitivity = status.value("fan_sensitivity").toString();
    m_ecSleepEnabled = ecSleep.value("enabled").toBool();
    m_ecSleepDays = ecSleep.value("days").toInt();

    m_lightEnabled = light.value("enabled").toBool();
    m_lightBrightness = light.value("brightness_percent").toInt();
    m_lightRed = light.value("red").toInt();
    m_lightGreen = light.value("green").toInt();
    m_lightBlue = light.value("blue").toInt();
    m_lightEffect = light.value("effect").toString();
    m_lightColorSpecify = light.value("color_specify").toBool(true);
    m_lightSleepSeconds = light.value("sleep_seconds").toInt();
    m_winKeyLocked = light.value("win_key_locked").toBool();
    m_fnKeyLocked = light.value("fn_key_locked").toBool();

    m_fanCurve.clear();
    const QJsonArray steps = fanCurve.value("steps").toArray();
    for (int i = 0; i < steps.size(); ++i) {
        const QJsonObject step = steps.at(i).toObject();
        QVariantMap row;
        row.insert("cpu_speed", step.value("cpu_speed").toInt());
        row.insert("gpu_speed", step.value("gpu_speed").toInt());
        row.insert("cpu_down", step.value("cpu_down").toInt());
        row.insert("cpu_up", step.value("cpu_up").toInt());
        row.insert("gpu_down", step.value("gpu_down").toInt());
        row.insert("gpu_up", step.value("gpu_up").toInt());
        m_fanCurve.append(row);
    }

    updateFanCurveAnomalyState(logAnomaly);
    m_message = "ready";
    m_ready = true;
    emit modeStateChanged();
    emit powerStateChanged();
    emit gpuIdentityChanged();
    emit telemetryChanged();
    emit settingsChanged();
    reconcileModeForPowerState(
        m_acOnline, m_chargeMode, powerTransition, chargeTransition, prevPowerKnown);
}

#include "backendbridge.moc"
