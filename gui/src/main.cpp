#include <QAbstractNativeEventFilter>
#include <QDir>
#include <QFont>
#include <QGuiApplication>
#include <QIcon>
#include <QImage>
#include <QLibrary>
#include <QLocalServer>
#include <QLocalSocket>
#include <QLockFile>
#include <QMetaObject>
#include <QPainter>
#include <QPixmap>
#include <QPixmapCache>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickItem>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QSGRendererInterface>
#include <QScreen>
#include <QSessionManager>
#include <QTimer>
#include <QUrl>
#include <cstdint>
#include <functional>
#include <memory>

#ifdef Q_OS_WINDOWS
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#endif

#include "backendbridge.h"
#include "displaycontroller.h"

class MemoryManager : public QObject
{
    Q_OBJECT
public:
    explicit MemoryManager(QQmlApplicationEngine *engine, QObject *parent = nullptr)
        : QObject(parent)
        , m_engine(engine)
    {}

    Q_INVOKABLE void trim(bool aggressive = false)
    {
        QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
        if (m_engine) {
            m_engine->collectGarbage();
            QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
            m_engine->trimComponentCache();
        }
        if (aggressive) {
            QPixmapCache::clear();
#ifdef Q_OS_WINDOWS
            HeapCompact(GetProcessHeap(), 0);
            SetProcessWorkingSetSizeEx(
                GetCurrentProcess(),
                static_cast<SIZE_T>(-1),
                static_cast<SIZE_T>(-1),
                0);
#endif
        }
    }

private:
    QQmlApplicationEngine *m_engine = nullptr;
};

#ifdef Q_OS_WINDOWS
// Hidden top-level Win32 tool window (WS_POPUP, never shown, NOT HWND_MESSAGE)
// so HWND_BROADCAST messages (WM_DISPLAYCHANGE, WM_POWERBROADCAST, WM_DEVICECHANGE,
// WM_QUERYENDSESSION/WM_ENDSESSION) arrive even when started with --tray before the
// QQuickWindow ever creates its native HWND.
class Win32BroadcastWindow
{
public:
    std::function<void()> onDeviceChange;
    std::function<void()> onDisplayChange;
    std::function<void()> onPowerChange;
    std::function<void()> onPowerResume;

    Win32BroadcastWindow() = default;
    ~Win32BroadcastWindow() { destroy(); }

    Win32BroadcastWindow(const Win32BroadcastWindow &) = delete;
    Win32BroadcastWindow &operator=(const Win32BroadcastWindow &) = delete;

    bool create()
    {
        if (m_hwnd) return true;
        HINSTANCE inst = GetModuleHandleW(nullptr);
        constexpr wchar_t kClassName[] = L"XPteraBroadcastWindow";
        WNDCLASSW wc{};
        wc.lpfnWndProc = &Win32BroadcastWindow::wndProc;
        wc.hInstance = inst;
        wc.lpszClassName = kClassName;
        RegisterClassW(&wc);

        m_hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            kClassName,
            L"",
            WS_POPUP,
            0, 0, 0, 0,
            nullptr,
            nullptr,
            inst,
            this);
        return m_hwnd != nullptr;
    }

    void destroy()
    {
        if (m_hwnd) {
            DestroyWindow(m_hwnd);
            m_hwnd = nullptr;
        }
    }

private:
    static LRESULT CALLBACK wndProc(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam)
    {
        auto *self = reinterpret_cast<Win32BroadcastWindow *>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
        if (msg == WM_NCCREATE) {
            auto *cs = reinterpret_cast<CREATESTRUCTW *>(lParam);
            self = static_cast<Win32BroadcastWindow *>(cs->lpCreateParams);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
        }
        if (self) {
            if (msg == WM_QUERYENDSESSION) {
                return 1;
            }
            if (msg == WM_ENDSESSION && wParam != 0) {
                QCoreApplication::quit();
                return 0;
            }
            constexpr UINT kWmDeviceChange = 0x0219;
            constexpr WPARAM kDbtDevnodesChanged = 0x0007;
            constexpr UINT kWmDisplayChange = 0x007E;
            constexpr UINT kWmPowerBroadcast = 0x0218;
            constexpr WPARAM kPbtApmResumeSuspend = 0x0007;
            constexpr WPARAM kPbtApmPowerStatusChange = 0x000A;
            constexpr WPARAM kPbtApmResumeAutomatic = 0x0012;

            if (msg == kWmDeviceChange && wParam == kDbtDevnodesChanged) {
                if (self->onDeviceChange) self->onDeviceChange();
            } else if (msg == kWmDisplayChange) {
                if (self->onDisplayChange) self->onDisplayChange();
            } else if (msg == kWmPowerBroadcast) {
                if (wParam == kPbtApmPowerStatusChange) {
                    if (self->onPowerChange) self->onPowerChange();
                } else if (wParam == kPbtApmResumeSuspend
                           || wParam == kPbtApmResumeAutomatic) {
                    if (self->onPowerResume) self->onPowerResume();
                }
            }
        }
        return DefWindowProcW(hwnd, msg, wParam, lParam);
    }

    HWND m_hwnd = nullptr;
};

// Native Win32 event filter (zero extra threads, zero polling) for Qt windows:
class WindowsSessionCloseFilter : public QAbstractNativeEventFilter
{
public:
    bool nativeEventFilter(const QByteArray &eventType, void *message, qintptr *result) override
    {
        if (eventType == "windows_generic_MSG" || eventType == "windows_dispatcher_MSG") {
            auto *msg = static_cast<MSG *>(message);
            if (msg->message == WM_QUERYENDSESSION) {
                if (result) *result = 1;
                return true;
            }
            if (msg->message == WM_ENDSESSION && msg->wParam != 0) {
                QCoreApplication::quit();
                if (result) *result = 0;
                return true;
            }
        }
        return false;
    }
};
#endif

namespace {

void activateMainWindow(QQuickWindow *window)
{
    if (!window) {
        return;
    }
    if (window->windowStates() & Qt::WindowMinimized) {
        window->setWindowStates(window->windowStates() & ~Qt::WindowMinimized);
    }
    window->show();
    window->raise();
    window->requestActivate();
#ifdef Q_OS_WINDOWS
    if (auto hwnd = reinterpret_cast<HWND>(window->winId())) {
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
#endif
}

QString singleInstanceKey()
{
    QString user = qEnvironmentVariable("USERNAME");
    if (user.isEmpty()) {
        user = qEnvironmentVariable("USER");
    }
    QString clean;
    for (QChar ch : user) {
        if (ch.isLetterOrNumber() || ch == '_' || ch == '-') {
            clean.append(ch);
        }
    }
    if (clean.isEmpty()) {
        clean = QStringLiteral("default");
    }
    return QStringLiteral("xptera_single_instance_") + clean;
}

using TrayCallback = void (*)(int32_t action, void *userData);
using FnTrayCreate = void *(*)(const uint8_t *rgba, uint32_t w, uint32_t h, TrayCallback cb, void *userData);
using FnTraySetState = void (*)(void *handle, uint8_t modeCode, bool quickCool, bool acOnline);
using FnTrayDestroy = void (*)(void *handle);

static uint8_t modeCodeFromName(const QString &mode)
{
    if (mode == QLatin1String("Quiet")) return 0;
    if (mode == QLatin1String("Balanced")) return 1;
    if (mode == QLatin1String("Performance")) return 2;
    if (mode == QLatin1String("Custom")) return 3;
    if (mode == QLatin1String("QuietBattery")) return 4;
    if (mode == QLatin1String("BalancedBattery")) return 5;
    return 0xFF;
}

struct NativeTrayBridge {
    QLibrary lib;
    FnTraySetState setStateFn = nullptr;
    FnTrayDestroy destroyFn = nullptr;
    void *handle = nullptr;
    QQuickWindow *window = nullptr;
    BackendBridge *backend = nullptr;
    QGuiApplication *app = nullptr;

    void syncState() const
    {
        if (handle && setStateFn && backend) {
            setStateFn(handle, modeCodeFromName(backend->mode()), backend->quickCool(), backend->chargeMode());
        }
    }

    static void onTrayAction(int32_t action, void *userData)
    {
        auto *self = static_cast<NativeTrayBridge *>(userData);
        if (!self || !self->app) {
            return;
        }
        QMetaObject::invokeMethod(
            self->app,
            [self, action]() {
                switch (action) {
                case 0: // toggle show/hide
                    if (self->window) {
                        const bool minimized = (self->window->windowStates() & Qt::WindowMinimized) != 0;
                        if (self->window->isVisible() && !minimized) {
                            self->window->hide();
                        } else {
                            activateMainWindow(self->window);
                        }
                    }
                    break;
                case 1: // show
                    activateMainWindow(self->window);
                    break;
                case 2:
                    if (self->backend) self->backend->setPerformanceMode(QStringLiteral("quiet"));
                    self->syncState();
                    break;
                case 3:
                    if (self->backend) self->backend->setPerformanceMode(QStringLiteral("balanced"));
                    self->syncState();
                    break;
                case 4:
                    if (self->backend) self->backend->setPerformanceMode(QStringLiteral("performance"));
                    self->syncState();
                    break;
                case 5:
                    if (self->backend) self->backend->setPerformanceMode(QStringLiteral("custom"));
                    self->syncState();
                    break;
                case 6:
                    if (self->backend) self->backend->setQuickCool(!self->backend->quickCool());
                    self->syncState();
                    break;
                case 7:
                    QCoreApplication::quit();
                    break;
                default:
                    break;
                }
            },
            Qt::QueuedConnection);
    }

    bool init(const QIcon &icon, QQuickWindow *win, BackendBridge *be, QGuiApplication *guiApp)
    {
        window = win;
        backend = be;
        app = guiApp;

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
        for (const QString &path : candidates) {
            lib.setFileName(path);
            if (lib.load()) {
                break;
            }
        }
        if (!lib.isLoaded()) {
            return false;
        }

        auto createFn = reinterpret_cast<FnTrayCreate>(lib.resolve("xptera_tray_create"));
        setStateFn = reinterpret_cast<FnTraySetState>(lib.resolve("xptera_tray_set_state"));
        destroyFn = reinterpret_cast<FnTrayDestroy>(lib.resolve("xptera_tray_destroy"));
        if (!createFn || !destroyFn) {
            return false;
        }

        const QImage img = icon.pixmap(32, 32).toImage().convertToFormat(QImage::Format_RGBA8888);
        if (img.isNull()) {
            return false;
        }
        handle = createFn(img.constBits(), static_cast<uint32_t>(img.width()),
                          static_cast<uint32_t>(img.height()), &NativeTrayBridge::onTrayAction, this);
        if (handle) {
            syncState();
        }
        return handle != nullptr;
    }

    ~NativeTrayBridge()
    {
        if (handle && destroyFn) {
            destroyFn(handle);
            handle = nullptr;
        }
    }
};

} // namespace

static QIcon createAppIcon()
{
    QIcon icon;
    for (const int sz : {16, 24, 32, 48, 64, 128}) {
        QPixmap pm(sz, sz);
        pm.fill(Qt::transparent);
        QPainter p(&pm);
        p.setRenderHint(QPainter::Antialiasing, true);

        const qreal s = sz / 64.0;
        p.setPen(Qt::NoPen);
        p.setBrush(QColor("#2979FF"));
        p.drawRoundedRect(QRectF(6 * s, 6 * s, 52 * s, 52 * s), 16 * s, 16 * s);

        // Minimalist geometric "X" mark for 16X
        QPen pen(Qt::white, 6.0 * s, Qt::SolidLine, Qt::RoundCap);
        p.setPen(pen);
        p.drawLine(QPointF(21 * s, 21 * s), QPointF(43 * s, 43 * s));
        p.drawLine(QPointF(43 * s, 21 * s), QPointF(21 * s, 43 * s));
        icon.addPixmap(pm);
    }
    return icon;
}

#include <cstring>
#include <string>

int main(int argc, char *argv[])
{
#ifdef Q_OS_WINDOWS
    // Fast headless elevated helper mode for device-level camera enable/disable
    // (invoked on-demand via ShellExecuteExW("runas") without starting Qt GUI or single-instance IPC).
    if (argc >= 3 && std::strcmp(argv[1], "--set-camera") == 0) {
        const bool enable = (std::strcmp(argv[2], "on") == 0 || std::strcmp(argv[2], "1") == 0);
        wchar_t exePath[1024]{};
        const DWORD len = GetModuleFileNameW(nullptr, exePath, 1024);
        std::wstring dllPath = L"xptera_ffi.dll";
        if (len > 0 && len < 1024) {
            std::wstring full(exePath, len);
            const size_t slash = full.find_last_of(L"\\/");
            if (slash != std::wstring::npos) {
                dllPath = full.substr(0, slash + 1) + L"xptera_ffi.dll";
            }
        }
        HMODULE mod = LoadLibraryW(dllPath.c_str());
        if (!mod) {
            mod = LoadLibraryW(L"xptera_ffi.dll");
        }
        if (!mod) {
            return 2;
        }
        using FnSetCameraDirect = int32_t (*)(bool);
        auto fn = reinterpret_cast<FnSetCameraDirect>(GetProcAddress(mod, "xptera_set_camera_direct"));
        const int32_t rc = fn ? fn(enable) : -1;
        FreeLibrary(mod);
        return rc == 0 ? 0 : 1;
    }

    // Default to Qt Quick Software renderer on Windows unless explicitly overridden.
    // Avoids loading nvgpucomp64.dll/nvwgf2umx.dll (~73 MB Private RAM, 12 GPU threads, VRAM)
    // and ensures the control center never wakes a sleeping dGPU in Hybrid mode.
    if (qEnvironmentVariableIsEmpty("QT_QUICK_BACKEND")
        && qEnvironmentVariableIsEmpty("QSG_RHI_BACKEND")) {
        QQuickWindow::setGraphicsApi(QSGRendererInterface::Software);
    }
#endif

    QGuiApplication app(argc, argv);
    app.setApplicationName("X-Ptera");
    app.setOrganizationName("XPtera");
    const QIcon appIcon = createAppIcon();
    app.setWindowIcon(appIcon);

#ifdef Q_OS_WINDOWS
    WindowsSessionCloseFilter sessionCloseFilter;
    app.installNativeEventFilter(&sessionCloseFilter);
#endif
    QObject::connect(&app, &QGuiApplication::commitDataRequest, &app, [](QSessionManager &) {
        QCoreApplication::quit();
    });

#ifdef Q_OS_WINDOWS
    app.setFont(QFont("Microsoft YaHei UI", 10));
#elif defined(Q_OS_LINUX)
    app.setDesktopFileName("x-ptera");
#endif

    QString screenshotPath;
    int initialPage = 0;
    QString initialSeed;
    bool hasThemeOverride = false;
    bool initialLight = false;
    bool testDialog = false;
    bool testSplash = false;
    bool startInTray = false;
    QString testOsdMode;
    const QStringList args = app.arguments();
    for (int i = 1; i < args.size(); ++i) {
        if (args.at(i) == "--screenshot" && i + 1 < args.size()) {
            screenshotPath = args.at(++i);
        } else if (args.at(i) == "--page" && i + 1 < args.size()) {
            initialPage = args.at(++i).toInt();
        } else if (args.at(i) == "--seed" && i + 1 < args.size()) {
            initialSeed = args.at(++i);
        } else if (args.at(i) == "--light") {
            hasThemeOverride = true;
            initialLight = true;
        } else if (args.at(i) == "--dark") {
            hasThemeOverride = true;
            initialLight = false;
        } else if (args.at(i) == "--tray" || args.at(i) == "--minimized" || args.at(i) == "--background") {
            startInTray = true;
        } else if (args.at(i) == "--open-mux-dialog") {
            testDialog = true;
        } else if (args.at(i) == "--test-splash") {
            testSplash = true;
        } else if (args.at(i) == "--test-osd" && i + 1 < args.size()) {
            testOsdMode = args.at(++i);
        }
    }
    if (!screenshotPath.isEmpty()) {
        startInTray = false;
    }

    QQuickStyle::setStyle("Basic");

    // Cross-platform single-instance guard (QLockFile + QLocalServer/QLocalSocket).
    // Skipped in --screenshot verification mode so automated captures don't collide with a live session.
    const QString instanceKey = singleInstanceKey();
    std::unique_ptr<QLockFile> instanceLock;
    std::unique_ptr<QLocalServer> instanceServer;
    if (screenshotPath.isEmpty()) {
        instanceLock = std::make_unique<QLockFile>(QDir::tempPath() + "/" + instanceKey + ".lock");
        instanceLock->setStaleLockTime(0);
        if (!instanceLock->tryLock(50)) {
            if (!startInTray) {
#ifdef Q_OS_WINDOWS
                AllowSetForegroundWindow(ASFW_ANY);
#endif
                for (int attempt = 0; attempt < 5; ++attempt) {
                    QLocalSocket sock;
                    sock.connectToServer(instanceKey, QIODevice::WriteOnly);
                    if (sock.waitForConnected(200)) {
                        sock.write("SHOW\n");
                        sock.flush();
                        sock.waitForBytesWritten(300);
                        sock.disconnectFromServer();
                        break;
                    }
                    QThread::msleep(100);
                }
            }
            return 0;
        }
        instanceServer = std::make_unique<QLocalServer>();
        instanceServer->setSocketOptions(QLocalServer::UserAccessOption);
        QLocalServer::removeServer(instanceKey);
        instanceServer->listen(instanceKey);
    }

    BackendBridge backend;
    DisplayController display(screenshotPath.isEmpty());
    QObject::connect(&backend, &BackendBridge::powerStateChanged, &display, [&backend, &display, allowApply = screenshotPath.isEmpty()]() {
        if (allowApply) {
            display.handlePowerStateChanged(backend.acOnline());
        }
    });
    QObject::connect(&display, &DisplayController::toastRequested, &backend, &BackendBridge::toastRequested);

    QQmlApplicationEngine engine;
    MemoryManager memoryManager(&engine);
    engine.addImportPath("qrc:/qt/qml");
    engine.rootContext()->setContextProperty("Backend", &backend);
    engine.rootContext()->setContextProperty("Display", &display);
    engine.rootContext()->setContextProperty("AppMemory", &memoryManager);
    engine.rootContext()->setContextProperty("InitialPage", initialPage);
    engine.rootContext()->setContextProperty("InitialSeed", initialSeed);
    engine.rootContext()->setContextProperty("HasThemeOverride", hasThemeOverride);
    engine.rootContext()->setContextProperty("InitialLight", initialLight);
    engine.rootContext()->setContextProperty("IsScreenshotMode", !screenshotPath.isEmpty());
    engine.rootContext()->setContextProperty(
        "IsWaylandSession",
        app.platformName().startsWith(QStringLiteral("wayland"), Qt::CaseInsensitive));
    engine.rootContext()->setContextProperty("StartInTray", startInTray);
    engine.rootContext()->setContextProperty("TestOpenMuxDialog", testDialog);
    engine.rootContext()->setContextProperty("TestSplash", testSplash);
    engine.rootContext()->setContextProperty("TestOsdMode", testOsdMode);
    engine.loadFromModule("XPtera", "Main");
    if (engine.rootObjects().isEmpty()) {
        return -1;
    }

    QObject *rootObject = engine.rootObjects().first();
    auto *window = qobject_cast<QQuickWindow *>(rootObject);
    if (!window) {
        if (auto *item = qobject_cast<QQuickItem *>(rootObject)) {
            window = item->window();
        }
    }
    if (window) {
        // Release scenegraph backing buffers when hidden to system tray
        window->setPersistentGraphics(false);
        window->setPersistentSceneGraph(false);
    }
    if (instanceServer && window) {
        QObject::connect(instanceServer.get(), &QLocalServer::newConnection, &app, [&instanceServer, window]() {
            while (QLocalSocket *client = instanceServer->nextPendingConnection()) {
                QObject::connect(client, &QLocalSocket::readyRead, client, [client, window]() {
                    client->readAll();
                    activateMainWindow(window);
                    client->disconnectFromServer();
                });
                QObject::connect(client, &QLocalSocket::disconnected, client, &QObject::deleteLater);
            }
        });
    }
    auto *osdWindow = rootObject->findChild<QQuickWindow *>("modeOsdWindow");
    if (osdWindow) {
        osdWindow->setPersistentGraphics(false);
        osdWindow->setPersistentSceneGraph(false);
    }

    // Cross-platform lightweight tray via Rust `tauri-apps/tray-icon` (Win32 + Linux ksni, zero Qt6Widgets)
    std::unique_ptr<NativeTrayBridge> tray;
    if (screenshotPath.isEmpty() && window) {
        tray = std::make_unique<NativeTrayBridge>();
        if (tray->init(appIcon, window, &backend, &app)) {
            app.setQuitOnLastWindowClosed(false);
            window->setProperty("trayAvailable", true);
            auto syncTray = [&tray]() {
                if (tray) tray->syncState();
            };
            QObject::connect(&backend, &BackendBridge::modeStateChanged, window, syncTray);
            QObject::connect(&backend, &BackendBridge::powerStateChanged, window, syncTray);
            QObject::connect(&backend, &BackendBridge::settingsChanged, window, syncTray);
        } else {
            tray.reset();
            if (startInTray) {
                window->show();
            }
        }
    }
    QObject::connect(&app, &QCoreApplication::aboutToQuit, &app, [&tray, &instanceServer]() {
        if (instanceServer) {
            instanceServer->close();
        }
        tray.reset();
    });

    QObject::connect(&backend, &BackendBridge::iccExternalChanged, &display,
                     &DisplayController::refreshDisplayInfo);
    QObject::connect(&backend, &BackendBridge::powerResumeDetected, &display, [&backend, &display]() {
        if (backend.ready()) {
            backend.refreshTelemetry(false);
        }
        display.onPowerResume();
    });

    // Cross-platform Qt QScreen::refreshRateChanged listener (Windows + Linux X11/Wayland)
    auto bindScreenSignals = [&display](QScreen *scr) {
        if (!scr) return;
        QObject::connect(scr, &QScreen::refreshRateChanged, &display,
                         &DisplayController::refreshDisplayInfo,
                         Qt::UniqueConnection);
    };
    bindScreenSignals(app.primaryScreen());
    QObject::connect(&app, &QGuiApplication::primaryScreenChanged, &display, bindScreenSignals);

#ifdef Q_OS_WINDOWS
    QTimer deviceChangeDebounce(&app);
    deviceChangeDebounce.setSingleShot(true);
    deviceChangeDebounce.setInterval(250);
    QObject::connect(&deviceChangeDebounce, &QTimer::timeout, &backend, &BackendBridge::refreshCameraToggle);

    QTimer displayChangeDebounce(&app);
    displayChangeDebounce.setSingleShot(true);
    displayChangeDebounce.setInterval(150);
    QObject::connect(&displayChangeDebounce, &QTimer::timeout, &display, &DisplayController::refreshDisplayInfo);

    QTimer powerChangeDebounce(&app);
    powerChangeDebounce.setSingleShot(true);
    powerChangeDebounce.setInterval(150);
    QObject::connect(&powerChangeDebounce, &QTimer::timeout, &backend, [&backend]() {
        if (backend.ready()) {
            backend.refreshTelemetry(false);
        }
    });

    QTimer powerResumeDebounce(&app);
    powerResumeDebounce.setSingleShot(true);
    powerResumeDebounce.setInterval(800);
    QObject::connect(&powerResumeDebounce, &QTimer::timeout, &backend, [&backend, &display]() {
        if (backend.ready()) {
            backend.refreshTelemetry(false);
        }
        display.onPowerResume();
    });

    Win32BroadcastWindow broadcastWindow;
    broadcastWindow.create();
    QObject::connect(&app, &QCoreApplication::aboutToQuit, &app, [&broadcastWindow]() {
        broadcastWindow.destroy();
    });

    broadcastWindow.onDeviceChange = [&deviceChangeDebounce]() {
        deviceChangeDebounce.start();
    };
    broadcastWindow.onDisplayChange = [&displayChangeDebounce]() {
        displayChangeDebounce.start();
    };
    broadcastWindow.onPowerChange = [&powerChangeDebounce]() {
        powerChangeDebounce.start();
    };
    broadcastWindow.onPowerResume = [&powerResumeDebounce]() {
        powerResumeDebounce.start();
    };
#endif

    if (!testSplash && testOsdMode.isEmpty()) {
        backend.refresh();
        backend.refreshDeviceToggles();
    }

    if (!screenshotPath.isEmpty() && window) {
        if (!testOsdMode.isEmpty()) {
            QTimer::singleShot(350, [rootObject, screenshotPath]() {
                if (auto *osd = rootObject->findChild<QQuickWindow *>("modeOsdWindow")) {
                    osd->grabWindow().save(screenshotPath);
                }
                QCoreApplication::exit(0);
            });
        } else if (testSplash) {
            QTimer::singleShot(420, [window, screenshotPath]() {
                window->grabWindow().save(screenshotPath);
                QCoreApplication::exit(0);
            });
        } else {
            bool captured = false;
            auto capture = [window, screenshotPath, &captured]() {
                if (captured) return;
                captured = true;
                QTimer::singleShot(450, [window, screenshotPath]() {
                    window->grabWindow().save(screenshotPath);
                    QCoreApplication::exit(0);
                });
            };
            QObject::connect(&backend, &BackendBridge::settingsChanged, window, [&backend, capture]() {
                if (backend.ready()) {
                    capture();
                }
            });
            QTimer::singleShot(4000, [window, screenshotPath]() {
                window->grabWindow().save(screenshotPath);
                QCoreApplication::exit(0);
            });
        }
    }

    return app.exec();
}

#include "main.moc"
