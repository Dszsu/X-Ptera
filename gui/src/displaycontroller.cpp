#include "displaycontroller.h"

#include <QCoreApplication>
#include <QCryptographicHash>
#include <QDateTime>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QNetworkAccessManager>
#include <QNetworkReply>
#include <QNetworkRequest>
#include <QProcess>
#include <QProcessEnvironment>
#include <QRegularExpression>
#include <QSettings>
#include <QStandardPaths>
#include <QTimer>
#include <QUrl>
#include <QUrlQuery>
#include <QtEndian>
#include <algorithm>
#include <cmath>
#include <map>
#include <set>
#include <vector>

#ifdef Q_OS_WINDOWS
#ifndef NOMINMAX
#define NOMINMAX
#endif
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#include <icm.h>
#endif

namespace {

std::array<uint16_t, 768> buildIdentityRamp()
{
    std::array<uint16_t, 768> ramp{};
    for (int ch = 0; ch < 3; ++ch) {
        for (int i = 0; i < 256; ++i) {
            ramp[ch * 256 + i] = static_cast<uint16_t>(i * 257);
        }
    }
    return ramp;
}

// Exact official GammaHelper::GetColorTemperatureGains (Tanner Helland algorithm)
void kelvinToGains(float kelvin, float &rGain, float &gGain, float &bGain)
{
    kelvin = std::clamp(kelvin, 1000.0f, 40000.0f);
    const float t = kelvin / 100.0f;
    float r = (t <= 66.0f) ? 255.0f : (329.69873f * std::pow(t - 60.0f, -0.13320476f));
    float g = (t <= 66.0f) ? (99.4708f * std::log(t) - 161.11957f)
                           : (288.12216f * std::pow(t - 60.0f, -0.075514846f));
    float b = (t >= 66.0f) ? 255.0f
            : (t <= 19.0f) ? 0.0f
                           : (138.51773f * std::log(t - 10.0f) - 305.0448f);
    r = std::clamp(r, 0.0f, 255.0f);
    g = std::clamp(g, 0.0f, 255.0f);
    b = std::clamp(b, 0.0f, 255.0f);
    const float maxv = std::max({r, g, b, 1.0f});
    rGain = r / maxv;
    gGain = g / maxv;
    bGain = b / maxv;
}

// Exact official GammaHelper::CreateGammaRamp formula
std::array<uint16_t, 768> buildGammaRamp(const ColorEnhancePreset &p)
{
    std::array<uint16_t, 768> ramp{};
    const float brightScale = static_cast<float>(p.brightness) / 50.0f;
    const float contrast = static_cast<float>(p.contrast);
    const float saturation = static_cast<float>(p.saturation);
    const float gamma = std::max(0.1f, static_cast<float>(p.gamma));
    const float invGamma = 1.0f / gamma;
    float rGain = 1.0f, gGain = 1.0f, bGain = 1.0f;
    kelvinToGains(static_cast<float>(p.temperature), rGain, gGain, bGain);

    for (int i = 0; i < 256; ++i) {
        float r = static_cast<float>(i);
        float g = static_cast<float>(i);
        float b = static_cast<float>(i);

        r = std::clamp(((r - 128.0f) * contrast + 128.0f) * brightScale, 0.0f, 255.0f);
        g = std::clamp(((g - 128.0f) * contrast + 128.0f) * brightScale, 0.0f, 255.0f);
        b = std::clamp(((b - 128.0f) * contrast + 128.0f) * brightScale, 0.0f, 255.0f);

        if (std::abs(gamma - 1.0f) > 0.001f) {
            r = std::pow(r / 255.0f, invGamma) * 255.0f;
            g = std::pow(g / 255.0f, invGamma) * 255.0f;
            b = std::pow(b / 255.0f, invGamma) * 255.0f;
        }

        r *= rGain;
        g *= gGain;
        b *= bGain;

        const float avg = (r + g + b) / 3.0f;
        r = avg + (r - avg) * saturation;
        g = avg + (g - avg) * saturation;
        b = avg + (b - avg) * saturation;

        r = std::clamp(r * (static_cast<float>(p.red) / 128.0f), 0.0f, 255.0f);
        g = std::clamp(g * (static_cast<float>(p.green) / 128.0f), 0.0f, 255.0f);
        b = std::clamp(b * (static_cast<float>(p.blue) / 128.0f), 0.0f, 255.0f);

        ramp[0 * 256 + i] = static_cast<uint16_t>(r * 257.0f);
        ramp[1 * 256 + i] = static_cast<uint16_t>(g * 257.0f);
        ramp[2 * 256 + i] = static_cast<uint16_t>(b * 257.0f);
    }
    return ramp;
}

#ifdef Q_OS_WINDOWS
QString primaryDisplayDeviceName()
{
    DISPLAY_DEVICEW dd{};
    dd.cb = sizeof(dd);
    for (DWORD i = 0; EnumDisplayDevicesW(nullptr, i, &dd, 0); ++i) {
        if (dd.StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE) {
            return QString::fromWCharArray(dd.DeviceName);
        }
    }
    return QStringLiteral("\\\\.\\DISPLAY1");
}

QString primaryMonitorDeviceKey(const QString &displayName)
{
    DISPLAY_DEVICEW mon{};
    mon.cb = sizeof(mon);
    const std::wstring devW = displayName.toStdWString();
    if (EnumDisplayDevicesW(devW.c_str(), 0, &mon, EDD_GET_DEVICE_INTERFACE_NAME)) {
        return QString::fromWCharArray(mon.DeviceKey);
    }
    if (EnumDisplayDevicesW(devW.c_str(), 0, &mon, 0)) {
        return QString::fromWCharArray(mon.DeviceKey);
    }
    return {};
}

bool win32ReadGammaRamp(std::array<uint16_t, 768> &out)
{
    const std::wstring dev = primaryDisplayDeviceName().toStdWString();
    HDC hdc = CreateDCW(L"DISPLAY", dev.c_str(), nullptr, nullptr);
    if (!hdc) {
        hdc = CreateDCW(L"DISPLAY", nullptr, nullptr, nullptr);
    }
    if (!hdc) {
        return false;
    }
    const BOOL ok = GetDeviceGammaRamp(hdc, out.data());
    DeleteDC(hdc);
    return ok != FALSE;
}

bool win32WriteGammaRamp(const std::array<uint16_t, 768> &ramp)
{
    const std::wstring dev = primaryDisplayDeviceName().toStdWString();
    HDC hdc = CreateDCW(L"DISPLAY", dev.c_str(), nullptr, nullptr);
    if (!hdc) {
        hdc = CreateDCW(L"DISPLAY", nullptr, nullptr, nullptr);
    }
    if (!hdc) {
        return false;
    }
    const BOOL ok = SetDeviceGammaRamp(hdc, const_cast<uint16_t *>(ramp.data()));
    DeleteDC(hdc);
    return ok != FALSE;
}

int CALLBACK enumIcmCallback(LPWSTR fileName, LPARAM lParam)
{
    if (fileName && lParam) {
        auto *list = reinterpret_cast<QStringList *>(lParam);
        const QString path = QString::fromWCharArray(fileName);
        if (!path.isEmpty() && !list->contains(path, Qt::CaseInsensitive)) {
            list->append(path);
        }
    }
    return 1;
}

constexpr DWORD kClassMonitor = 0x6D6E7472; // 'mntr'

struct ActiveDisplayIds {
    bool valid = false;
    LUID adapterId{};
    UINT32 sourceId = 0;
};

ActiveDisplayIds primaryDisplayIds(const QString &primaryGdiName)
{
    UINT32 nPaths = 0, nModes = 0;
    if (GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &nPaths, &nModes) != ERROR_SUCCESS || nPaths == 0) {
        return {};
    }
    std::vector<DISPLAYCONFIG_PATH_INFO> paths(nPaths);
    std::vector<DISPLAYCONFIG_MODE_INFO> modes(nModes);
    if (QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &nPaths, paths.data(), &nModes, modes.data(), nullptr) != ERROR_SUCCESS) {
        return {};
    }
    ActiveDisplayIds fallback;
    for (UINT32 i = 0; i < nPaths; ++i) {
        const auto &p = paths[i];
        if (!fallback.valid) {
            fallback = {true, p.targetInfo.adapterId, p.sourceInfo.id};
        }
        DISPLAYCONFIG_SOURCE_DEVICE_NAME srcName{};
        srcName.header.type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
        srcName.header.size = sizeof(srcName);
        srcName.header.adapterId = p.sourceInfo.adapterId;
        srcName.header.id = p.sourceInfo.id;
        if (DisplayConfigGetDeviceInfo(&srcName.header) == ERROR_SUCCESS) {
            if (primaryGdiName.compare(QString::fromWCharArray(srcName.viewGdiDeviceName), Qt::CaseInsensitive) == 0) {
                return {true, p.targetInfo.adapterId, p.sourceInfo.id};
            }
        }
    }
    return fallback;
}

QString windowsColorDirectory()
{
    wchar_t buf[MAX_PATH * 2]{};
    DWORD bytes = sizeof(buf);
    if (GetColorDirectoryW(nullptr, buf, &bytes)) {
        const QString dir = QDir::fromNativeSeparators(QString::fromWCharArray(buf));
        if (!dir.isEmpty()) {
            return dir;
        }
    }
    return QStringLiteral("C:/Windows/System32/spool/drivers/color");
}

QString win32DetectBiosSerial()
{
    const DWORD sig = 0x52534D42; // 'RSMB'
    const UINT sz = GetSystemFirmwareTable(sig, 0, nullptr, 0);
    if (sz < 16 || sz > 1024 * 1024) {
        return {};
    }
    std::vector<uint8_t> buf(sz);
    if (GetSystemFirmwareTable(sig, 0, buf.data(), sz) != sz) {
        return {};
    }
    const uint32_t tableLen = *reinterpret_cast<const uint32_t *>(buf.data() + 4);
    const size_t tableEnd = std::min<size_t>(buf.size(), 8 + static_cast<size_t>(tableLen));
    auto isInvalidSerial = [](const QString &s) {
        const QString low = s.toLower();
        return low.isEmpty() || low == QLatin1String("default string")
            || low == QLatin1String("to be filled by o.e.m.")
            || low == QLatin1String("system serial number")
            || low == QLatin1String("none") || low == QLatin1String("0");
    };

    QString type2Serial;
    size_t pos = 8;
    while (pos + 4 <= tableEnd) {
        const uint8_t type = buf[pos];
        const uint8_t len = buf[pos + 1];
        if (len < 4 || pos + len > tableEnd) {
            break;
        }
        size_t p = pos + len;
        QStringList strings;
        if (p + 1 < tableEnd && buf[p] == 0 && buf[p + 1] == 0) {
            p += 2;
        } else {
            while (p < tableEnd) {
                const size_t start = p;
                while (p < tableEnd && buf[p] != 0) {
                    ++p;
                }
                strings.append(QString::fromLatin1(reinterpret_cast<const char *>(buf.data() + start),
                                                   static_cast<int>(p - start)).trimmed());
                if (p < tableEnd) {
                    ++p; // consume string NUL
                }
                if (p < tableEnd && buf[p] == 0) {
                    ++p; // consume string-set terminator NUL
                    break;
                }
            }
        }
        auto stringAt = [&](int idx1Based) -> QString {
            if (idx1Based >= 1 && idx1Based <= strings.size()) {
                return strings.at(idx1Based - 1);
            }
            return {};
        };
        if (type == 1 && len >= 8) {
            const QString s = stringAt(buf[pos + 7]);
            if (!isInvalidSerial(s)) {
                return s;
            }
        } else if (type == 2 && len >= 8 && type2Serial.isEmpty()) {
            const QString s = stringAt(buf[pos + 7]);
            if (!isInvalidSerial(s)) {
                type2Serial = s;
            }
        }
        if (type == 127) {
            break;
        }
        pos = p;
    }
    return type2Serial;
}
#endif

bool isStandardSrgbName(const QString &fileName)
{
    if (fileName.compare(QLatin1String("sRGB Color Space Profile.icm"), Qt::CaseInsensitive) == 0
        || fileName.compare(QLatin1String("sRGB.icc"), Qt::CaseInsensitive) == 0) {
        return true;
    }
#ifdef Q_OS_LINUX
    if (fileName.startsWith(QLatin1String("edid-"), Qt::CaseInsensitive)
        && fileName.endsWith(QLatin1String(".icc"), Qt::CaseInsensitive)) {
        return true;
    }
#endif
    return false;
}

bool isMonitorRgbIccBytes(const QByteArray &data)
{
    // ICC v2/v4 128-byte header + 4-byte tag count:
    // bytes 12..16 = Device Class ("mntr" for display monitors; excludes "prtr" like RSWOP.icm)
    // bytes 16..20 = Data Color Space ("RGB "; excludes CMYK/GRAY)
    // bytes 36..40 = Magic signature ("acsp")
    if (data.size() < 132) {
        return false;
    }
    return data.mid(36, 4) == QByteArrayLiteral("acsp")
        && data.mid(12, 4) == QByteArrayLiteral("mntr")
        && data.mid(16, 4) == QByteArrayLiteral("RGB ");
}

bool isMonitorRgbIccFile(const QString &filePath)
{
    QFile f(filePath);
    if (!f.exists() || f.size() <= 1024 || !f.open(QIODevice::ReadOnly)) {
        return false;
    }
    const QByteArray hdr = f.read(132);
    return isMonitorRgbIccBytes(hdr);
}

bool parseIccVcgtRamp(const QString &filePath, std::array<uint16_t, 768> &outRamp)
{
    QFile f(filePath);
    if (!f.exists() || f.size() < 132 || f.size() > 8 * 1024 * 1024 || !f.open(QIODevice::ReadOnly)) {
        return false;
    }
    const QByteArray data = f.readAll();
    if (!isMonitorRgbIccBytes(data)) {
        return false;
    }
    const auto *raw = reinterpret_cast<const uchar *>(data.constData());
    const quint32 tagCount = qFromBigEndian<quint32>(raw + 128);
    if (tagCount > 512 || static_cast<qint64>(132 + tagCount * 12) > data.size()) {
        return false;
    }

    constexpr quint32 kVcgtSig = 0x76636774; // 'vcgt'
    for (quint32 i = 0; i < tagCount; ++i) {
        const uchar *entry = raw + 132 + i * 12;
        const quint32 sig = qFromBigEndian<quint32>(entry);
        const quint32 off = qFromBigEndian<quint32>(entry + 4);
        const quint32 sz = qFromBigEndian<quint32>(entry + 8);
        if (sig != kVcgtSig) {
            continue;
        }
        if (sz < 18 || static_cast<quint64>(off) + sz > static_cast<quint64>(data.size())) {
            return false;
        }
        const uchar *tag = raw + off;
        const quint32 gammaType = qFromBigEndian<quint32>(tag + 8);
        if (gammaType == 0) {
            // Table VCGT
            const quint16 channels = qFromBigEndian<quint16>(tag + 12);
            const quint16 entries = qFromBigEndian<quint16>(tag + 14);
            const quint16 entrySize = qFromBigEndian<quint16>(tag + 16);
            if (channels != 3 || entries < 2 || entries > 4096 || (entrySize != 1 && entrySize != 2)) {
                return false;
            }
            const quint64 needed = 18ULL + static_cast<quint64>(channels) * entries * entrySize;
            if (needed > sz) {
                return false;
            }
            const uchar *tbl = tag + 18;
            auto readSample = [&](int ch, int idx) -> double {
                const size_t byteOff = (static_cast<size_t>(ch) * entries + idx) * entrySize;
                if (entrySize == 1) {
                    return static_cast<double>(tbl[byteOff]) / 255.0;
                }
                return static_cast<double>(qFromBigEndian<quint16>(tbl + byteOff)) / 65535.0;
            };
            for (int ch = 0; ch < 3; ++ch) {
                for (int i256 = 0; i256 < 256; ++i256) {
                    const double pos = static_cast<double>(i256) * (entries - 1) / 255.0;
                    const int idx0 = static_cast<int>(std::floor(pos));
                    const int idx1 = std::min(idx0 + 1, static_cast<int>(entries) - 1);
                    const double frac = pos - idx0;
                    const double v = std::clamp(readSample(ch, idx0) * (1.0 - frac) + readSample(ch, idx1) * frac, 0.0, 1.0);
                    outRamp[ch * 256 + i256] = static_cast<uint16_t>(std::lround(v * 65535.0));
                }
            }
            return true;
        }
        if (gammaType == 1 && sz >= 48) {
            // Formula VCGT: 3 x {gamma, min, max} as s15Fixed16Number
            auto readFixed16 = [](const uchar *p) -> double {
                return static_cast<double>(qFromBigEndian<qint32>(p)) / 65536.0;
            };
            for (int ch = 0; ch < 3; ++ch) {
                const double g = std::max(0.05, readFixed16(tag + 12 + ch * 12));
                const double vmin = readFixed16(tag + 12 + ch * 12 + 4);
                const double vmax = readFixed16(tag + 12 + ch * 12 + 8);
                for (int i256 = 0; i256 < 256; ++i256) {
                    const double x = static_cast<double>(i256) / 255.0;
                    const double v = std::clamp(vmin + (vmax - vmin) * std::pow(x, g), 0.0, 1.0);
                    outRamp[ch * 256 + i256] = static_cast<uint16_t>(std::lround(v * 65535.0));
                }
            }
            return true;
        }
        return false;
    }
    return false;
}

QString detectBiosSerial()
{
#ifdef Q_OS_WINDOWS
    return win32DetectBiosSerial();
#elif defined(Q_OS_LINUX)
    auto readSerialFile = [](const QString &path) -> QString {
        QFile f(path);
        if (f.open(QIODevice::ReadOnly)) {
            const QString s = QString::fromLatin1(f.readAll()).trimmed();
            if (!s.isEmpty() && s.compare(QLatin1String("None"), Qt::CaseInsensitive) != 0) {
                return s;
            }
        }
        return {};
    };
    for (const char *p : {"/sys/class/dmi/id/product_serial", "/sys/class/dmi/id/board_serial"}) {
        const QString s = readSerialFile(QString::fromLatin1(p));
        if (!s.isEmpty()) {
            return s;
        }
    }
    const QString envDir = QString::fromUtf8(qgetenv("XPTERA_SYSFS"));
    if (!envDir.isEmpty()) {
        const QString s = readSerialFile(envDir + QStringLiteral("/bios_serial"));
        if (!s.isEmpty()) {
            return s;
        }
    }
    for (const char *base : {"/sys/bus/wmi/drivers/xptera-wmi", "/sys/bus/wmi/devices"}) {
        const QDir d(QString::fromLatin1(base));
        if (!d.exists()) {
            continue;
        }
        for (const QString &entry : d.entryList(QDir::Dirs | QDir::NoDotAndDotDot)) {
            if (entry.toLower().startsWith(QLatin1String("3161c7c3-489f-4074-82ae-538101cce1c2"))) {
                const QString s = readSerialFile(d.filePath(entry + QStringLiteral("/bios_serial")));
                if (!s.isEmpty()) {
                    return s;
                }
            }
        }
    }
#endif
    return {};
}

QString localCalibrationDir()
{
    const QString base = QStandardPaths::writableLocation(QStandardPaths::AppLocalDataLocation);
    return QDir::cleanPath(base + QStringLiteral("/ColorProfile"));
}

QStringList calibrationSearchDirs()
{
    QStringList dirs;
    dirs << localCalibrationDir();
    dirs << QDir::cleanPath(QCoreApplication::applicationDirPath() + QStringLiteral("/ColorProfile"));
#ifdef Q_OS_WINDOWS
    dirs << QStringLiteral("C:/Program Files/ControlCenter/ColorProfile");
    dirs << QStringLiteral("C:/Program Files (x86)/ControlCenter/ColorProfile");
    dirs << windowsColorDirectory();
#elif defined(Q_OS_LINUX)
    dirs << QDir::homePath() + QStringLiteral("/.local/share/icc");
    dirs << QStringLiteral("/usr/share/color/icc");
#endif
    dirs.removeDuplicates();
    return dirs;
}

int factoryMatchRank(const QString &fileName, const QString &biosSerial)
{
    if (!biosSerial.isEmpty()) {
        if (fileName.endsWith(biosSerial + QStringLiteral(".icm"), Qt::CaseInsensitive)) {
            return 0;
        }
        if (fileName.endsWith(biosSerial + QStringLiteral(".icc"), Qt::CaseInsensitive)) {
            return 1;
        }
    }
    if (fileName.compare(QLatin1String("ColorProfile.icm"), Qt::CaseInsensitive) == 0) {
        return 2;
    }
    if (fileName.compare(QLatin1String("ColorProfile.icc"), Qt::CaseInsensitive) == 0) {
        return 3;
    }
    return 99;
}

#ifdef Q_OS_LINUX
struct LinuxLogicalMonitor {
    int x = 0;
    int y = 0;
    QString scale = QStringLiteral("1");
    QString transform = QStringLiteral("normal");
    bool primary = false;
    QStringList connectors;
};

struct LinuxGdctlState {
    bool valid = false;
    QString primaryConnector;
    QString currentResolution;
    bool currentHasVrr = false;
    int currentHz = 0;
    std::map<QString, QString> currentModeByConnector;
    std::map<int, QString> modeIdByHz;
    std::vector<LinuxLogicalMonitor> logicalMonitors;
};

bool runCommandWithCLocale(const QString &program, const QStringList &args, QString &stdoutOut, int timeoutMs = 1500)
{
    QProcess proc;
    QProcessEnvironment env = QProcessEnvironment::systemEnvironment();
    env.insert(QStringLiteral("LC_ALL"), QStringLiteral("C"));
    proc.setProcessEnvironment(env);
    proc.start(program, args);
    if (!proc.waitForFinished(timeoutMs) || proc.exitStatus() != QProcess::NormalExit || proc.exitCode() != 0) {
        return false;
    }
    stdoutOut = QString::fromUtf8(proc.readAllStandardOutput());
    return true;
}

LinuxGdctlState queryGdctlState()
{
    LinuxGdctlState st;
    QString showOut;
    if (!runCommandWithCLocale(QStringLiteral("gdctl"), {QStringLiteral("show")}, showOut)) {
        return st;
    }

    const QRegularExpression reMonHeader(QStringLiteral("Monitor\\s+([^\\s(]+)"));
    const QRegularExpression reModeId(QStringLiteral("(\\d+x\\d+)@(\\d+(?:\\.\\d+)?)(\\+vrr)?"));
    const QRegularExpression rePos(QStringLiteral("Position:\\s*\\((-?\\d+),\\s*(-?\\d+)\\)"));
    const QRegularExpression reScale(QStringLiteral("Scale:\\s*([0-9.]+)"));
    const QRegularExpression reTransform(QStringLiteral("Transform:\\s*([a-z0-9-]+)"));
    const QRegularExpression reLogicalMonItem(QStringLiteral("(?:├|└)──([^\\s(]+)"));

    enum Section { None, Monitors, Logical };
    Section sec = None;
    QString curConn;
    bool expectingCurrentMode = false;
    bool inLogicalMonitorsList = false;

    for (const QString &rawLine : showOut.split('\n')) {
        const QString line = rawLine.trimmed();
        if (line == QLatin1String("Monitors:")) {
            sec = Monitors;
            continue;
        }
        if (line == QLatin1String("Logical monitors:")) {
            sec = Logical;
            inLogicalMonitorsList = false;
            continue;
        }

        if (sec == Monitors) {
            const auto mh = reMonHeader.match(line);
            if (mh.hasMatch()) {
                curConn = mh.captured(1);
                expectingCurrentMode = false;
                continue;
            }
            if (line.contains(QLatin1String("Current mode"))) {
                expectingCurrentMode = true;
                continue;
            }
            if (expectingCurrentMode && !curConn.isEmpty()) {
                const auto mm = reModeId.match(line);
                if (mm.hasMatch()) {
                    st.currentModeByConnector[curConn] = mm.captured(0);
                    expectingCurrentMode = false;
                }
            }
        } else if (sec == Logical) {
            if (line.contains(QLatin1String("Logical monitor #"))) {
                st.logicalMonitors.push_back(LinuxLogicalMonitor{});
                inLogicalMonitorsList = false;
                continue;
            }
            if (st.logicalMonitors.empty()) {
                continue;
            }
            auto &lm = st.logicalMonitors.back();
            if (line.contains(QLatin1String("Monitors:"))) {
                inLogicalMonitorsList = true;
                continue;
            }
            if (inLogicalMonitorsList) {
                const auto im = reLogicalMonItem.match(line);
                if (im.hasMatch()) {
                    lm.connectors.append(im.captured(1));
                }
                continue;
            }
            const auto pm = rePos.match(line);
            if (pm.hasMatch()) {
                lm.x = pm.captured(1).toInt();
                lm.y = pm.captured(2).toInt();
                continue;
            }
            const auto sm = reScale.match(line);
            if (sm.hasMatch()) {
                lm.scale = sm.captured(1);
                continue;
            }
            const auto tm = reTransform.match(line);
            if (tm.hasMatch()) {
                lm.transform = tm.captured(1);
                continue;
            }
            if (line.contains(QLatin1String("Primary: yes"))) {
                lm.primary = true;
            }
        }
    }

    for (const auto &lm : st.logicalMonitors) {
        if (lm.primary && !lm.connectors.isEmpty()) {
            st.primaryConnector = lm.connectors.first();
            break;
        }
    }
    if (st.primaryConnector.isEmpty() && !st.currentModeByConnector.empty()) {
        st.primaryConnector = st.currentModeByConnector.begin()->first;
    }
    if (st.primaryConnector.isEmpty()) {
        return st;
    }

    const auto itCur = st.currentModeByConnector.find(st.primaryConnector);
    if (itCur != st.currentModeByConnector.end()) {
        const auto mm = reModeId.match(itCur->second);
        if (mm.hasMatch()) {
            st.currentResolution = mm.captured(1);
            st.currentHz = static_cast<int>(std::lround(mm.captured(2).toDouble()));
            st.currentHasVrr = !mm.captured(3).isEmpty();
        }
    }

    QString modesOut;
    if (!runCommandWithCLocale(QStringLiteral("gdctl"), {QStringLiteral("show"), QStringLiteral("-m")}, modesOut)) {
        return st;
    }

    bool inPrimaryMon = false;
    bool inModesList = false;
    for (const QString &rawLine : modesOut.split('\n')) {
        const QString line = rawLine.trimmed();
        if (line == QLatin1String("Logical monitors:")) {
            break;
        }
        const auto mh = reMonHeader.match(line);
        if (mh.hasMatch()) {
            inPrimaryMon = (mh.captured(1) == st.primaryConnector);
            inModesList = false;
            continue;
        }
        if (!inPrimaryMon) {
            continue;
        }
        if (line.contains(QLatin1String("Modes ("))) {
            inModesList = true;
            continue;
        }
        if (line.contains(QLatin1String("Preferences"))) {
            inModesList = false;
            continue;
        }
        if (inModesList) {
            const auto mm = reModeId.match(line);
            if (mm.hasMatch()) {
                const QString res = mm.captured(1);
                const int hz = static_cast<int>(std::lround(mm.captured(2).toDouble()));
                const bool hasVrr = !mm.captured(3).isEmpty();
                if (!st.currentResolution.isEmpty() && res != st.currentResolution) {
                    continue;
                }
                if (hz >= 30) {
                    const auto existing = st.modeIdByHz.find(hz);
                    if (existing == st.modeIdByHz.end() || hasVrr == st.currentHasVrr) {
                        st.modeIdByHz[hz] = mm.captured(0);
                    }
                }
            }
        }
    }

    st.valid = !st.modeIdByHz.empty() && st.currentHz > 0;
    return st;
}

bool applyGdctlRefreshRate(int targetHz)
{
    const LinuxGdctlState st = queryGdctlState();
    if (!st.valid) {
        return false;
    }
    const auto itMode = st.modeIdByHz.find(targetHz);
    if (itMode == st.modeIdByHz.end()) {
        return false;
    }

    QStringList args{QStringLiteral("set")};
    for (const auto &lm : st.logicalMonitors) {
        if (lm.connectors.isEmpty()) {
            continue;
        }
        args << QStringLiteral("-L")
             << QStringLiteral("-x") << QString::number(lm.x)
             << QStringLiteral("-y") << QString::number(lm.y)
             << QStringLiteral("-s") << lm.scale
             << QStringLiteral("-t") << lm.transform;
        if (lm.primary) {
            args << QStringLiteral("-p");
        }
        for (const QString &conn : lm.connectors) {
            args << QStringLiteral("-M") << conn;
            if (conn == st.primaryConnector) {
                args << QStringLiteral("-m") << itMode->second;
            } else {
                const auto curIt = st.currentModeByConnector.find(conn);
                if (curIt != st.currentModeByConnector.end() && !curIt->second.isEmpty()) {
                    args << QStringLiteral("-m") << curIt->second;
                }
            }
        }
    }
    if (args.size() <= 1) {
        return false;
    }

    QString ignored;
    return runCommandWithCLocale(QStringLiteral("gdctl"), args, ignored, 2000);
}

int queryLinuxCurrentHz()
{
    const LinuxGdctlState gd = queryGdctlState();
    if (gd.valid && gd.currentHz > 0) {
        return gd.currentHz;
    }
    QProcess proc;
    proc.start(QStringLiteral("xrandr"), {QStringLiteral("--query")});
    if (proc.waitForFinished(1200) && proc.exitCode() == 0) {
        const QString out = QString::fromUtf8(proc.readAllStandardOutput());
        const QRegularExpression re(QStringLiteral("(\\d+\\.\\d+)(\\*?)"));
        bool inPrimary = false;
        for (const QString &line : out.split('\n')) {
            if (line.contains(QLatin1String(" connected primary"))
                || (!inPrimary && line.contains(QLatin1String(" connected ")))) {
                inPrimary = true;
                continue;
            }
            if (inPrimary && !line.startsWith(' ')) {
                break;
            }
            if (inPrimary && line.contains('*')) {
                auto it = re.globalMatch(line);
                while (it.hasNext()) {
                    const auto m = it.next();
                    if (m.captured(2) == QLatin1String("*")) {
                        const int hz = static_cast<int>(std::lround(m.captured(1).toDouble()));
                        if (hz >= 30) {
                            return hz;
                        }
                    }
                }
                break;
            }
        }
    }
    return 0;
}

QString findPrimaryColordDevicePath()
{
    QString out;
    if (!runCommandWithCLocale(QStringLiteral("colormgr"), {QStringLiteral("get-devices-by-kind"), QStringLiteral("display")}, out)) {
        return {};
    }
    QString firstDev;
    QString curDev;
    for (const QString &rawLine : out.split('\n')) {
        const QString line = rawLine.trimmed();
        if (line.startsWith(QLatin1String("Object Path:"))) {
            curDev = line.mid(12).trimmed();
            if (firstDev.isEmpty() && !curDev.isEmpty()) {
                firstDev = curDev;
            }
        } else if (line.contains(QLatin1String("OutputPriority=primary")) && !curDev.isEmpty()) {
            return curDev;
        }
    }
    return firstDev;
}

QString parseColordField(const QString &text, const QLatin1String &prefix)
{
    for (const QString &rawLine : text.split('\n')) {
        const QString line = rawLine.trimmed();
        if (line.startsWith(prefix)) {
            return line.mid(prefix.size()).trimmed();
        }
    }
    return {};
}

QString findColordProfileObjectPath(const QString &filePath)
{
    QString out;
    if (runCommandWithCLocale(QStringLiteral("colormgr"), {QStringLiteral("find-profile-by-filename"), filePath}, out)) {
        const QString p = parseColordField(out, QLatin1String("Object Path:"));
        if (!p.isEmpty()) {
            return p;
        }
    }

    const QString fileName = QFileInfo(filePath).fileName();
    const QString localCopy = QDir::homePath() + QStringLiteral("/.local/share/icc/") + fileName;
    if (localCopy != filePath
        && runCommandWithCLocale(QStringLiteral("colormgr"), {QStringLiteral("find-profile-by-filename"), localCopy}, out)) {
        const QString p = parseColordField(out, QLatin1String("Object Path:"));
        if (!p.isEmpty()) {
            return p;
        }
    }

    // Fallback: scan all registered colord profiles by filename match (covers renamed/copied imports).
    if (runCommandWithCLocale(QStringLiteral("colormgr"), {QStringLiteral("get-profiles")}, out, 2500)) {
        QString curObj;
        for (const QString &rawLine : out.split('\n')) {
            const QString line = rawLine.trimmed();
            if (line.startsWith(QLatin1String("Object Path:"))) {
                curObj = line.mid(12).trimmed();
            } else if (line.startsWith(QLatin1String("Filename:")) && !curObj.isEmpty()) {
                const QString fn = line.mid(9).trimmed();
                if (fn == filePath || QFileInfo(fn).fileName().compare(fileName, Qt::CaseInsensitive) == 0) {
                    return curObj;
                }
            }
        }
    }
    return {};
}

QString queryLinuxColordActiveIccPath()
{
    const QString devPath = findPrimaryColordDevicePath();
    if (devPath.isEmpty()) {
        return {};
    }
    QString out;
    if (!runCommandWithCLocale(QStringLiteral("colormgr"), {QStringLiteral("device-get-default-profile"), devPath}, out)) {
        return {};
    }
    return parseColordField(out, QLatin1String("Filename:"));
}

bool applyLinuxColordIcc(const QString &filePath)
{
    const QString devPath = findPrimaryColordDevicePath();
    if (devPath.isEmpty()) {
        return false;
    }

    QString profPath = findColordProfileObjectPath(filePath);
    if (profPath.isEmpty()) {
        QString importOut;
        if (runCommandWithCLocale(QStringLiteral("colormgr"), {QStringLiteral("import-profile"), filePath}, importOut, 2500)) {
            profPath = parseColordField(importOut, QLatin1String("Object Path:"));
        }
        if (profPath.isEmpty()) {
            profPath = findColordProfileObjectPath(filePath);
        }
    }
    if (profPath.isEmpty()) {
        return false;
    }

    QString ignored;
    runCommandWithCLocale(QStringLiteral("colormgr"), {QStringLiteral("device-add-profile"), devPath, profPath}, ignored);
    return runCommandWithCLocale(QStringLiteral("colormgr"), {QStringLiteral("device-make-profile-default"), devPath, profPath}, ignored);
}

bool applyLinuxColordStandard()
{
    const QString devPath = findPrimaryColordDevicePath();
    if (devPath.isEmpty()) {
        return false;
    }

    // Prefer restoring the compositor's native EDID profile for this display, falling back to standard sRGB.
    QString targetProf;
    QString devOut;
    if (runCommandWithCLocale(QStringLiteral("colormgr"), {QStringLiteral("get-devices-by-kind"), QStringLiteral("display")}, devOut)) {
        bool inDev = false;
        QString lastProfId;
        for (const QString &rawLine : devOut.split('\n')) {
            const QString line = rawLine.trimmed();
            if (line.startsWith(QLatin1String("Object Path:"))) {
                inDev = (line.mid(12).trimmed() == devPath);
                lastProfId.clear();
                continue;
            }
            if (!inDev) {
                continue;
            }
            if (line.startsWith(QLatin1String("Profile "))) {
                const int colon = line.indexOf(':');
                if (colon > 0) {
                    lastProfId = line.mid(colon + 1).trimmed();
                }
            } else if (!lastProfId.isEmpty() && line.startsWith('/')) {
                const QString fname = QFileInfo(line).fileName();
                if (fname.startsWith(QLatin1String("edid-"), Qt::CaseInsensitive)
                    && fname.endsWith(QLatin1String(".icc"), Qt::CaseInsensitive)) {
                    targetProf = findColordProfileObjectPath(line);
                    if (!targetProf.isEmpty()) {
                        break;
                    }
                }
                lastProfId.clear();
            }
        }
    }

    if (targetProf.isEmpty()) {
        QString srgbOut;
        if (runCommandWithCLocale(QStringLiteral("colormgr"), {QStringLiteral("get-standard-space"), QStringLiteral("srgb")}, srgbOut)) {
            targetProf = parseColordField(srgbOut, QLatin1String("Object Path:"));
        }
    }
    if (targetProf.isEmpty()) {
        return false;
    }

    QString ignored;
    runCommandWithCLocale(QStringLiteral("colormgr"), {QStringLiteral("device-add-profile"), devPath, targetProf}, ignored);
    return runCommandWithCLocale(QStringLiteral("colormgr"), {QStringLiteral("device-make-profile-default"), devPath, targetProf}, ignored);
}
#endif

} // namespace

DisplayController::DisplayController(bool allowApplyOnStartup, QObject *parent)
    : QObject(parent)
    , m_allowAutoApply(allowApplyOnStartup)
{
    m_autoRefreshRetryTimer = new QTimer(this);
    m_autoRefreshRetryTimer->setSingleShot(true);
    connect(m_autoRefreshRetryTimer, &QTimer::timeout, this, [this]() {
        if (!m_allowAutoApply || !m_autoRefreshSwitch || !m_hasPowerState) {
            return;
        }
        applyAutoRefreshForPower(m_lastKnownAcOnline);
    });

    m_biosSerial = detectBiosSerial();
    loadDefaultPresets();
    loadPersistedSettings();

#ifdef Q_OS_WINDOWS
    m_colorEnhanceSupported = true;
    m_hasOriginalRamp = win32ReadGammaRamp(m_originalRamp);
    if (!m_hasOriginalRamp) {
        m_originalRamp = buildIdentityRamp();
        m_hasOriginalRamp = true;
    }
#elif defined(Q_OS_LINUX)
    // X11 xrandr supports gamma & refresh rate; Wayland compositors manage gamma internally.
    const bool isWayland = !qEnvironmentVariableIsEmpty("WAYLAND_DISPLAY")
                        && qEnvironmentVariable("XDG_SESSION_TYPE") == QLatin1String("wayland");
    m_colorEnhanceSupported = !isWayland;
    m_originalRamp = buildIdentityRamp();
    m_hasOriginalRamp = true;
#else
    m_colorEnhanceSupported = false;
#endif

    refreshDisplayInfo();

    // If Color Enhance is active on top of a calibrated profile, ensure turning Enhance off
    // restores the calibrated VCGT curve rather than a stale pre-Enhance LUT.
    if (m_colorEnhanceEnabled && m_calibrationActive && !m_activeIccPath.isEmpty()) {
        std::array<uint16_t, 768> vcgt{};
        if (parseIccVcgtRamp(m_activeIccPath, vcgt)) {
            m_originalRamp = vcgt;
            m_hasOriginalRamp = true;
        }
    }

    if (allowApplyOnStartup && m_colorEnhanceEnabled && m_colorEnhanceSupported) {
        applyCurrentGamma();
    }
}

QStringList DisplayController::colorPresetNames() const
{
    return {
        QStringLiteral("多彩模式"),
        QStringLiteral("视频模式"),
        QStringLiteral("上网模式"),
        QStringLiteral("低蓝光模式"),
        QStringLiteral("电影模式"),
        QStringLiteral("照片模式"),
    };
}

const ColorEnhancePreset &DisplayController::currentPreset() const
{
    const int idx = std::clamp(m_colorPresetIndex, 0, static_cast<int>(m_presets.size()) - 1);
    return m_presets[static_cast<size_t>(idx)];
}

ColorEnhancePreset &DisplayController::currentPresetMut()
{
    const int idx = std::clamp(m_colorPresetIndex, 0, static_cast<int>(m_presets.size()) - 1);
    return m_presets[static_cast<size_t>(idx)];
}

void DisplayController::loadDefaultPresets()
{
    // Exact official Page5ViewModel.SetInitDataToProps() values
    m_presets[0] = {50, 6500, 1.5, 1.0, 1.0, 128, 128, 128}; // 多彩模式
    m_presets[1] = {55, 6500, 1.0, 1.0, 1.0, 110, 119, 114}; // 视频模式
    m_presets[2] = {55, 6500, 1.0, 1.0, 1.0, 98,  88,  114}; // 上网模式
    m_presets[3] = {50, 5000, 1.0, 1.0, 1.0, 128, 128, 128}; // 低蓝光模式
    m_presets[4] = {55, 6000, 1.0, 1.0, 1.0, 107, 119, 116}; // 电影模式
    m_presets[5] = {55, 6500, 1.0, 1.0, 1.0, 98,  129, 114}; // 照片模式
}

void DisplayController::loadPersistedSettings()
{
    QSettings s;
    m_autoRefreshSwitch = s.value(QStringLiteral("display/autoRefreshSwitch"), true).toBool();
    m_colorEnhanceEnabled = s.value(QStringLiteral("display/colorEnhanceEnabled"), false).toBool();
    m_colorPresetIndex = std::clamp(s.value(QStringLiteral("display/colorPresetIndex"), 0).toInt(), 0, 5);

    for (int i = 0; i < 6; ++i) {
        const QString prefix = QStringLiteral("display/preset_%1/").arg(i);
        if (s.contains(prefix + QStringLiteral("brightness"))) {
            auto &p = m_presets[static_cast<size_t>(i)];
            p.brightness = std::clamp(s.value(prefix + "brightness", p.brightness).toInt(), 30, 100);
            p.temperature = std::clamp(s.value(prefix + "temperature", p.temperature).toInt(), 4000, 20000);
            p.saturation = std::clamp(s.value(prefix + "saturation", p.saturation).toDouble(), 0.0, 5.0);
            p.contrast = std::clamp(s.value(prefix + "contrast", p.contrast).toDouble(), 0.2, 5.0);
            p.gamma = std::clamp(s.value(prefix + "gamma", p.gamma).toDouble(), 0.1, 2.5);
            p.red = std::clamp(s.value(prefix + "red", p.red).toInt(), 70, 245);
            p.green = std::clamp(s.value(prefix + "green", p.green).toInt(), 70, 245);
            p.blue = std::clamp(s.value(prefix + "blue", p.blue).toInt(), 70, 245);
        }
    }
}

void DisplayController::savePresets()
{
    QSettings s;
    s.setValue(QStringLiteral("display/colorEnhanceEnabled"), m_colorEnhanceEnabled);
    s.setValue(QStringLiteral("display/colorPresetIndex"), m_colorPresetIndex);
    for (int i = 0; i < 6; ++i) {
        const QString prefix = QStringLiteral("display/preset_%1/").arg(i);
        const auto &p = m_presets[static_cast<size_t>(i)];
        s.setValue(prefix + "brightness", p.brightness);
        s.setValue(prefix + "temperature", p.temperature);
        s.setValue(prefix + "saturation", p.saturation);
        s.setValue(prefix + "contrast", p.contrast);
        s.setValue(prefix + "gamma", p.gamma);
        s.setValue(prefix + "red", p.red);
        s.setValue(prefix + "green", p.green);
        s.setValue(prefix + "blue", p.blue);
    }
}

void DisplayController::refreshDisplayInfo()
{
    QVariantList rates;
    int currentHz = 0;

#ifdef Q_OS_WINDOWS
    DEVMODEW cur{};
    cur.dmSize = sizeof(cur);
    if (EnumDisplaySettingsW(nullptr, ENUM_CURRENT_SETTINGS, &cur)) {
        currentHz = static_cast<int>(cur.dmDisplayFrequency);
        std::set<int> uniqueHz;
        DEVMODEW dm{};
        dm.dmSize = sizeof(dm);
        for (DWORD i = 0; EnumDisplaySettingsW(nullptr, i, &dm); ++i) {
            if (dm.dmPelsWidth == cur.dmPelsWidth && dm.dmPelsHeight == cur.dmPelsHeight
                && dm.dmDisplayFrequency >= 30) {
                uniqueHz.insert(static_cast<int>(dm.dmDisplayFrequency));
            }
        }
        if (currentHz > 0) {
            uniqueHz.insert(currentHz);
        }
        for (int hz : uniqueHz) {
            rates.append(hz);
        }
    }
#elif defined(Q_OS_LINUX)
    const LinuxGdctlState gd = queryGdctlState();
    if (gd.valid) {
        currentHz = gd.currentHz;
        for (const auto &kv : gd.modeIdByHz) {
            rates.append(kv.first);
        }
    } else {
        QProcess proc;
        proc.start(QStringLiteral("xrandr"), {QStringLiteral("--query")});
        if (proc.waitForFinished(1200) && proc.exitCode() == 0) {
            const QString out = QString::fromUtf8(proc.readAllStandardOutput());
            const QRegularExpression re(QStringLiteral("(\\d+\\.\\d+)(\\*?)"));
            std::set<int> uniqueHz;
            bool inPrimary = false;
            for (const QString &line : out.split('\n')) {
                if (line.contains(QLatin1String(" connected primary")) || (!inPrimary && line.contains(QLatin1String(" connected ")))) {
                    inPrimary = true;
                    continue;
                }
                if (inPrimary && !line.startsWith(' ')) {
                    break;
                }
                if (inPrimary && line.contains('*')) {
                    auto it = re.globalMatch(line);
                    while (it.hasNext()) {
                        const auto m = it.next();
                        const int hz = static_cast<int>(std::lround(m.captured(1).toDouble()));
                        if (hz >= 30) {
                            uniqueHz.insert(hz);
                            if (m.captured(2) == QLatin1String("*")) {
                                currentHz = hz;
                            }
                        }
                    }
                    break;
                }
            }
            for (int hz : uniqueHz) {
                rates.append(hz);
            }
        }
    }
#endif

    const bool refreshDidChange = (m_refreshRates != rates) || (m_currentRefreshRate != currentHz);
    m_refreshRates = rates;
    m_currentRefreshRate = currentHz;
    if (refreshDidChange) {
        emit refreshChanged();
    }
    queryIccProfiles();

    // Heal drift if Windows/driver reset refresh rate (e.g. login init, sleep/wake, WM_DISPLAYCHANGE)
    // while auto-switch is enabled, with a bounded retry budget to avoid flicker loops.
    if (m_allowAutoApply && m_autoRefreshSwitch && m_hasPowerState && m_refreshRates.size() >= 2) {
        const int target = targetAutoRefreshRate(m_lastKnownAcOnline);
        if (target > 0) {
            if (m_currentRefreshRate == target) {
                if (m_autoRefreshRetryTimer) {
                    m_autoRefreshRetryTimer->stop();
                }
                const qint64 now = QDateTime::currentMSecsSinceEpoch();
                if (m_lastAutoApplyMs == 0 || (now - m_lastAutoApplyMs) > 10000) {
                    m_autoRefreshRetryCount = 0;
                }
            } else if (m_autoRefreshRetryCount < 3
                       && (!m_autoRefreshRetryTimer || !m_autoRefreshRetryTimer->isActive())) {
                const qint64 now = QDateTime::currentMSecsSinceEpoch();
                if (m_lastAutoApplyMs != 0 && (now - m_lastAutoApplyMs) <= 10000) {
                    ++m_autoRefreshRetryCount;
                }
                if (m_autoRefreshRetryCount < 3) {
                    scheduleAutoRefreshRetry(1200);
                }
            }
        }
    }
}

int DisplayController::targetAutoRefreshRate(bool acOnline) const
{
    if (m_refreshRates.size() < 2) {
        return 0;
    }
    if (!acOnline) {
        // Battery: lowest refresh rate >= 59 Hz (matching official Page3ViewModel)
        int low = 1000;
        for (const QVariant &v : m_refreshRates) {
            const int r = v.toInt();
            if (r > 58 && r < low) {
                low = r;
            }
        }
        return (low < 1000) ? low : 0;
    }
    // Adapter / USB: highest available refresh rate
    int high = 0;
    for (const QVariant &v : m_refreshRates) {
        high = std::max(high, v.toInt());
    }
    return high;
}

int DisplayController::queryCurrentRefreshRateOnly() const
{
#ifdef Q_OS_WINDOWS
    DEVMODEW cur{};
    cur.dmSize = sizeof(cur);
    if (EnumDisplaySettingsW(nullptr, ENUM_CURRENT_SETTINGS, &cur) && cur.dmDisplayFrequency >= 30) {
        return static_cast<int>(cur.dmDisplayFrequency);
    }
#elif defined(Q_OS_LINUX)
    const int liveHz = queryLinuxCurrentHz();
    if (liveHz >= 30) {
        return liveHz;
    }
#endif
    return m_currentRefreshRate;
}

void DisplayController::scheduleAutoRefreshRetry(int delayMs)
{
    if (!m_autoRefreshRetryTimer || m_autoRefreshRetryCount >= 3) {
        return;
    }
    static constexpr int kBackoffMs[] = {1500, 3000, 5000};
    const int chosen = (delayMs > 0)
        ? delayMs
        : kBackoffMs[std::clamp(m_autoRefreshRetryCount, 0, 2)];
    m_autoRefreshRetryTimer->start(chosen);
}

void DisplayController::setRefreshRate(int hz)
{
    if (m_autoRefreshRetryTimer) {
        m_autoRefreshRetryTimer->stop();
    }
    m_autoRefreshRetryCount = 0;
    applyRefreshRateInternal(hz, false);
}

bool DisplayController::applyRefreshRateInternal(int hz, bool isAuto)
{
    if (hz <= 0) {
        return false;
    }
    if (!isAuto && hz == m_currentRefreshRate) {
        return true;
    }

    bool ok = false;
    int actualHz = 0;
#ifdef Q_OS_WINDOWS
    DEVMODEW dm{};
    dm.dmSize = sizeof(dm);
    if (EnumDisplaySettingsW(nullptr, ENUM_CURRENT_SETTINGS, &dm)) {
        if (static_cast<int>(dm.dmDisplayFrequency) == hz) {
            actualHz = hz;
            ok = true;
        } else {
            dm.dmDisplayFrequency = static_cast<DWORD>(hz);
            dm.dmFields = DM_DISPLAYFREQUENCY;
            if (ChangeDisplaySettingsW(&dm, CDS_TEST) == DISP_CHANGE_SUCCESSFUL) {
                const LONG rc = ChangeDisplaySettingsW(&dm, CDS_UPDATEREGISTRY);
                if (rc == DISP_CHANGE_SUCCESSFUL) {
                    DEVMODEW verify{};
                    verify.dmSize = sizeof(verify);
                    if (EnumDisplaySettingsW(nullptr, ENUM_CURRENT_SETTINGS, &verify)) {
                        actualHz = static_cast<int>(verify.dmDisplayFrequency);
                        ok = (actualHz == hz);
                    } else {
                        actualHz = hz;
                        ok = true;
                    }
                }
            }
        }
    }
#elif defined(Q_OS_LINUX)
    const int liveHz = queryLinuxCurrentHz();
    if (liveHz == hz) {
        actualHz = hz;
        ok = true;
    } else {
        bool issued = applyGdctlRefreshRate(hz);
        if (!issued) {
            QProcess proc;
            proc.start(QStringLiteral("xrandr"), {QStringLiteral("--rate"), QString::number(hz)});
            issued = proc.waitForFinished(1500) && proc.exitCode() == 0;
        }
        if (issued) {
            const int verifiedHz = queryLinuxCurrentHz();
            if (verifiedHz >= 30) {
                actualHz = verifiedHz;
                ok = (verifiedHz == hz);
            } else {
                actualHz = hz;
                ok = true;
            }
        }
    }
#endif

    if (ok) {
        const bool changed = (m_currentRefreshRate != actualHz);
        m_currentRefreshRate = actualHz;
        if (isAuto) {
            m_lastAutoApplyMs = QDateTime::currentMSecsSinceEpoch();
        }
        if (changed) {
            emit refreshChanged();
        }
        return true;
    }

    if (actualHz > 0 && actualHz != m_currentRefreshRate) {
        m_currentRefreshRate = actualHz;
        emit refreshChanged();
    }
    if (isAuto) {
        if (m_autoRefreshRetryCount < 3) {
            const int delayIdx = m_autoRefreshRetryCount;
            ++m_autoRefreshRetryCount;
            static constexpr int kBackoffMs[] = {1500, 3000, 5000};
            if (m_autoRefreshRetryTimer) {
                m_autoRefreshRetryTimer->start(kBackoffMs[std::clamp(delayIdx, 0, 2)]);
            }
        }
    } else {
        emit toastRequested(QStringLiteral("切换刷新率 %1 Hz 失败").arg(hz), true);
        refreshDisplayInfo();
    }
    return false;
}

void DisplayController::setAutoRefreshSwitch(bool enabled, bool currentAcOnline)
{
    m_autoRefreshSwitch = enabled;
    m_lastKnownAcOnline = currentAcOnline;
    m_hasPowerState = true;
    m_autoRefreshRetryCount = 0;
    if (m_autoRefreshRetryTimer) {
        m_autoRefreshRetryTimer->stop();
    }
    QSettings s;
    s.setValue(QStringLiteral("display/autoRefreshSwitch"), enabled);
    emit refreshChanged();

    if (enabled && m_allowAutoApply) {
        applyAutoRefreshForPower(currentAcOnline);
    }
}

void DisplayController::handlePowerStateChanged(bool acOnline)
{
    const bool powerChanged = !m_hasPowerState || (acOnline != m_lastKnownAcOnline);
    m_lastKnownAcOnline = acOnline;
    m_hasPowerState = true;
    if (powerChanged) {
        m_autoRefreshRetryCount = 0;
        if (m_autoRefreshRetryTimer) {
            m_autoRefreshRetryTimer->stop();
        }
    }
    if (!m_allowAutoApply || !m_autoRefreshSwitch) {
        return;
    }
    // Always verify live refresh rate on power state signals (not only when acOnline flips),
    // fixing stuck 60Hz after login/reboot/sleep-resume or failed early switches.
    if (powerChanged) {
        applyAutoRefreshForPower(acOnline);
    } else if (m_refreshRates.size() >= 2) {
        const int liveHz = queryCurrentRefreshRateOnly();
        if (liveHz != m_currentRefreshRate && liveHz > 0) {
            m_currentRefreshRate = liveHz;
            emit refreshChanged();
        }
        const int target = targetAutoRefreshRate(acOnline);
        if (target > 0 && liveHz != target && m_autoRefreshRetryCount < 3
            && (!m_autoRefreshRetryTimer || !m_autoRefreshRetryTimer->isActive())) {
            applyAutoRefreshForPower(acOnline);
        }
    }
}

void DisplayController::onPowerResume()
{
    if (!m_allowAutoApply || !m_autoRefreshSwitch || !m_hasPowerState) {
        return;
    }
    m_autoRefreshRetryCount = 0;
    scheduleAutoRefreshRetry(800);
}

void DisplayController::applyAutoRefreshForPower(bool acOnline)
{
    if (m_refreshRates.size() < 2) {
        refreshDisplayInfo();
    }
    if (m_refreshRates.size() < 2) {
        return;
    }
    const int liveHz = queryCurrentRefreshRateOnly();
    if (liveHz > 0 && liveHz != m_currentRefreshRate) {
        m_currentRefreshRate = liveHz;
        emit refreshChanged();
    }
    const int target = targetAutoRefreshRate(acOnline);
    if (target > 0 && target != m_currentRefreshRate) {
        applyRefreshRateInternal(target, true);
    } else if (target > 0 && m_autoRefreshRetryTimer) {
        m_autoRefreshRetryTimer->stop();
    }
}

void DisplayController::applyCurrentGamma()
{
    if (!m_colorEnhanceSupported) {
        return;
    }
    const auto ramp = buildGammaRamp(currentPreset());
#ifdef Q_OS_WINDOWS
    win32WriteGammaRamp(ramp);
#elif defined(Q_OS_LINUX)
    const auto &p = currentPreset();
    float rg = 1.0f, gg = 1.0f, bg = 1.0f;
    kelvinToGains(static_cast<float>(p.temperature), rg, gg, bg);
    const double r = std::clamp(rg * (p.red / 128.0) * p.gamma, 0.2, 3.0);
    const double g = std::clamp(gg * (p.green / 128.0) * p.gamma, 0.2, 3.0);
    const double b = std::clamp(bg * (p.blue / 128.0) * p.gamma, 0.2, 3.0);
    const double br = std::clamp(p.brightness / 50.0, 0.2, 2.0);
    QProcess::startDetached(
        QStringLiteral("xrandr"),
        {QStringLiteral("--gamma"), QStringLiteral("%1:%2:%3").arg(r, 0, 'f', 2).arg(g, 0, 'f', 2).arg(b, 0, 'f', 2),
         QStringLiteral("--brightness"), QString::number(br, 'f', 2)});
#endif
}

void DisplayController::restoreOriginalGamma()
{
    if (!m_colorEnhanceSupported) {
        return;
    }
#ifdef Q_OS_WINDOWS
    if (m_hasOriginalRamp) {
        win32WriteGammaRamp(m_originalRamp);
    } else {
        win32WriteGammaRamp(buildIdentityRamp());
    }
#elif defined(Q_OS_LINUX)
    QProcess::startDetached(
        QStringLiteral("xrandr"),
        {QStringLiteral("--gamma"), QStringLiteral("1.0:1.0:1.0"),
         QStringLiteral("--brightness"), QStringLiteral("1.0")});
#endif
}

void DisplayController::setColorEnhanceEnabled(bool enabled)
{
    if (m_colorEnhanceEnabled == enabled) {
        return;
    }
    if (enabled && !m_hasOriginalRamp) {
#ifdef Q_OS_WINDOWS
        m_hasOriginalRamp = win32ReadGammaRamp(m_originalRamp);
#endif
    }
    m_colorEnhanceEnabled = enabled;
    if (enabled) {
        applyCurrentGamma();
    } else {
        restoreOriginalGamma();
    }
    savePresets();
    emit colorChanged();
}

void DisplayController::setColorPresetIndex(int index)
{
    const int clamped = std::clamp(index, 0, 5);
    if (m_colorPresetIndex == clamped) {
        return;
    }
    m_colorPresetIndex = clamped;
    if (m_colorEnhanceEnabled) {
        applyCurrentGamma();
    }
    savePresets();
    emit colorChanged();
}

void DisplayController::setColorParams(int brightness, int temperature, double saturation,
                                       double contrast, double gamma, int red, int green, int blue)
{
    auto &p = currentPresetMut();
    p.brightness = std::clamp(brightness, 30, 100);
    p.temperature = std::clamp(temperature, 4000, 20000);
    p.saturation = std::clamp(saturation, 0.0, 5.0);
    p.contrast = std::clamp(contrast, 0.2, 5.0);
    p.gamma = std::clamp(gamma, 0.1, 2.5);
    p.red = std::clamp(red, 70, 245);
    p.green = std::clamp(green, 70, 245);
    p.blue = std::clamp(blue, 70, 245);

    if (m_colorEnhanceEnabled) {
        applyCurrentGamma();
    }
    savePresets();
    emit colorChanged();
}

void DisplayController::resetColorEnhance()
{
    m_colorEnhanceEnabled = false;
    m_colorPresetIndex = 0;
    loadDefaultPresets();
    restoreOriginalGamma();
    savePresets();
    emit colorChanged();
}

bool DisplayController::canApplyCalibration() const
{
    if (!m_biosSerial.isEmpty()) {
        return true;
    }
    for (const QString &name : m_iccNames) {
        if (!isStandardSrgbName(name)) {
            return true;
        }
    }
    return false;
}

QString DisplayController::findFactoryProfilePath(QString *outName) const
{
    int bestRank = 999;
    QString bestPath;
    QString bestName;

    for (int i = 0; i < m_iccPaths.size(); ++i) {
        const QString &name = m_iccNames.at(i);
        const QString &path = m_iccPaths.at(i);
        if (isStandardSrgbName(name)) {
            continue;
        }
        const int rank = factoryMatchRank(name, m_biosSerial);
        if (rank < bestRank) {
            bestRank = rank;
            bestPath = path;
            bestName = name;
        }
    }
    if (!bestPath.isEmpty()) {
        if (outName) {
            *outName = bestName;
        }
        return bestPath;
    }
    return {};
}

void DisplayController::queryIccProfiles()
{
    QStringList nextNames;
    QStringList nextPaths;
    QString nextActiveName;
    QString nextActivePath;
    bool nextCalibrationActive = false;

    QStringList rawCandidates;
    for (const QString &dirPath : calibrationSearchDirs()) {
        const QDir dir(dirPath);
        if (!dir.exists()) {
            continue;
        }
        const auto files = dir.entryInfoList(
            {QStringLiteral("*.icm"), QStringLiteral("*.icc")}, QDir::Files, QDir::Name);
        for (const QFileInfo &fi : files) {
            rawCandidates.append(QDir::toNativeSeparators(fi.absoluteFilePath()));
        }
    }

#ifdef Q_OS_WINDOWS
    const QString devName = primaryDisplayDeviceName();
    const QString devKey = primaryMonitorDeviceKey(devName);
    const std::wstring devW = devName.toStdWString();
    const ActiveDisplayIds ids = primaryDisplayIds(devName);
    const QString colorDir = windowsColorDirectory();

    WCS_PROFILE_MANAGEMENT_SCOPE activeScope = WCS_PROFILE_MANAGEMENT_SCOPE_SYSTEM_WIDE;
    if (ids.valid) {
        WCS_PROFILE_MANAGEMENT_SCOPE sc = WCS_PROFILE_MANAGEMENT_SCOPE_SYSTEM_WIDE;
        if (SUCCEEDED(ColorProfileGetDisplayUserScope(ids.adapterId, ids.sourceId, &sc))) {
            activeScope = sc;
        }
    } else if (!devKey.isEmpty()) {
        BOOL perUser = FALSE;
        if (WcsGetUsePerUserProfiles(devKey.toStdWString().c_str(), kClassMonitor, &perUser)) {
            activeScope = perUser ? WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER
                                  : WCS_PROFILE_MANAGEMENT_SCOPE_SYSTEM_WIDE;
        }
    }

    auto resolveColorFile = [&](const QString &nameOrPath) -> QString {
        if (nameOrPath.isEmpty()) {
            return {};
        }
        QFileInfo fi(nameOrPath);
        if (fi.isAbsolute() && fi.exists()) {
            return QDir::toNativeSeparators(fi.absoluteFilePath());
        }
        const QString inSpool = QDir::toNativeSeparators(colorDir + QLatin1Char('/') + fi.fileName());
        if (QFileInfo::exists(inSpool)) {
            return inSpool;
        }
        return nameOrPath;
    };

    if (ids.valid) {
        LPWSTR defW = nullptr;
        if (SUCCEEDED(ColorProfileGetDisplayDefault(activeScope, ids.adapterId, ids.sourceId,
                                                  CPT_ICC, CPST_NONE, &defW))
            && defW) {
            const QString defName = QFileInfo(QString::fromWCharArray(defW)).fileName();
            LocalFree(defW);
            const QString resolved = resolveColorFile(defName);
            if (!resolved.isEmpty() && isMonitorRgbIccFile(resolved)) {
                nextActiveName = defName;
                nextActivePath = resolved;
            }
        }
        LPWSTR *profList = nullptr;
        DWORD profCount = 0;
        if (SUCCEEDED(ColorProfileGetDisplayList(activeScope, ids.adapterId, ids.sourceId,
                                                 &profList, &profCount))
            && profList) {
            for (DWORD i = 0; i < profCount; ++i) {
                if (profList[i]) {
                    const QString resolved = resolveColorFile(QString::fromWCharArray(profList[i]));
                    if (!resolved.isEmpty()) {
                        rawCandidates.append(resolved);
                    }
                }
            }
            LocalFree(profList);
        }
    }

    if (nextActiveName.isEmpty() && !devKey.isEmpty()) {
        const std::wstring keyW = devKey.toStdWString();
        DWORD bytes = 0;
        if (WcsGetDefaultColorProfileSize(activeScope, keyW.c_str(), CPT_ICC, CPST_NONE, 0, &bytes)
            && bytes >= sizeof(wchar_t)) {
            std::vector<wchar_t> wbuf(bytes / sizeof(wchar_t) + 1, 0);
            if (WcsGetDefaultColorProfile(activeScope, keyW.c_str(), CPT_ICC, CPST_NONE, 0, bytes, wbuf.data())) {
                const QString defName = QFileInfo(QString::fromWCharArray(wbuf.data())).fileName();
                const QString resolved = resolveColorFile(defName);
                if (!resolved.isEmpty() && isMonitorRgbIccFile(resolved)) {
                    nextActiveName = defName;
                    nextActivePath = resolved;
                }
            }
        }
    }

    HDC hdc = CreateDCW(L"DISPLAY", devW.c_str(), nullptr, nullptr);
    if (!hdc) {
        hdc = CreateDCW(L"DISPLAY", nullptr, nullptr, nullptr);
    }
    if (hdc) {
        DWORD bufLen = MAX_PATH;
        std::vector<wchar_t> curBuf(bufLen, 0);
        if (GetICMProfileW(hdc, &bufLen, curBuf.data())) {
            const QString curPath = QDir::toNativeSeparators(QString::fromWCharArray(curBuf.data()));
            if (isMonitorRgbIccFile(curPath)) {
                rawCandidates.append(curPath);
                if (nextActiveName.isEmpty()) {
                    nextActiveName = QFileInfo(curPath).fileName();
                    nextActivePath = curPath;
                }
            }
        }
        QStringList gdiList;
        EnumICMProfilesW(hdc, enumIcmCallback, reinterpret_cast<LPARAM>(&gdiList));
        for (const QString &p : gdiList) {
            rawCandidates.append(QDir::toNativeSeparators(p));
        }
        DeleteDC(hdc);
    }
#elif defined(Q_OS_LINUX)
    const QString colordActive = queryLinuxColordActiveIccPath();
    if (!colordActive.isEmpty() && isMonitorRgbIccFile(colordActive)
        && !isStandardSrgbName(QFileInfo(colordActive).fileName())) {
        rawCandidates.append(colordActive);
        nextActiveName = QFileInfo(colordActive).fileName();
        nextActivePath = colordActive;
    } else if (colordActive.isEmpty()) {
        QSettings s;
        const QString savedIcc = s.value(QStringLiteral("display/linuxIccPath")).toString();
        if (!savedIcc.isEmpty() && isMonitorRgbIccFile(savedIcc)
            && !isStandardSrgbName(QFileInfo(savedIcc).fileName())) {
            rawCandidates.append(savedIcc);
            nextActiveName = QFileInfo(savedIcc).fileName();
            nextActivePath = savedIcc;
        }
    }
#endif

    // Deduplicate valid RGB monitor ICC profiles and order:
    // 1. Official factory calibration profile (<BiosSN>.icm / ColorProfile.icm)
    // 2. Other custom monitor ICC profiles
    // 3. Standard sRGB baseline
    struct CandidateItem {
        QString name;
        QString path;
        int sortRank;
    };
    std::vector<CandidateItem> items;
    for (const QString &p : rawCandidates) {
        if (!isMonitorRgbIccFile(p)) {
            continue;
        }
        const QString fname = QFileInfo(p).fileName();
#ifdef Q_OS_LINUX
        if (fname.startsWith(QLatin1String("edid-"), Qt::CaseInsensitive)
            && fname.endsWith(QLatin1String(".icc"), Qt::CaseInsensitive)) {
            continue;
        }
#endif
        const bool already = std::any_of(items.begin(), items.end(), [&](const CandidateItem &it) {
            return it.name.compare(fname, Qt::CaseInsensitive) == 0;
        });
        if (already) {
            continue;
        }
        int rank = factoryMatchRank(fname, m_biosSerial);
        if (isStandardSrgbName(fname)) {
            rank = 1000;
        } else if (rank >= 99) {
            rank = 50;
        }
        items.push_back({fname, p, rank});
    }
    std::sort(items.begin(), items.end(), [](const CandidateItem &a, const CandidateItem &b) {
        if (a.sortRank != b.sortRank) {
            return a.sortRank < b.sortRank;
        }
        return QString::compare(a.name, b.name, Qt::CaseInsensitive) < 0;
    });

    for (const CandidateItem &it : items) {
        nextNames.append(it.name);
        nextPaths.append(it.path);
    }

    if (nextActiveName.isEmpty() && nextNames.contains(QLatin1String("sRGB Color Space Profile.icm"), Qt::CaseInsensitive)) {
        nextActiveName = QStringLiteral("sRGB Color Space Profile.icm");
        const int idx = nextNames.indexOf(nextActiveName);
        if (idx >= 0) {
            nextActivePath = nextPaths.at(idx);
        }
    }

    QString nextFactoryName;
    for (const CandidateItem &it : items) {
        if (!isStandardSrgbName(it.name) && it.sortRank <= 10) {
            nextFactoryName = it.name;
            break;
        }
    }
    if (nextFactoryName.isEmpty() && !m_biosSerial.isEmpty()) {
        nextFactoryName = m_biosSerial + QStringLiteral(".icm");
    }

    nextCalibrationActive = !nextActiveName.isEmpty() && !isStandardSrgbName(nextActiveName);

    const bool changed = (m_iccNames != nextNames)
                      || (m_iccPaths != nextPaths)
                      || (m_activeIccName != nextActiveName)
                      || (m_activeIccPath != nextActivePath)
                      || (m_factoryIccName != nextFactoryName)
                      || (m_calibrationActive != nextCalibrationActive);
    m_iccNames = nextNames;
    m_iccPaths = nextPaths;
    m_activeIccName = nextActiveName;
    m_activeIccPath = nextActivePath;
    m_factoryIccName = nextFactoryName;
    m_calibrationActive = nextCalibrationActive;
    if (changed) {
        emit iccChanged();
    }
}

void DisplayController::applyStandardCalibration()
{
    bool ok = false;
#ifdef Q_OS_WINDOWS
    const QString devName = primaryDisplayDeviceName();
    const QString devKey = primaryMonitorDeviceKey(devName);
    const ActiveDisplayIds ids = primaryDisplayIds(devName);
    const QString colorDir = windowsColorDirectory();
    const QString srgbPath = QDir::toNativeSeparators(colorDir + QStringLiteral("/sRGB Color Space Profile.icm"));

    // Collect every custom calibrated/associated profile on both scopes to disassociate cleanly
    // (matches official Page5ViewModel.RemoveIcmProfileCommand).
    QStringList toDisassociate;
    for (const QString &name : m_iccNames) {
        if (!isStandardSrgbName(name) && !toDisassociate.contains(name, Qt::CaseInsensitive)) {
            toDisassociate.append(name);
        }
    }
    if (ids.valid) {
        for (WCS_PROFILE_MANAGEMENT_SCOPE sc : {WCS_PROFILE_MANAGEMENT_SCOPE_SYSTEM_WIDE,
                                                WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER}) {
            LPWSTR *profList = nullptr;
            DWORD profCount = 0;
            if (SUCCEEDED(ColorProfileGetDisplayList(sc, ids.adapterId, ids.sourceId, &profList, &profCount))
                && profList) {
                for (DWORD i = 0; i < profCount; ++i) {
                    if (profList[i]) {
                        const QString fn = QFileInfo(QString::fromWCharArray(profList[i])).fileName();
                        if (!toDisassociate.contains(fn, Qt::CaseInsensitive)) {
                            toDisassociate.append(fn);
                        }
                    }
                }
                LocalFree(profList);
            }
            LPWSTR defW = nullptr;
            if (SUCCEEDED(ColorProfileGetDisplayDefault(sc, ids.adapterId, ids.sourceId, CPT_ICC, CPST_NONE, &defW))
                && defW) {
                const QString fn = QFileInfo(QString::fromWCharArray(defW)).fileName();
                LocalFree(defW);
                if (!toDisassociate.contains(fn, Qt::CaseInsensitive)) {
                    toDisassociate.append(fn);
                }
            }
        }
    }
    if (!devKey.isEmpty()) {
        const std::wstring keyW = devKey.toStdWString();
        for (WCS_PROFILE_MANAGEMENT_SCOPE sc : {WCS_PROFILE_MANAGEMENT_SCOPE_SYSTEM_WIDE,
                                                WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER}) {
            DWORD bytes = 0;
            if (WcsGetDefaultColorProfileSize(sc, keyW.c_str(), CPT_ICC, CPST_NONE, 0, &bytes)
                && bytes >= sizeof(wchar_t)) {
                std::vector<wchar_t> wbuf(bytes / sizeof(wchar_t) + 1, 0);
                if (WcsGetDefaultColorProfile(sc, keyW.c_str(), CPT_ICC, CPST_NONE, 0, bytes, wbuf.data())) {
                    const QString fn = QFileInfo(QString::fromWCharArray(wbuf.data())).fileName();
                    if (!toDisassociate.contains(fn, Qt::CaseInsensitive)) {
                        toDisassociate.append(fn);
                    }
                }
            }
        }
    }

    for (const QString &name : toDisassociate) {
        const std::wstring nameW = name.toStdWString();
        if (ids.valid) {
            ColorProfileRemoveDisplayAssociation(WCS_PROFILE_MANAGEMENT_SCOPE_SYSTEM_WIDE,
                                                 nameW.c_str(), ids.adapterId, ids.sourceId, FALSE);
            ColorProfileRemoveDisplayAssociation(WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
                                                 nameW.c_str(), ids.adapterId, ids.sourceId, FALSE);
        }
        if (!devKey.isEmpty()) {
            const std::wstring keyW = devKey.toStdWString();
            WcsDisassociateColorProfileFromDevice(WCS_PROFILE_MANAGEMENT_SCOPE_SYSTEM_WIDE,
                                                  nameW.c_str(), keyW.c_str());
            WcsDisassociateColorProfileFromDevice(WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
                                                  nameW.c_str(), keyW.c_str());
        }
    }

    // Check whether SYSTEM_WIDE still holds a custom default (e.g. non-elevated E_ACCESSDENIED).
    bool sysStillCalibrated = false;
    if (ids.valid) {
        LPWSTR defW = nullptr;
        if (SUCCEEDED(ColorProfileGetDisplayDefault(WCS_PROFILE_MANAGEMENT_SCOPE_SYSTEM_WIDE,
                                                  ids.adapterId, ids.sourceId, CPT_ICC, CPST_NONE, &defW))
            && defW) {
            const QString sysName = QFileInfo(QString::fromWCharArray(defW)).fileName();
            LocalFree(defW);
            sysStillCalibrated = !sysName.isEmpty() && !isStandardSrgbName(sysName);
        }
    }
    if (!devKey.isEmpty()) {
        const std::wstring keyW = devKey.toStdWString();
        const std::wstring srgbW = L"sRGB Color Space Profile.icm";
        if (sysStillCalibrated) {
            // Non-elevated fallback: switch Windows to per-user scope with standard sRGB.
            WcsSetUsePerUserProfiles(keyW.c_str(), kClassMonitor, TRUE);
            if (ids.valid) {
                ColorProfileAddDisplayAssociation(WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
                                                  srgbW.c_str(), ids.adapterId, ids.sourceId, TRUE, FALSE);
            }
            WcsAssociateColorProfileWithDevice(WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER, srgbW.c_str(), keyW.c_str());
            WcsSetDefaultColorProfile(WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER, keyW.c_str(),
                                      CPT_ICC, CPST_NONE, 0, srgbW.c_str());
        } else {
            // Clean system-wide standard state matching official ControlCenter.
            WcsSetUsePerUserProfiles(keyW.c_str(), kClassMonitor, FALSE);
            if (ids.valid) {
                ColorProfileRemoveDisplayAssociation(WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
                                                     srgbW.c_str(), ids.adapterId, ids.sourceId, FALSE);
            }
            WcsDisassociateColorProfileFromDevice(WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
                                                  srgbW.c_str(), keyW.c_str());
        }
    }

    if (QFileInfo::exists(srgbPath)) {
        HDC hdc = CreateDCW(L"DISPLAY", devName.toStdWString().c_str(), nullptr, nullptr);
        if (hdc) {
            ok = SetICMProfileW(hdc, const_cast<LPWSTR>(srgbPath.toStdWString().c_str())) != FALSE;
            DeleteDC(hdc);
        }
    }

    m_originalRamp = buildIdentityRamp();
    m_hasOriginalRamp = true;
    if (!m_colorEnhanceEnabled) {
        if (win32WriteGammaRamp(m_originalRamp)) {
            ok = true;
        }
    } else {
        ok = true;
    }
#elif defined(Q_OS_LINUX)
    QSettings s;
    s.remove(QStringLiteral("display/linuxIccPath"));
    const bool colordOk = applyLinuxColordStandard();
    m_originalRamp = buildIdentityRamp();
    m_hasOriginalRamp = true;
    if (!m_colorEnhanceEnabled) {
        restoreOriginalGamma();
    }
    ok = colordOk || m_colorEnhanceSupported;
#endif

    queryIccProfiles();
    emit iccChanged();
}

bool DisplayController::applyCalibrationFromPath(const QString &filePath, const QString &fileName)
{
    if (!isMonitorRgbIccFile(filePath)) {
        emit toastRequested(QStringLiteral("无效的显示器 ICC 配置文件：%1").arg(fileName), true);
        return false;
    }
    if (isStandardSrgbName(fileName)) {
        applyStandardCalibration();
        return true;
    }

    bool ok = false;
#ifdef Q_OS_WINDOWS
    const QString devName = primaryDisplayDeviceName();
    const QString devKey = primaryMonitorDeviceKey(devName);
    const ActiveDisplayIds ids = primaryDisplayIds(devName);
    const QString colorDir = windowsColorDirectory();
    const QString installedPath = QDir::toNativeSeparators(colorDir + QLatin1Char('/') + fileName);
    const QString nativeSrcPath = QDir::toNativeSeparators(filePath);

    // 1. Install into Windows color spool directory (matches ColorProfileImport.InstallColorProfile)
    bool needsInstall = !QFileInfo::exists(installedPath)
                     || (QFileInfo(installedPath).size() != QFileInfo(nativeSrcPath).size());
    if (needsInstall) {
        if (!InstallColorProfileW(nullptr, nativeSrcPath.toStdWString().c_str())) {
            // Fallback copy if path wasn't already inside spool dir
            if (QFileInfo(installedPath).canonicalFilePath() != QFileInfo(nativeSrcPath).canonicalFilePath()) {
                QFile::remove(installedPath);
                QFile::copy(nativeSrcPath, installedPath);
            }
        }
    }

    const QString targetPath = QFileInfo::exists(installedPath) ? installedPath : nativeSrcPath;
    const std::wstring nameW = fileName.toStdWString();

    // 2. Enable WCS calibration management (matches ColorProfileImport.SetCalibrationManagementState)
    WcsSetCalibrationManagementState(TRUE);

    // 3. Try system-wide scope first (matches Official ControlCenter), fall back to per-user if non-elevated.
    bool sysOk = false;
    if (ids.valid) {
        sysOk = SUCCEEDED(ColorProfileAddDisplayAssociation(WCS_PROFILE_MANAGEMENT_SCOPE_SYSTEM_WIDE,
                                                          nameW.c_str(), ids.adapterId, ids.sourceId,
                                                          TRUE, FALSE));
    }
    if (!devKey.isEmpty()) {
        const std::wstring keyW = devKey.toStdWString();
        const bool assocSys = WcsAssociateColorProfileWithDevice(WCS_PROFILE_MANAGEMENT_SCOPE_SYSTEM_WIDE,
                                                                 nameW.c_str(), keyW.c_str()) != FALSE;
        const bool defSys = WcsSetDefaultColorProfile(WCS_PROFILE_MANAGEMENT_SCOPE_SYSTEM_WIDE, keyW.c_str(),
                                                      CPT_ICC, CPST_NONE, 0, nameW.c_str()) != FALSE;
        sysOk = sysOk || (assocSys && defSys);
    }

    bool userOk = false;
    if (ids.valid) {
        userOk = SUCCEEDED(ColorProfileAddDisplayAssociation(WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
                                                           nameW.c_str(), ids.adapterId, ids.sourceId,
                                                           TRUE, FALSE));
    }
    if (!devKey.isEmpty()) {
        const std::wstring keyW = devKey.toStdWString();
        const bool assocUsr = WcsAssociateColorProfileWithDevice(WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
                                                                 nameW.c_str(), keyW.c_str()) != FALSE;
        const bool defUsr = WcsSetDefaultColorProfile(WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER, keyW.c_str(),
                                                      CPT_ICC, CPST_NONE, 0, nameW.c_str()) != FALSE;
        userOk = userOk || (assocUsr && defUsr);

        // If SYSTEM_WIDE couldn't be written (non-elevated), switch this display to per-user scope so Windows applies it.
        WcsSetUsePerUserProfiles(keyW.c_str(), kClassMonitor, sysOk ? FALSE : TRUE);
    }

    // 4. Activate profile on GDI display DC (matches ColorProfileImport.SetActiveColorProfile)
    HDC hdc = CreateDCW(L"DISPLAY", devName.toStdWString().c_str(), nullptr, nullptr);
    if (hdc) {
        if (SetICMProfileW(hdc, const_cast<LPWSTR>(targetPath.toStdWString().c_str()))) {
            ok = true;
        }
        DeleteDC(hdc);
    }
    if (sysOk || userOk) {
        ok = true;
    }

    // 5. Immediately apply embedded ICC VCGT calibration curve to GPU LUT so calibration takes effect instantly
    std::array<uint16_t, 768> vcgt{};
    m_originalRamp = parseIccVcgtRamp(targetPath, vcgt) ? vcgt : buildIdentityRamp();
    m_hasOriginalRamp = true;
    if (!m_colorEnhanceEnabled) {
        if (win32WriteGammaRamp(m_originalRamp)) {
            ok = true;
        }
    }
#elif defined(Q_OS_LINUX)
    QSettings s;
    s.setValue(QStringLiteral("display/linuxIccPath"), filePath);
    const bool colordOk = applyLinuxColordIcc(filePath);
    std::array<uint16_t, 768> vcgt{};
    m_originalRamp = parseIccVcgtRamp(filePath, vcgt) ? vcgt : buildIdentityRamp();
    m_hasOriginalRamp = true;
    if (!m_colorEnhanceEnabled && m_colorEnhanceSupported) {
        // Approximate VCGT mid-tone channel gamma on X11 via xrandr
        auto chGamma = [&](int ch) -> double {
            const double mid = std::clamp(m_originalRamp[ch * 256 + 128] / 65535.0, 0.05, 0.98);
            const double base = 128.0 / 255.0;
            return std::clamp(std::log(mid) / std::log(base), 0.4, 2.5);
        };
        QProcess::startDetached(
            QStringLiteral("xrandr"),
            {QStringLiteral("--gamma"),
             QStringLiteral("%1:%2:%3").arg(chGamma(0), 0, 'f', 3).arg(chGamma(1), 0, 'f', 3).arg(chGamma(2), 0, 'f', 3),
             QStringLiteral("--brightness"), QStringLiteral("1.0")});
    }
    ok = colordOk || m_colorEnhanceSupported;
#endif

    queryIccProfiles();
    if (!ok) {
        emit toastRequested(QStringLiteral("应用色彩配置文件失败：%1").arg(fileName), true);
    }
    return ok;
}

void DisplayController::applyFactoryCalibration()
{
    if (m_calibrationBusy) {
        return;
    }

    QString fname;
    const QString foundPath = findFactoryProfilePath(&fname);
    if (!foundPath.isEmpty()) {
        // If user has only a non-SN fallback while BIOS SN exists, check if it's an exact SN/ColorProfile match;
        // if an exact match exists, apply immediately offline; otherwise try fetching SN profile first.
        const int rank = factoryMatchRank(fname, m_biosSerial);
        if (rank <= 3 || m_biosSerial.isEmpty()) {
            applyCalibrationFromPath(foundPath, fname);
            return;
        }
    }

    if (!m_biosSerial.isEmpty()) {
        fetchAndApplyOfficialCalibration();
        return;
    }

    if (!foundPath.isEmpty()) {
        applyCalibrationFromPath(foundPath, fname);
    } else {
        emit toastRequested(QStringLiteral("未找到可用的 ICC 校色配置文件"), true);
    }
}

void DisplayController::fetchAndApplyOfficialCalibration()
{
    if (m_calibrationBusy || m_biosSerial.isEmpty()) {
        return;
    }
    if (!m_nam) {
        m_nam = new QNetworkAccessManager(this);
    }

    m_calibrationBusy = true;
    emit iccChanged();

    QUrl apiUrl(QStringLiteral("http://112.80.53.142:3080/storage/mfg/CalibrationFiles.php"));
    QUrlQuery query;
    query.addQueryItem(QStringLiteral("deviceSn"), m_biosSerial);
    query.addQueryItem(QStringLiteral("deviceModel"), QStringLiteral("ModelX"));
    query.addQueryItem(QStringLiteral("firmwareVersion"), QStringLiteral("1.0.0"));
    apiUrl.setQuery(query);

    QNetworkRequest req(apiUrl);
    req.setTransferTimeout(10000);
    QNetworkReply *metaReply = m_nam->get(req);

    QObject::connect(metaReply, &QNetworkReply::finished, this, [this, metaReply]() {
        metaReply->deleteLater();
        auto finishFail = [&](const QString &msg) {
            m_calibrationBusy = false;
            // Fallback to any non-sRGB local monitor profile if network fetch failed
            QString fbName;
            const QString fbPath = findFactoryProfilePath(&fbName);
            emit iccChanged();
            if (!fbPath.isEmpty()) {
                applyCalibrationFromPath(fbPath, fbName);
            } else {
                emit toastRequested(msg, true);
            }
        };

        if (metaReply->error() != QNetworkReply::NoError) {
            finishFail(QStringLiteral("获取官方校色配置文件失败：%1").arg(metaReply->errorString()));
            return;
        }

        const QJsonDocument doc = QJsonDocument::fromJson(metaReply->readAll());
        const QJsonObject root = doc.object();
        const QJsonArray dataArr = root.value(QStringLiteral("data")).toArray();
        if (root.value(QStringLiteral("code")).toInt() != 200 || dataArr.isEmpty()) {
            finishFail(QStringLiteral("官方服务器未返回当前机型的校色文件"));
            return;
        }

        const QJsonObject item = dataArr.first().toObject();
        const QString safeName = QFileInfo(item.value(QStringLiteral("fileName")).toString()).fileName();
        const QString dlUrl = item.value(QStringLiteral("downloadUrl")).toString();
        const QString expectedMd5 = item.value(QStringLiteral("md5")).toString().trimmed().toLower();
        if (safeName.isEmpty() || dlUrl.isEmpty()
            || (!safeName.endsWith(QLatin1String(".icm"), Qt::CaseInsensitive)
                && !safeName.endsWith(QLatin1String(".icc"), Qt::CaseInsensitive))) {
            finishFail(QStringLiteral("官方校色文件元数据无效"));
            return;
        }

        QNetworkRequest dlReq{QUrl(dlUrl)};
        dlReq.setTransferTimeout(15000);
        QNetworkReply *fileReply = m_nam->get(dlReq);
        QObject::connect(fileReply, &QNetworkReply::finished, this,
                         [this, fileReply, safeName, expectedMd5, finishFail]() {
            fileReply->deleteLater();
            if (fileReply->error() != QNetworkReply::NoError) {
                finishFail(QStringLiteral("下载校色文件失败：%1").arg(fileReply->errorString()));
                return;
            }
            const QByteArray bytes = fileReply->readAll();
            if (bytes.size() <= 1024 || !isMonitorRgbIccBytes(bytes)) {
                finishFail(QStringLiteral("下载的校色文件格式无效"));
                return;
            }
            if (!expectedMd5.isEmpty()) {
                const QString actualMd5 = QString::fromLatin1(
                    QCryptographicHash::hash(bytes, QCryptographicHash::Md5).toHex()).toLower();
                if (actualMd5 != expectedMd5) {
                    finishFail(QStringLiteral("校色文件 MD5 校验失败"));
                    return;
                }
            }

            const QString dirPath = localCalibrationDir();
            QDir().mkpath(dirPath);
            const QString destPath = QDir::toNativeSeparators(dirPath + QLatin1Char('/') + safeName);
            QFile out(destPath);
            if (!out.open(QIODevice::WriteOnly | QIODevice::Truncate) || out.write(bytes) != bytes.size()) {
                finishFail(QStringLiteral("保存校色文件失败：%1").arg(destPath));
                return;
            }
            out.close();

            m_calibrationBusy = false;
            applyCalibrationFromPath(destPath, safeName);
        });
    });
}

void DisplayController::applyIccProfileByIndex(int index)
{
    if (index < 0 || index >= m_iccPaths.size()) {
        emit toastRequested(QStringLiteral("未找到可应用的 ICC 校色配置文件"), true);
        return;
    }
    applyCalibrationFromPath(m_iccPaths.at(index), m_iccNames.at(index));
}
