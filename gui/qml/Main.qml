import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import QtQuick.Shapes
import md3.Core
import "pages"

Controls.ApplicationWindow {
    id: root
    width: 1240
    height: 820
    minimumWidth: 1040
    minimumHeight: 700
    visible: !StartInTray
    title: "X-Ptera"
    flags: Qt.Window | Qt.FramelessWindowHint | Qt.WindowMinimizeButtonHint | Qt.WindowMaximizeButtonHint
    color: "transparent"

    property bool isMaximized: root.visibility === Window.Maximized
    property bool trayAvailable: false
    property int currentPage: InitialPage
    property int prevPage: InitialPage
    property int pageSlideDir: 1
    property string pendingMuxCode: ""
    property string pendingMuxLabel: ""
    property bool splashDismissed: (IsScreenshotMode || StartInTray) && !TestSplash
    readonly property bool showSplash: TestSplash || !splashDismissed

    readonly property var navItems: [
        { label: "主页总览", icon: "home" },
        { label: "性能调校", icon: "tune" },
        { label: "键盘灯效", icon: "lightbulb" },
        { label: "显示色彩", icon: "monitor" },
        { label: "设备系统", icon: "settings" }
    ]

    // Vivid Material You jewel-tone seed presets (paired with SchemeVibrant)
    readonly property var seedPresets: [
        { name: "赛博青", hex: "#00D4B4" },
        { name: "星云紫", hex: "#7C4DFF" },
        { name: "极光蓝", hex: "#2979FF" },
        { name: "樱霞粉", hex: "#FF2E7E" },
        { name: "烈焰橙", hex: "#FF6D00" },
        { name: "翡翠绿", hex: "#00E676" }
    ]

    Component.onCompleted: {
        if (IsScreenshotMode) {
            StyleManager.persistEnabled = false
        }
        if (HasThemeOverride) {
            StyleManager.isDarkTheme = !InitialLight
        }
        if (InitialSeed && InitialSeed.length > 0) {
            StyleManager.seedColor = InitialSeed
        }
        if (TestOpenMuxDialog) {
            pendingMuxCode = "hybrid"
            pendingMuxLabel = "混合输出"
            muxDialog.open()
        }
        if (TestOsdMode && TestOsdMode.length > 0) {
            if (TestOsdMode === "quickcool") {
                showModeOsd("quickCool", "Performance", true, true)
            } else if (TestOsdMode === "numlock-on") {
                showModeOsd("numLock", "", true, true)
            } else if (TestOsdMode === "numlock-off") {
                showModeOsd("numLock", "", false, true)
            } else if (TestOsdMode === "touchpad-on") {
                showModeOsd("touchPad", "", true, true)
            } else if (TestOsdMode === "touchpad-off") {
                showModeOsd("touchPad", "", false, true)
            } else {
                showModeOsd("mode", TestOsdMode, false, true)
            }
        }
    }

    function showModeOsd(kind, mode, quickCool, isPreview) {
        if (!modeOsdLoader.active) {
            modeOsdLoader.active = true
        }
        if (modeOsdLoader.item) {
            modeOsdLoader.item.showMode(kind, mode, quickCool, !!isPreview)
        }
    }

    property double lastWakePollMs: 0
    property double lastSilentSyncMs: 0

    // Event-driven architecture:
    // - Bluetooth (WinRT Radio::StateChanged / Linux rfkill), TouchPad (RegNotifyChangeKeyValue),
    //   Camera (WM_DEVICECHANGE), Display refresh rate (WM_DISPLAYCHANGE + QScreen::refreshRateChanged),
    //   ICC profile (RegNotifyChangeKeyValue), and AC/DC power (WM_POWERBROADCAST) are ALL driven
    //   by native OS events with zero polling!
    // - One-shot sync on window activation / page entry refreshes hardware EC/MCU registers that have
    //   no OS event (RGB backlight, Win/Fn lock, USB charge, etc.) and NumLock when OSD watcher is off.
    function syncOnFocusOrPage() {
        if (!Backend.ready || IsScreenshotMode) return
        var now = Date.now()
        if (now - root.lastWakePollMs >= 800) {
            root.lastWakePollMs = now
            Backend.refreshTelemetry(root.currentPage === 0)
        }
        if (root.currentPage === 4 && !Backend.osdEnabled) {
            Backend.refreshDeviceToggles()
        }
        if (root.currentPage !== 3 && now - root.lastSilentSyncMs >= 1500) {
            root.lastSilentSyncMs = now
            Backend.refreshSilent()
        }
    }

    // Continuous analog sensor timer (CPU/GPU temperature, fan RPM, wattage):
    // Only continuous telemetry uses a timer; pauses completely when hidden/minimized (0% background CPU).
    Timer {
        interval: !root.active ? 5000 : (root.currentPage === 0 ? 2000 : 4000)
        running: Backend.ready && root.visible && root.visibility !== Window.Minimized && !IsScreenshotMode
        repeat: true
        onTriggered: {
            root.lastWakePollMs = Date.now()
            Backend.refreshTelemetry(root.currentPage === 0)
        }
    }

    // Reclaim QML GC heap, component cache, and OS working set shortly after minimizing/hiding to tray
    Timer {
        id: backgroundTrimTimer
        interval: 1500
        repeat: false
        onTriggered: {
            if (!root.visible || root.visibility === Window.Minimized) {
                pageHost.evictInactivePages(true)
                AppMemory.trim(true)
            }
        }
    }

    // Top-right "X" button calls root.hide() directly (never triggers onClosing).
    // External WM_CLOSE (MSI Restart Manager, taskkill, Alt+F4, taskbar Close) triggers
    // onClosing and must exit cleanly so installers/shutdowns never hang!
    onClosing: function(close) {
        if (!IsScreenshotMode) {
            close.accepted = true
            Qt.quit()
        }
    }

    onVisibleChanged: {
        if (visible) {
            backgroundTrimTimer.stop()
            if (pageHost) pageHost.ensureCurrentPageLoaded()
            syncOnFocusOrPage()
        } else {
            backgroundTrimTimer.restart()
        }
    }
    onVisibilityChanged: function(visibility) {
        if (visible && visibility !== Window.Minimized) {
            backgroundTrimTimer.stop()
            if (pageHost) pageHost.ensureCurrentPageLoaded()
            syncOnFocusOrPage()
        } else if (visibility === Window.Minimized) {
            backgroundTrimTimer.restart()
        }
    }
    onActiveChanged: {
        if (active && visible && visibility !== Window.Minimized) {
            syncOnFocusOrPage()
        }
    }
    onCurrentPageChanged: {
        if (root.visible && root.visibility !== Window.Minimized) {
            syncOnFocusOrPage()
        }
    }

    Loader {
        id: modeOsdLoader
        active: false
        sourceComponent: Component {
            ModeOsdWindow {
                hostWindow: root
                onDismissed: modeOsdLoader.active = false
            }
        }
    }

    Connections {
        target: Backend
        function onToastRequested(text, isError) {
            if (!isError)
                return
            snackbar.isError = true
            snackbar.text = text
            snackbar.open()
        }
        function onModeOsdRequested(kind, mode, quickCool) {
            if (!IsScreenshotMode && Backend.osdEnabled) {
                root.showModeOsd(kind, mode, quickCool, false)
            }
        }
        function onSettingsChanged() {
            if (Backend.ready && !root.splashDismissed && !TestSplash && !splashExitAnim.running) {
                splashExitAnim.start()
            }
            if (Backend.ready && !root.visible && !IsScreenshotMode) {
                backgroundTrimTimer.restart()
            }
        }
    }

    // Outer frameless rounded window shell with smooth entrance & theme morph
    Rectangle {
        id: windowFrame
        anchors.fill: parent
        radius: root.isMaximized ? 0 : 18
        color: Theme.color.background
        clip: true
        opacity: (IsScreenshotMode || StartInTray) ? 1.0 : 0.0

        Behavior on color { ColorAnimation { duration: 180; easing.type: Easing.OutCubic } }

        Component.onCompleted: {
            if (!IsScreenshotMode && !StartInTray) {
                enterWinAnim.start()
            }
        }

        NumberAnimation {
            id: enterWinAnim
            target: windowFrame
            property: "opacity"
            to: 1.0
            duration: 180
            easing.type: Easing.OutQuint
        }

        RowLayout {
            id: mainWorkspace
            anchors.fill: parent
            spacing: 0
            opacity: root.showSplash ? 0.0 : 1.0

            // === Authentic MD3 Navigation Drawer (matches outer left rounded corners!) ===
            Rectangle {
                Layout.fillHeight: true
                Layout.preferredWidth: 226
                topLeftRadius: root.isMaximized ? 0 : 18
                bottomLeftRadius: root.isMaximized ? 0 : 18
                topRightRadius: 0
                bottomRightRadius: 0
                color: Theme.color.surfaceContainerLow
                Behavior on color { ColorAnimation { duration: 180; easing.type: Easing.OutCubic } }

                Rectangle {
                    anchors.top: parent.top
                    anchors.bottom: parent.bottom
                    anchors.right: parent.right
                    width: 1
                    color: Theme.color.outlineVariant
                }

                // Allow dragging window by sidebar top brand header too
                Item {
                    anchors.top: parent.top
                    anchors.left: parent.left
                    anchors.right: parent.right
                    height: 76
                    DragHandler {
                        target: null
                        onActiveChanged: if (active) root.startSystemMove()
                    }
                    TapHandler {
                        onDoubleTapped: root.isMaximized ? root.showNormal() : root.showMaximized()
                    }
                }

                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: 8

                    // Simplified minimalist MD3 brand header
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.topMargin: 6
                        Layout.bottomMargin: 12
                        Layout.leftMargin: 6
                        spacing: 10

                        Rectangle {
                            width: 34
                            height: 34
                            radius: 10
                            color: Theme.color.primary
                            Behavior on color { ColorAnimation { duration: 180; easing.type: Easing.OutCubic } }

                            // Crisp minimalist geometric "X" mark for 16X
                            Item {
                                anchors.centerIn: parent
                                width: 16
                                height: 16
                                Rectangle {
                                    anchors.centerIn: parent
                                    width: 18
                                    height: 3.2
                                    radius: 1.6
                                    rotation: 45
                                    antialiasing: true
                                    color: Theme.color.onPrimaryColor
                                }
                                Rectangle {
                                    anchors.centerIn: parent
                                    width: 18
                                    height: 3.2
                                    radius: 1.6
                                    rotation: -45
                                    antialiasing: true
                                    color: Theme.color.onPrimaryColor
                                }
                            }
                        }

                        ColumnLayout {
                            spacing: 0
                            Text {
                                text: "X-Ptera"
                                color: Theme.color.onSurfaceColor
                                font.pixelSize: 16
                                font.weight: Font.Bold
                            }
                            Text {
                                text: "翼龙 16X 控制中心"
                                color: Theme.color.onSurfaceVariantColor
                                font.pixelSize: 11
                            }
                        }
                    }

                    // 4 MD3 Navigation Items with Smooth Spring-Sliding Active Pill Indicator!
                    Item {
                        Layout.fillWidth: true
                        implicitHeight: root.navItems.length * 56 - 6

                        // Smoothly gliding Material You Active Pill
                        Rectangle {
                            id: activeNavPill
                            x: 0
                            width: parent.width
                            height: 50
                            radius: 25
                            y: root.currentPage * 56
                            color: Theme.color.primaryContainer

                            Behavior on y { NumberAnimation { duration: 220; easing.type: Easing.OutQuint } }
                            Behavior on color { ColorAnimation { duration: 180; easing.type: Easing.OutCubic } }
                        }

                        Column {
                            anchors.fill: parent
                            spacing: 6

                            Repeater {
                                model: root.navItems
                                delegate: Item {
                                    id: navItem
                                    width: parent.width
                                    height: 50
                                    readonly property bool active: root.currentPage === index
                                    scale: navRipple.pressed ? 0.975 : 1.0
                                    Behavior on scale { NumberAnimation { duration: 100; easing.type: Easing.OutCubic } }

                                    Rectangle {
                                        anchors.fill: parent
                                        radius: 25
                                        color: Theme.color.onSurfaceColor
                                        opacity: (!navItem.active && navRipple.containsMouse) ? 0.06 : 0.0
                                        Behavior on opacity { NumberAnimation { duration: 140 } }
                                    }

                                    Ripple {
                                        id: navRipple
                                        anchors.fill: parent
                                        clipRadius: 25
                                        rippleColor: Theme.color.primary
                                        onClicked: root.currentPage = index
                                    }

                                    RowLayout {
                                        anchors.fill: parent
                                        anchors.leftMargin: 18
                                        anchors.rightMargin: 14
                                        spacing: 14

                                        Text {
                                            text: modelData.icon
                                            font.family: Theme.iconFont.name
                                            font.pixelSize: 21
                                            color: navItem.active ? Theme.color.onPrimaryContainerColor : Theme.color.onSurfaceVariantColor
                                            scale: navItem.active ? 1.08 : 1.0
                                            Behavior on color { ColorAnimation { duration: 200 } }
                                            Behavior on scale { NumberAnimation { duration: 220; easing.type: Easing.OutBack } }
                                        }

                                        Text {
                                            text: modelData.label
                                            color: navItem.active ? Theme.color.onPrimaryContainerColor : Theme.color.onSurfaceVariantColor
                                            font.pixelSize: 14
                                            font.weight: navItem.active ? Font.Bold : Font.Medium
                                            Layout.fillWidth: true
                                            Behavior on color { ColorAnimation { duration: 200 } }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    Item { Layout.fillHeight: true }

                    // Colorful Material You Quick Seed Color Picker (auto-persisted!)
                    Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: seedCol.implicitHeight + 20
                        radius: 18
                        color: Theme.color.surfaceContainer
                        Behavior on color { ColorAnimation { duration: 240; easing.type: Easing.OutCubic } }

                        ColumnLayout {
                            id: seedCol
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.top: parent.top
                            anchors.margins: 10
                            spacing: 8

                            RowLayout {
                                Layout.fillWidth: true
                                Text {
                                    text: "Material You 配色"
                                    color: Theme.color.onSurfaceVariantColor
                                    font.pixelSize: 11
                                    font.weight: Font.DemiBold
                                    Layout.fillWidth: true
                                }
                                Rectangle {
                                    width: 26; height: 26; radius: 13
                                    color: themeModeMa.containsMouse ? Theme.color.surfaceContainerHighest : "transparent"
                                    Text {
                                        anchors.centerIn: parent
                                        text: StyleManager.isDarkTheme ? "dark_mode" : "light_mode"
                                        font.family: Theme.iconFont.name
                                        font.pixelSize: 16
                                        color: Theme.color.primary
                                    }
                                    MouseArea {
                                        id: themeModeMa
                                        anchors.fill: parent
                                        hoverEnabled: true
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: StyleManager.isDarkTheme = !StyleManager.isDarkTheme
                                    }
                                }
                            }

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 6
                                Repeater {
                                    model: root.seedPresets
                                    delegate: Rectangle {
                                        Layout.alignment: Qt.AlignHCenter
                                        width: 24
                                        height: 24
                                        radius: 12
                                        color: modelData.hex
                                        readonly property bool sel: Qt.colorEqual(StyleManager.seedColor, modelData.hex)
                                        border.width: sel ? 2.5 : 0
                                        border.color: Theme.color.onSurfaceColor

                                        scale: dotMa.pressed ? 0.90 : (sel ? 1.15 : (dotMa.containsMouse ? 1.18 : 1.0))
                                        Behavior on scale { NumberAnimation { duration: 180; easing.type: Easing.OutBack } }

                                        MouseArea {
                                            id: dotMa
                                            anchors.fill: parent
                                            hoverEnabled: true
                                            cursorShape: Qt.PointingHandCursor
                                            onClicked: StyleManager.seedColor = modelData.hex
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Live compact status pill + refresh
                    Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: 64
                        radius: 16
                        color: Theme.color.surfaceContainerHigh
                        Behavior on color { ColorAnimation { duration: 240; easing.type: Easing.OutCubic } }

                        RowLayout {
                            anchors.fill: parent
                            anchors.margins: 10
                            spacing: 8

                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 3
                                RowLayout {
                                    spacing: 6
                                    Rectangle {
                                        width: 8; height: 8; radius: 4
                                        color: Backend.ready ? "#22C55E" : "#FBBF24"
                                        Behavior on color { ColorAnimation { duration: 240 } }
                                    }
                                    Text {
                                        text: Backend.ready ? "核心运行正常" : "正在初始化..."
                                        color: Theme.color.onSurfaceColor
                                        font.pixelSize: 12
                                        font.weight: Font.DemiBold
                                    }
                                }
                                Text {
                                    text: "CPU " + Backend.cpuTemperature + "° · GPU " + Backend.gpuTemperature + "°"
                                    color: Theme.color.onSurfaceVariantColor
                                    font.pixelSize: 11
                                }
                            }

                            IconButton {
                                icon: "refresh"
                                type: "filledTonal"
                                onClicked: Backend.refresh()
                            }
                        }
                    }
                }
            }

            // === Right Side: Custom Frameless Title Bar + Main Content Pages ===
            ColumnLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 0

                // Slim Custom MD3 Title / Drag Bar with Self-Drawn Top-Right Controls
                Item {
                    Layout.fillWidth: true
                    implicitHeight: 44

                    // Native drag-to-move + double-click maximize
                    DragHandler {
                        target: null
                        onActiveChanged: if (active) root.startSystemMove()
                    }
                    TapHandler {
                        onDoubleTapped: root.isMaximized ? root.showNormal() : root.showMaximized()
                    }

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 24
                        anchors.rightMargin: 12
                        spacing: 8

                        Text {
                            text: root.navItems[root.currentPage].label
                            color: Theme.color.onSurfaceVariantColor
                            font.pixelSize: 13
                            font.weight: Font.DemiBold
                        }

                        Item { Layout.fillWidth: true }

                        // Self-drawn MD3 Minimize button
                        Rectangle {
                            width: 34; height: 34; radius: 17
                            scale: minMa.pressed ? 0.88 : 1.0
                            color: minMa.pressed ? Theme.color.surfaceContainerHighest
                                 : (minMa.containsMouse ? Theme.color.surfaceContainerHigh : "transparent")
                            Behavior on color { ColorAnimation { duration: 120 } }
                            Behavior on scale { NumberAnimation { duration: 110; easing.type: Easing.OutCubic } }
                            Text {
                                anchors.centerIn: parent
                                text: "remove"
                                font.family: Theme.iconFont.name
                                font.pixelSize: 18
                                color: Theme.color.onSurfaceVariantColor
                            }
                            MouseArea {
                                id: minMa
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: root.showMinimized()
                            }
                        }

                        // Self-drawn MD3 Maximize / Restore button
                        Rectangle {
                            width: 34; height: 34; radius: 17
                            scale: maxMa.pressed ? 0.88 : 1.0
                            color: maxMa.pressed ? Theme.color.surfaceContainerHighest
                                 : (maxMa.containsMouse ? Theme.color.surfaceContainerHigh : "transparent")
                            Behavior on color { ColorAnimation { duration: 120 } }
                            Behavior on scale { NumberAnimation { duration: 110; easing.type: Easing.OutCubic } }
                            Text {
                                anchors.centerIn: parent
                                text: root.isMaximized ? "filter_none" : "crop_square"
                                font.family: Theme.iconFont.name
                                font.pixelSize: 16
                                color: Theme.color.onSurfaceVariantColor
                            }
                            MouseArea {
                                id: maxMa
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: root.isMaximized ? root.showNormal() : root.showMaximized()
                            }
                        }

                        // Self-drawn MD3 Close button (minimizes to system tray when tray is active)
                        Rectangle {
                            width: 34; height: 34; radius: 17
                            scale: closeMa.pressed ? 0.88 : 1.0
                            color: closeMa.pressed ? Theme.color.error
                                 : (closeMa.containsMouse ? Theme.color.errorContainer : "transparent")
                            Behavior on color { ColorAnimation { duration: 120 } }
                            Behavior on scale { NumberAnimation { duration: 110; easing.type: Easing.OutCubic } }
                            Text {
                                anchors.centerIn: parent
                                text: "close"
                                font.family: Theme.iconFont.name
                                font.pixelSize: 18
                                color: closeMa.pressed ? Theme.color.onErrorColor
                                     : (closeMa.containsMouse ? Theme.color.onErrorContainerColor : Theme.color.onSurfaceVariantColor)
                            }
                            MouseArea {
                                id: closeMa
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    if (root.trayAvailable) {
                                        root.hide()
                                    } else {
                                        Qt.quit()
                                    }
                                }
                            }
                        }
                    }
                }

                // Main Content Stack with MD3 Fade-Through + Subtle Slide Transition
                Item {
                    id: pageHost
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true

                    // Lazy-loaded secondary pages with delayed eviction (20s idle -> unload & GC,
                    // keeping rapid back-and-forth switching instant while preventing permanent RAM bloat)
                    property bool tuningLoaded: root.currentPage === 1
                    property bool lightingLoaded: root.currentPage === 2
                    property bool displayLoaded: root.currentPage === 3
                    property bool systemLoaded: root.currentPage === 4
                    property int pageSwitchCount: 0

                    function ensureCurrentPageLoaded() {
                        if (root.currentPage === 1 && !tuningLoaded) tuningLoaded = true
                        else if (root.currentPage === 2 && !lightingLoaded) lightingLoaded = true
                        else if (root.currentPage === 3 && !displayLoaded) displayLoaded = true
                        else if (root.currentPage === 4 && !systemLoaded) systemLoaded = true
                    }

                    function evictInactivePages(fromBackground) {
                        var evicted = false
                        if (tuningLoaded && (fromBackground || root.currentPage !== 1)) {
                            var tItem = tuningLoader.item
                            if (!tItem || (!tItem.powerDirty && !tItem.fanDirty)) {
                                tuningLoaded = false
                                evicted = true
                            }
                        }
                        if (lightingLoaded && (fromBackground || root.currentPage !== 2)) {
                            lightingLoaded = false
                            evicted = true
                        }
                        if (displayLoaded && (fromBackground || root.currentPage !== 3)) {
                            displayLoaded = false
                            evicted = true
                        }
                        if (systemLoaded && (fromBackground || root.currentPage !== 4)) {
                            systemLoaded = false
                            evicted = true
                        }
                        if (evicted && !fromBackground) {
                            Qt.callLater(function() { AppMemory.trim(false) })
                        }
                    }

                    Timer {
                        id: pageEvictTimer
                        interval: 20000
                        repeat: false
                        onTriggered: pageHost.evictInactivePages(false)
                    }

                    ParallelAnimation {
                        id: pageEnterAnim
                        NumberAnimation {
                            target: pageStack
                            property: "opacity"
                            from: 0.35
                            to: 1.0
                            duration: 150
                            easing.type: Easing.OutQuad
                        }
                        NumberAnimation {
                            target: pageStack
                            property: "y"
                            from: root.pageSlideDir * 12
                            to: 0
                            duration: 220
                            easing.type: Easing.OutQuint
                        }
                    }

                    StackLayout {
                        id: pageStack
                        width: parent.width
                        height: parent.height
                        currentIndex: root.currentPage
                        onCurrentIndexChanged: {
                            root.pageSlideDir = currentIndex >= root.prevPage ? 1 : -1
                            root.prevPage = currentIndex

                            var wasLazy = false
                            if (currentIndex === 1 && !pageHost.tuningLoaded) {
                                pageHost.tuningLoaded = true
                                wasLazy = true
                            } else if (currentIndex === 2 && !pageHost.lightingLoaded) {
                                pageHost.lightingLoaded = true
                                wasLazy = true
                            } else if (currentIndex === 3 && !pageHost.displayLoaded) {
                                pageHost.displayLoaded = true
                                wasLazy = true
                            } else if (currentIndex === 4) {
                                if (!pageHost.systemLoaded) {
                                    pageHost.systemLoaded = true
                                    wasLazy = true
                                }
                                Backend.refreshDeviceToggles()
                            }

                            // Schedule delayed eviction of any now-inactive secondary pages
                            if (pageHost.tuningLoaded || pageHost.lightingLoaded || pageHost.displayLoaded || pageHost.systemLoaded) {
                                pageEvictTimer.restart()
                            }
                            pageHost.pageSwitchCount += 1
                            if (pageHost.pageSwitchCount >= 12) {
                                pageHost.pageSwitchCount = 0
                                Qt.callLater(function() { AppMemory.trim(false) })
                            }
                            if (!IsScreenshotMode) {
                                pageEnterAnim.stop()
                                if (wasLazy) {
                                    pageStack.opacity = 0.35
                                    pageStack.y = root.pageSlideDir * 12
                                    Qt.callLater(function() { pageEnterAnim.restart() })
                                } else {
                                    pageEnterAnim.restart()
                                }
                            }
                        }

                        HomePage {
                            onNavigateTo: function(idx) { root.currentPage = idx }
                        }

                        Loader {
                            id: tuningLoader
                            active: pageHost.tuningLoaded
                            sourceComponent: Component { TuningPage {} }
                        }

                        Loader {
                            id: lightingLoader
                            active: pageHost.lightingLoaded
                            sourceComponent: Component { LightingPage {} }
                        }

                        Loader {
                            id: displayLoader
                            active: pageHost.displayLoaded
                            sourceComponent: Component { DisplayPage {} }
                        }

                        Loader {
                            id: systemLoader
                            active: pageHost.systemLoaded
                            sourceComponent: Component {
                                SystemPage {
                                    onRequestMuxSwitch: function(code, label) {
                                        root.pendingMuxCode = code
                                        root.pendingMuxLabel = label
                                        muxDialog.open()
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // === MD3 Expressive Initialization Splash & Transition Overlay ===
        // Automatically unloads via Loader after exit transition -> 0% idle CPU & 0 extra RAM!
        // Zero full-window scaling for crisp 300Hz Software-renderer cross-fade.
        ParallelAnimation {
            id: splashExitAnim
            NumberAnimation {
                target: splashLoader
                property: "opacity"
                from: 1.0; to: 0.0
                duration: 180
                easing.type: Easing.OutQuint
            }
            NumberAnimation {
                target: mainWorkspace
                property: "opacity"
                from: 0.0; to: 1.0
                duration: 210
                easing.type: Easing.OutQuint
            }
            onFinished: {
                root.splashDismissed = true
            }
        }

        Loader {
            id: splashLoader
            anchors.fill: parent
            z: 150
            active: root.showSplash
            visible: active

            sourceComponent: Rectangle {
                id: splashRoot
                radius: root.isMaximized ? 0 : 18
                color: Theme.color.background
                clip: true

                readonly property bool hasInitError: !Backend.ready && !Backend.busy && Backend.message.length > 0 && !TestSplash

                // Subtle Material You ambient wash (matches outer rounded corners)
                Rectangle {
                    anchors.fill: parent
                    radius: splashRoot.radius
                    opacity: StyleManager.isDarkTheme ? 0.10 : 0.14
                    gradient: Gradient {
                        orientation: Gradient.Horizontal
                        GradientStop { position: 0.0; color: Theme.color.primaryContainer }
                        GradientStop { position: 0.5; color: "transparent" }
                        GradientStop { position: 1.0; color: Theme.color.tertiaryContainer }
                    }
                }

                // Allow dragging window during initialization
                DragHandler {
                    target: null
                    onActiveChanged: if (active) root.startSystemMove()
                }

                // Minimal top-right close button so user can cancel anytime
                Rectangle {
                    anchors.top: parent.top
                    anchors.right: parent.right
                    anchors.topMargin: 10
                    anchors.rightMargin: 12
                    width: 34; height: 34; radius: 17
                    color: splashCloseMa.pressed ? Theme.color.error
                         : (splashCloseMa.containsMouse ? Theme.color.errorContainer : "transparent")
                    Behavior on color { ColorAnimation { duration: 120 } }
                    Text {
                        anchors.centerIn: parent
                        text: "close"
                        font.family: Theme.iconFont.name
                        font.pixelSize: 18
                        color: splashCloseMa.pressed ? Theme.color.onErrorColor
                             : (splashCloseMa.containsMouse ? Theme.color.onErrorContainerColor : Theme.color.onSurfaceVariantColor)
                    }
                    MouseArea {
                        id: splashCloseMa
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: Qt.quit()
                    }
                }

                ColumnLayout {
                    anchors.centerIn: parent
                    spacing: 22

                    // Animated geometric "X" emblem with orbital MD3 progress ring
                    Item {
                        Layout.alignment: Qt.AlignHCenter
                        width: 116
                        height: 116

                        // Breathing tonal halo
                        Rectangle {
                            id: haloRing
                            anchors.centerIn: parent
                            width: 108
                            height: 108
                            radius: 54
                            color: Theme.color.primaryContainer
                            opacity: 0.32
                            scale: 0.94

                            SequentialAnimation on scale {
                                running: !splashRoot.hasInitError
                                loops: Animation.Infinite
                                NumberAnimation { to: 1.08; duration: 900; easing.type: Easing.InOutSine }
                                NumberAnimation { to: 0.94; duration: 900; easing.type: Easing.InOutSine }
                            }
                            SequentialAnimation on opacity {
                                running: !splashRoot.hasInitError
                                loops: Animation.Infinite
                                NumberAnimation { to: 0.55; duration: 900; easing.type: Easing.InOutSine }
                                NumberAnimation { to: 0.25; duration: 900; easing.type: Easing.InOutSine }
                            }
                        }

                        // GPU vector spinning arc (CurveRenderer)
                        Shape {
                            id: spinnerArc
                            anchors.fill: parent
                            visible: !splashRoot.hasInitError
                            preferredRendererType: Shape.CurveRenderer

                            ShapePath {
                                fillColor: "transparent"
                                strokeColor: Theme.color.surfaceContainerHighest
                                strokeWidth: 4.5
                                capStyle: ShapePath.RoundCap
                                PathAngleArc {
                                    centerX: 58; centerY: 58
                                    radiusX: 52; radiusY: 52
                                    startAngle: 0; sweepAngle: 360
                                }
                            }

                            ShapePath {
                                fillColor: "transparent"
                                strokeColor: Theme.color.primary
                                strokeWidth: 4.5
                                capStyle: ShapePath.RoundCap
                                PathAngleArc {
                                    centerX: 58; centerY: 58
                                    radiusX: 52; radiusY: 52
                                    startAngle: -90; sweepAngle: 105
                                }
                            }

                            RotationAnimator on rotation {
                                running: !splashRoot.hasInitError
                                from: 0; to: 360
                                duration: 1050
                                loops: Animation.Infinite
                            }
                        }

                        // Center geometric "X" badge
                        Rectangle {
                            anchors.centerIn: parent
                            width: 72
                            height: 72
                            radius: 22
                            color: splashRoot.hasInitError ? Theme.color.error : Theme.color.primary

                            Item {
                                anchors.centerIn: parent
                                width: 32
                                height: 32
                                Rectangle {
                                    anchors.centerIn: parent
                                    width: 36
                                    height: 6.2
                                    radius: 3.1
                                    rotation: 45
                                    antialiasing: true
                                    color: splashRoot.hasInitError ? Theme.color.onErrorColor : Theme.color.onPrimaryColor
                                }
                                Rectangle {
                                    anchors.centerIn: parent
                                    width: 36
                                    height: 6.2
                                    radius: 3.1
                                    rotation: -45
                                    antialiasing: true
                                    color: splashRoot.hasInitError ? Theme.color.onErrorColor : Theme.color.onPrimaryColor
                                }
                            }
                        }
                    }

                    // Title + status message
                    ColumnLayout {
                        Layout.alignment: Qt.AlignHCenter
                        spacing: 6

                        Text {
                            Layout.alignment: Qt.AlignHCenter
                            text: "X-Ptera"
                            color: Theme.color.onSurfaceColor
                            font.pixelSize: 22
                            font.weight: Font.Bold
                        }

                        Text {
                            Layout.alignment: Qt.AlignHCenter
                            text: splashRoot.hasInitError
                                  ? ("硬件核心初始化失败：" + Backend.message)
                                  : "正在连接 EC 固件与硬件传感器..."
                            color: splashRoot.hasInitError ? Theme.color.error : Theme.color.onSurfaceVariantColor
                            font.pixelSize: 13
                            font.weight: Font.Medium
                        }
                    }

                    // Sleek MD3 indeterminate linear pill bar
                    Rectangle {
                        Layout.alignment: Qt.AlignHCenter
                        visible: !splashRoot.hasInitError
                        width: 220
                        height: 5
                        radius: 2.5
                        color: Theme.color.surfaceContainerHighest
                        clip: true

                        Rectangle {
                            id: indeterminatePill
                            width: 84
                            height: parent.height
                            radius: 2.5
                            color: Theme.color.primary
                            x: -width

                            NumberAnimation on x {
                                running: !splashRoot.hasInitError
                                from: -84
                                to: 220
                                duration: 1150
                                easing.type: Easing.InOutCubic
                                loops: Animation.Infinite
                            }
                        }
                    }

                    // Retry button if initialization failed
                    Button {
                        Layout.alignment: Qt.AlignHCenter
                        visible: splashRoot.hasInitError
                        text: "重试连接"
                        icon: "refresh"
                        type: "filled"
                        onClicked: Backend.refresh()
                    }
                }
            }
        }

        // Continuous outer rounded border overlay (cleanly frames all 4 corners)
        Rectangle {
            anchors.fill: parent
            radius: root.isMaximized ? 0 : 18
            color: "transparent"
            border.width: root.isMaximized ? 0 : 1
            border.color: Theme.color.outlineVariant
            z: 200
            Behavior on border.color { ColorAnimation { duration: 240; easing.type: Easing.OutCubic } }
        }

        // === Frameless Window Edge & Corner Resize Handles ===
        MouseArea {
            visible: !root.isMaximized
            anchors.left: parent.left; anchors.top: parent.top; anchors.bottom: parent.bottom; width: 5
            cursorShape: Qt.SizeHorCursor
            onPressed: root.startSystemResize(Qt.LeftEdge)
        }
        MouseArea {
            visible: !root.isMaximized
            anchors.right: parent.right; anchors.top: parent.top; anchors.bottom: parent.bottom; width: 5
            cursorShape: Qt.SizeHorCursor
            onPressed: root.startSystemResize(Qt.RightEdge)
        }
        MouseArea {
            visible: !root.isMaximized
            anchors.top: parent.top; anchors.left: parent.left; anchors.right: parent.right; height: 5
            cursorShape: Qt.SizeVerCursor
            onPressed: root.startSystemResize(Qt.TopEdge)
        }
        MouseArea {
            visible: !root.isMaximized
            anchors.bottom: parent.bottom; anchors.left: parent.left; anchors.right: parent.right; height: 5
            cursorShape: Qt.SizeVerCursor
            onPressed: root.startSystemResize(Qt.BottomEdge)
        }
        MouseArea {
            visible: !root.isMaximized
            anchors.right: parent.right; anchors.bottom: parent.bottom; width: 12; height: 12
            cursorShape: Qt.SizeFDiagCursor
            onPressed: root.startSystemResize(Qt.RightEdge | Qt.BottomEdge)
        }
        MouseArea {
            visible: !root.isMaximized
            anchors.left: parent.left; anchors.bottom: parent.bottom; width: 12; height: 12
            cursorShape: Qt.SizeBDiagCursor
            onPressed: root.startSystemResize(Qt.LeftEdge | Qt.BottomEdge)
        }
        MouseArea {
            visible: !root.isMaximized
            anchors.right: parent.right; anchors.top: parent.top; width: 12; height: 12
            cursorShape: Qt.SizeBDiagCursor
            onPressed: root.startSystemResize(Qt.RightEdge | Qt.TopEdge)
        }
        MouseArea {
            visible: !root.isMaximized
            anchors.left: parent.left; anchors.top: parent.top; width: 12; height: 12
            cursorShape: Qt.SizeFDiagCursor
            onPressed: root.startSystemResize(Qt.LeftEdge | Qt.TopEdge)
        }
    }

    // MD3 Snackbar (only shown on error)
    Snackbar {
        id: snackbar
        timeout: 3200
        z: 500
    }

    // MD3 MUX Confirmation Dialog — all 3 actions cleanly on ONE row!
    Dialog {
        id: muxDialog
        icon: "restart_alt"
        title: "切换显卡模式至「" + root.pendingMuxLabel + "」"
        text: "显卡硬件输出通道（MUX）将写入 EC 寄存器，需要重启电脑才能由 BIOS 生效。你可以立即重启，或仅写入设置稍后手动重启。"
        rejectText: "取消"
        neutralText: "仅写入（稍后重启）"
        acceptText: "写入并重启"
        onNeutralClicked: Backend.setGpuMode(root.pendingMuxCode)
        onAccepted: {
            Backend.setGpuMode(root.pendingMuxCode)
            rebootDelay.start()
        }
    }

    Timer {
        id: rebootDelay
        interval: 900
        onTriggered: Backend.restartSystem()
    }
}
