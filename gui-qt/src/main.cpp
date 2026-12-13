#include <QAction>
#include <QApplication>
#include <QFont>
#include <QIcon>
#include <QMenu>
#include <QPainter>
#include <QPixmap>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickItem>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QSGRendererInterface>
#include <QSystemTrayIcon>
#include <QTimer>
#include <QUrl>

#include "backendbridge.h"

static QIcon createAppIcon()
{
    QPixmap pm(64, 64);
    pm.fill(Qt::transparent);
    QPainter p(&pm);
    p.setRenderHint(QPainter::Antialiasing, true);

    p.setPen(Qt::NoPen);
    p.setBrush(QColor("#2979FF"));
    p.drawRoundedRect(6, 6, 52, 52, 16, 16);

    // Minimalist geometric "X" mark for 16X
    QPen pen(Qt::white, 6.0, Qt::SolidLine, Qt::RoundCap);
    p.setPen(pen);
    p.drawLine(QPointF(21, 21), QPointF(43, 43));
    p.drawLine(QPointF(43, 21), QPointF(21, 43));
    return QIcon(pm);
}

int main(int argc, char *argv[])
{
#ifdef Q_OS_WINDOWS
    // Default to Qt Quick Software renderer on Windows unless explicitly overridden.
    // Avoids loading nvgpucomp64.dll/nvwgf2umx.dll (~73 MB Private RAM, 12 GPU threads, VRAM)
    // and ensures the control center never wakes a sleeping dGPU in Hybrid mode.
    if (qEnvironmentVariableIsEmpty("QT_QUICK_BACKEND")
        && qEnvironmentVariableIsEmpty("QSG_RHI_BACKEND")) {
        QQuickWindow::setGraphicsApi(QSGRendererInterface::Software);
    }
#endif

    QApplication app(argc, argv);
    app.setApplicationName("YiLong 16X Control Center");
    app.setOrganizationName("YiLong16X");
    const QIcon appIcon = createAppIcon();
    app.setWindowIcon(appIcon);

#ifdef Q_OS_WINDOWS
    app.setFont(QFont("Microsoft YaHei UI", 10));
#elif defined(Q_OS_LINUX)
    app.setDesktopFileName("yl16x-control-center");
#endif

    QString screenshotPath;
    int initialPage = 0;
    QString initialSeed;
    bool hasThemeOverride = false;
    bool initialLight = false;
    bool testDialog = false;
    bool testSplash = false;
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
        } else if (args.at(i) == "--open-mux-dialog") {
            testDialog = true;
        } else if (args.at(i) == "--test-splash") {
            testSplash = true;
        }
    }

    QQuickStyle::setStyle("Basic");

    BackendBridge backend;
    QQmlApplicationEngine engine;
    engine.addImportPath("qrc:/qt/qml");
    engine.rootContext()->setContextProperty("Backend", &backend);
    engine.rootContext()->setContextProperty("InitialPage", initialPage);
    engine.rootContext()->setContextProperty("InitialSeed", initialSeed);
    engine.rootContext()->setContextProperty("HasThemeOverride", hasThemeOverride);
    engine.rootContext()->setContextProperty("InitialLight", initialLight);
    engine.rootContext()->setContextProperty("IsScreenshotMode", !screenshotPath.isEmpty());
    engine.rootContext()->setContextProperty("TestOpenMuxDialog", testDialog);
    engine.rootContext()->setContextProperty("TestSplash", testSplash);
    engine.loadFromModule("YiLong16X", "Main");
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

    // Native System Tray for instant mode switching & low-overhead background operation
    QSystemTrayIcon *tray = nullptr;
    if (screenshotPath.isEmpty() && QSystemTrayIcon::isSystemTrayAvailable() && window) {
        tray = new QSystemTrayIcon(appIcon, &app);
        tray->setToolTip("翼龙 16X 控制中心");

        auto *menu = new QMenu();
        QAction *showAct = menu->addAction("显示主界面");
        menu->addSeparator();
        QAction *quietAct = menu->addAction("静音模式");
        QAction *balAct = menu->addAction("均衡模式");
        QAction *perfAct = menu->addAction("狂暴模式");
        QAction *custAct = menu->addAction("自定义模式");
        menu->addSeparator();
        QAction *coolAct = menu->addAction("切换一键强冷");
        menu->addSeparator();
        QAction *quitAct = menu->addAction("退出控制中心");

        QObject::connect(showAct, &QAction::triggered, window, [window]() {
            window->show();
            window->raise();
            window->requestActivate();
        });
        QObject::connect(quietAct, &QAction::triggered, &backend, [&]() { backend.setPerformanceMode("quiet"); });
        QObject::connect(balAct, &QAction::triggered, &backend, [&]() { backend.setPerformanceMode("balanced"); });
        QObject::connect(perfAct, &QAction::triggered, &backend, [&]() { backend.setPerformanceMode("performance"); });
        QObject::connect(custAct, &QAction::triggered, &backend, [&]() { backend.setPerformanceMode("custom"); });
        QObject::connect(coolAct, &QAction::triggered, &backend, [&]() { backend.setQuickCool(!backend.quickCool()); });
        QObject::connect(quitAct, &QAction::triggered, &app, &QCoreApplication::quit);

        QObject::connect(tray, &QSystemTrayIcon::activated, window, [window](QSystemTrayIcon::ActivationReason reason) {
            if (reason == QSystemTrayIcon::Trigger || reason == QSystemTrayIcon::DoubleClick) {
                if (window->isVisible()) {
                    window->hide();
                } else {
                    window->show();
                    window->raise();
                    window->requestActivate();
                }
            }
        });

        tray->setContextMenu(menu);
        tray->show();
    }

    if (!testSplash) {
        backend.refresh();
    }

    if (!screenshotPath.isEmpty() && window) {
        if (testSplash) {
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
