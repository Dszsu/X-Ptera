#include "displaycontroller.h"

#include <QDir>
#include <QFileInfo>
#include <QProcess>
#include <QRegularExpression>
#include <QSettings>
#include <algorithm>
#include <cmath>
#include <set>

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
#endif

} // namespace

DisplayController::DisplayController(bool allowApplyOnStartup, QObject *parent)
    : QObject(parent)
{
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
    m_autoRefreshSwitch = s.value(QStringLiteral("display/autoRefreshSwitch"), false).toBool();
    m_colorEnhanceEnabled = s.value(QStringLiteral("display/colorEnhanceEnabled"), false).toBool();
    m_colorPresetIndex = std::clamp(s.value(QStringLiteral("display/colorPresetIndex"), 0).toInt(), 0, 5);

    for (int i = 0; i < 6; ++i) {
        const QString prefix = QStringLiteral("display/preset_%1/").arg(i);
        if (s.contains(prefix + QStringLiteral("brightness"))) {
            auto &p = m_presets[static_cast<size_t>(i)];
            p.brightness = std::clamp(s.value(prefix + "brightness", p.brightness).toInt(), 10, 100);
            p.temperature = std::clamp(s.value(prefix + "temperature", p.temperature).toInt(), 3000, 10000);
            p.saturation = std::clamp(s.value(prefix + "saturation", p.saturation).toDouble(), 0.0, 2.0);
            p.contrast = std::clamp(s.value(prefix + "contrast", p.contrast).toDouble(), 0.5, 1.5);
            p.gamma = std::clamp(s.value(prefix + "gamma", p.gamma).toDouble(), 0.5, 2.0);
            p.red = std::clamp(s.value(prefix + "red", p.red).toInt(), 50, 200);
            p.green = std::clamp(s.value(prefix + "green", p.green).toInt(), 50, 200);
            p.blue = std::clamp(s.value(prefix + "blue", p.blue).toInt(), 50, 200);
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
#endif

    const bool refreshDidChange = (m_refreshRates != rates) || (m_currentRefreshRate != currentHz);
    m_refreshRates = rates;
    m_currentRefreshRate = currentHz;
    if (refreshDidChange) {
        emit refreshChanged();
    }
    queryIccProfiles();
}

void DisplayController::setRefreshRate(int hz)
{
    if (hz <= 0 || hz == m_currentRefreshRate) {
        return;
    }

    bool ok = false;
#ifdef Q_OS_WINDOWS
    DEVMODEW dm{};
    dm.dmSize = sizeof(dm);
    if (EnumDisplaySettingsW(nullptr, ENUM_CURRENT_SETTINGS, &dm)) {
        dm.dmDisplayFrequency = static_cast<DWORD>(hz);
        dm.dmFields = DM_DISPLAYFREQUENCY;
        if (ChangeDisplaySettingsW(&dm, CDS_TEST) == DISP_CHANGE_SUCCESSFUL) {
            ok = (ChangeDisplaySettingsW(&dm, CDS_UPDATEREGISTRY) == DISP_CHANGE_SUCCESSFUL);
        }
    }
#elif defined(Q_OS_LINUX)
    QProcess proc;
    proc.start(QStringLiteral("xrandr"), {QStringLiteral("--rate"), QString::number(hz)});
    ok = proc.waitForFinished(1500) && proc.exitCode() == 0;
#endif

    if (ok) {
        m_currentRefreshRate = hz;
        emit refreshChanged();
    } else {
        emit toastRequested(QStringLiteral("切换刷新率 %1 Hz 失败").arg(hz), true);
        refreshDisplayInfo();
    }
}

void DisplayController::setAutoRefreshSwitch(bool enabled, bool currentAcOnline)
{
    m_autoRefreshSwitch = enabled;
    m_lastKnownAcOnline = currentAcOnline;
    m_hasPowerState = true;
    QSettings s;
    s.setValue(QStringLiteral("display/autoRefreshSwitch"), enabled);
    emit refreshChanged();

    if (enabled) {
        applyAutoRefreshForPower(currentAcOnline);
    }
}

void DisplayController::handlePowerStateChanged(bool acOnline)
{
    const bool changed = !m_hasPowerState || (acOnline != m_lastKnownAcOnline);
    m_lastKnownAcOnline = acOnline;
    m_hasPowerState = true;
    if (m_autoRefreshSwitch && changed) {
        applyAutoRefreshForPower(acOnline);
    }
}

void DisplayController::applyAutoRefreshForPower(bool acOnline)
{
    if (m_refreshRates.size() < 2) {
        return;
    }
    int target = m_currentRefreshRate;
    if (!acOnline) {
        // Battery: lowest refresh rate >= 59 Hz (matching official Page3ViewModel)
        int low = 1000;
        for (const QVariant &v : m_refreshRates) {
            const int r = v.toInt();
            if (r > 58 && r < low) {
                low = r;
            }
        }
        if (low < 1000) {
            target = low;
        }
    } else {
        // AC: highest available refresh rate
        int high = 0;
        for (const QVariant &v : m_refreshRates) {
            high = std::max(high, v.toInt());
        }
        if (high > 0) {
            target = high;
        }
    }
    if (target > 0 && target != m_currentRefreshRate) {
        setRefreshRate(target);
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
    p.brightness = std::clamp(brightness, 10, 100);
    p.temperature = std::clamp(temperature, 3000, 10000);
    p.saturation = std::clamp(saturation, 0.0, 2.0);
    p.contrast = std::clamp(contrast, 0.5, 1.5);
    p.gamma = std::clamp(gamma, 0.5, 2.0);
    p.red = std::clamp(red, 50, 200);
    p.green = std::clamp(green, 50, 200);
    p.blue = std::clamp(blue, 50, 200);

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
    emit toastRequested(QStringLiteral("已恢复默认显示色彩"), false);
}

void DisplayController::queryIccProfiles()
{
    QStringList nextNames;
    QStringList nextPaths;
    QString nextActiveName;
    bool nextCalibrationActive = false;

#ifdef Q_OS_WINDOWS
    const QString devName = primaryDisplayDeviceName();
    const QString devKey = primaryMonitorDeviceKey(devName);
    const std::wstring devW = devName.toStdWString();
    QStringList foundPaths;

    // Prefer WCS per-user default profile (matches Windows Settings & applyIccProfileByIndex),
    // falling back to system-wide WCS and legacy GDI GetICMProfileW.
    if (!devKey.isEmpty()) {
        const std::wstring keyW = devKey.toStdWString();
        auto tryWcsScope = [&](WCS_PROFILE_MANAGEMENT_SCOPE scope) -> QString {
            DWORD bytes = 0;
            if (WcsGetDefaultColorProfileSize(scope, keyW.c_str(), CPT_ICC, CPST_NONE, 0, &bytes)
                && bytes >= sizeof(wchar_t)) {
                std::vector<wchar_t> wbuf(bytes / sizeof(wchar_t) + 1, 0);
                if (WcsGetDefaultColorProfile(scope, keyW.c_str(), CPT_ICC, CPST_NONE, 0, bytes, wbuf.data())) {
                    return QString::fromWCharArray(wbuf.data());
                }
            }
            return {};
        };
        QString wcsName = tryWcsScope(WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER);
        if (wcsName.isEmpty()) {
            wcsName = tryWcsScope(WCS_PROFILE_MANAGEMENT_SCOPE_SYSTEM_WIDE);
        }
        if (!wcsName.isEmpty()) {
            nextActiveName = QFileInfo(wcsName).fileName();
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
            const QString curPath = QString::fromWCharArray(curBuf.data());
            if (nextActiveName.isEmpty()) {
                nextActiveName = QFileInfo(curPath).fileName();
            }
            foundPaths.append(curPath);
        }
        EnumICMProfilesW(hdc, enumIcmCallback, reinterpret_cast<LPARAM>(&foundPaths));
        DeleteDC(hdc);
    }

    // Also include installed ICC/ICM files in Windows color spool directory so users can pick factory calibration profiles.
    const QDir colorDir(QStringLiteral("C:/Windows/System32/spool/drivers/color"));
    if (colorDir.exists()) {
        const auto files = colorDir.entryInfoList(
            {QStringLiteral("*.icm"), QStringLiteral("*.icc")}, QDir::Files, QDir::Name);
        for (const QFileInfo &fi : files) {
            const QString abs = QDir::toNativeSeparators(fi.absoluteFilePath());
            if (!foundPaths.contains(abs, Qt::CaseInsensitive)) {
                foundPaths.append(abs);
            }
        }
    }

    for (const QString &p : foundPaths) {
        const QString fname = QFileInfo(p).fileName();
        if (!nextNames.contains(fname, Qt::CaseInsensitive)) {
            nextNames.append(fname);
            nextPaths.append(p);
        }
    }
    nextCalibrationActive = !nextActiveName.isEmpty()
                         && nextActiveName.compare(QLatin1String("sRGB Color Space Profile.icm"), Qt::CaseInsensitive) != 0;
#endif

    const bool changed = (m_iccNames != nextNames)
                      || (m_iccPaths != nextPaths)
                      || (m_activeIccName != nextActiveName)
                      || (m_calibrationActive != nextCalibrationActive);
    m_iccNames = nextNames;
    m_iccPaths = nextPaths;
    m_activeIccName = nextActiveName;
    m_calibrationActive = nextCalibrationActive;
    if (changed) {
        emit iccChanged();
    }
}

void DisplayController::applyStandardCalibration()
{
    bool ok = false;
#ifdef Q_OS_WINDOWS
    const QString srgbPath = QStringLiteral("C:\\Windows\\System32\\spool\\drivers\\color\\sRGB Color Space Profile.icm");
    const QString devName = primaryDisplayDeviceName();
    const QString devKey = primaryMonitorDeviceKey(devName);
    if (!devKey.isEmpty()) {
        const std::wstring keyW = devKey.toStdWString();
        const std::wstring nameW = L"sRGB Color Space Profile.icm";
        WcsAssociateColorProfileWithDevice(WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER, nameW.c_str(), keyW.c_str());
        WcsSetDefaultColorProfile(WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER, keyW.c_str(),
                                  CPT_ICC, CPST_NONE, 0, nameW.c_str());
    }
    HDC hdc = CreateDCW(L"DISPLAY", devName.toStdWString().c_str(), nullptr, nullptr);
    if (hdc) {
        ok = SetICMProfileW(hdc, const_cast<LPWSTR>(srgbPath.toStdWString().c_str())) != FALSE;
        DeleteDC(hdc);
    }
    if (!m_colorEnhanceEnabled) {
        win32WriteGammaRamp(buildIdentityRamp());
    }
#endif
    queryIccProfiles();
    m_calibrationActive = false;
    emit iccChanged();
    emit toastRequested(ok ? QStringLiteral("已切换至标准 sRGB 色彩模式")
                           : QStringLiteral("已重置默认色彩曲线"),
                        false);
}

void DisplayController::applyIccProfileByIndex(int index)
{
    if (index < 0 || index >= m_iccPaths.size()) {
        emit toastRequested(QStringLiteral("未找到可应用的 ICC 校色配置文件"), true);
        return;
    }
    const QString path = m_iccPaths.at(index);
    const QString fileName = m_iccNames.at(index);
    bool ok = false;
#ifdef Q_OS_WINDOWS
    const QString devName = primaryDisplayDeviceName();
    const QString devKey = primaryMonitorDeviceKey(devName);
    if (!devKey.isEmpty()) {
        const std::wstring keyW = devKey.toStdWString();
        const std::wstring nameW = fileName.toStdWString();
        WcsAssociateColorProfileWithDevice(WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER, nameW.c_str(), keyW.c_str());
        if (WcsSetDefaultColorProfile(WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER, keyW.c_str(),
                                      CPT_ICC, CPST_NONE, 0, nameW.c_str())) {
            ok = true;
        }
    }
    HDC hdc = CreateDCW(L"DISPLAY", devName.toStdWString().c_str(), nullptr, nullptr);
    if (hdc) {
        if (SetICMProfileW(hdc, const_cast<LPWSTR>(path.toStdWString().c_str()))) {
            ok = true;
        }
        DeleteDC(hdc);
    }
#endif
    m_activeIccName = fileName;
    m_calibrationActive = fileName.compare(QLatin1String("sRGB Color Space Profile.icm"), Qt::CaseInsensitive) != 0;
    emit iccChanged();
    emit toastRequested(ok ? QStringLiteral("已应用色彩配置文件：%1").arg(fileName)
                           : QStringLiteral("应用色彩配置文件失败：%1").arg(fileName),
                        !ok);
}
