import QtQuick
import QtQuick.Window
import md3.Core

// Pure minimalist translucent square OSD (icon-only, matching official style)
// - Created on demand via Loader and destroyed immediately after fade-out
// - Works when Main window is hidden in tray, zero focus stealing & click-through
Window {
    id: osdWin
    objectName: "modeOsdWindow"
    transientParent: null
    width: 136
    height: 136
    visible: false
    color: "transparent"
    flags: Qt.FramelessWindowHint
         | Qt.WindowStaysOnTopHint
         | Qt.Tool
         | Qt.WindowDoesNotAcceptFocus
         | Qt.WindowTransparentForInput

    property Window hostWindow: null
    property string osdKind: "mode"
    property string osdMode: "Balanced"
    property bool osdQuickCool: false
    readonly property bool useWaylandBottomLayout:
        (typeof IsWaylandSession !== "undefined" && IsWaylandSession)
        && !(typeof IsScreenshotMode !== "undefined" && IsScreenshotMode)

    signal dismissed()

    readonly property string normalizedMode: {
        var m = (osdMode || "").toLowerCase()
        if (m.indexOf("quiet") === 0) return "quiet"
        if (m.indexOf("balanced") === 0) return "balanced"
        if (m.indexOf("performance") === 0) return "performance"
        if (m.indexOf("custom") === 0) return "custom"
        return "balanced"
    }

    readonly property string modeIcon: {
        if (osdKind === "quickCool") return "ac_unit"
        if (normalizedMode === "quiet") return "eco"
        if (normalizedMode === "balanced") return "balance"
        if (normalizedMode === "performance") return "local_fire_department"
        if (normalizedMode === "custom") return "tune"
        return "balance"
    }

    function positionOnScreen() {
        var sw = Screen.width > 0 ? Screen.width : 1920
        var sh = Screen.desktopAvailableHeight > 0
            ? Screen.desktopAvailableHeight
            : (Screen.height > 0 ? Screen.height : 1080)
        var vx = Screen.virtualX || 0
        var vy = Screen.virtualY || 0
        osdWin.width = 136
        if (osdWin.useWaylandBottomLayout) {
            // Wayland compositors (e.g. GNOME Mutter) ignore client x/y and do not support
            // always-on-top for orphan xdg_toplevel windows. Attach transientParent to the
            // visible main window so the compositor guarantees the OSD stacks above it,
            // and use a transparent click-through column so the tile anchors near the bottom.
            var attachToHost = osdWin.hostWindow
                && osdWin.hostWindow.visible
                && osdWin.hostWindow.visibility !== Window.Minimized
            osdWin.transientParent = attachToHost ? osdWin.hostWindow : null
            var maxColHeight = Math.max(240, sh - 96)
            osdWin.height = attachToHost
                ? Math.max(240, Math.min(maxColHeight, osdWin.hostWindow.height))
                : maxColHeight
        } else {
            osdWin.transientParent = null
            osdWin.height = 136
        }
        osdWin.x = Math.round(vx + (sw - osdWin.width) / 2)
        osdWin.y = Math.round(vy + sh - osdWin.height - 96)
    }

    function showMode(kind, mode, quickCool, isPreview) {
        osdKind = kind || "mode"
        osdMode = mode || "Balanced"
        osdQuickCool = !!quickCool

        fadeOutAnim.stop()
        holdTimer.stop()
        positionOnScreen()

        if (isPreview) {
            fadeInAnim.stop()
            pulseAnim.stop()
            tile.opacity = 1.0
            tile.scale = 1.0
            osdWin.visible = true
            return
        }

        if (!osdWin.visible) {
            pulseAnim.stop()
            tile.opacity = 0.0
            tile.scale = 0.90
            osdWin.visible = true
            osdWin.raise()
            fadeInAnim.restart()
        } else {
            osdWin.raise()
            tile.opacity = 1.0
            pulseAnim.restart()
        }
        holdTimer.restart()
    }

    Timer {
        id: holdTimer
        interval: 950
        repeat: false
        onTriggered: fadeOutAnim.restart()
    }

    ParallelAnimation {
        id: fadeInAnim
        NumberAnimation {
            target: tile
            property: "opacity"
            from: 0.0; to: 1.0
            duration: 130
            easing.type: Easing.OutQuad
        }
        NumberAnimation {
            target: tile
            property: "scale"
            from: 0.90; to: 1.0
            duration: 170
            easing.type: Easing.OutBack
            easing.overshoot: 0.55
        }
    }

    NumberAnimation {
        id: pulseAnim
        target: tile
        property: "scale"
        from: 0.92; to: 1.0
        duration: 140
        easing.type: Easing.OutBack
        easing.overshoot: 0.5
    }

    ParallelAnimation {
        id: fadeOutAnim
        NumberAnimation {
            target: tile
            property: "opacity"
            to: 0.0
            duration: 150
            easing.type: Easing.InQuad
        }
        NumberAnimation {
            target: tile
            property: "scale"
            to: 0.94
            duration: 150
            easing.type: Easing.InQuad
        }
        onFinished: {
            osdWin.visible = false
            osdWin.dismissed()
        }
    }

    Rectangle {
        id: tile
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.verticalCenter: osdWin.useWaylandBottomLayout ? undefined : parent.verticalCenter
        anchors.bottom: osdWin.useWaylandBottomLayout ? parent.bottom : undefined
        anchors.bottomMargin: osdWin.useWaylandBottomLayout
            ? Math.min(60, Math.max(0, osdWin.height - height))
            : 0
        width: 132
        height: 132
        radius: 18
        antialiasing: true
        color: "#B32B2B2B"

        // Mode & Quick-Cool icon
        Text {
            visible: osdWin.osdKind !== "numLock" && osdWin.osdKind !== "touchPad"
            anchors.centerIn: parent
            text: osdWin.modeIcon
            font.family: Theme.iconFont.name
            font.pixelSize: 74
            color: (osdWin.osdKind === "quickCool" && !osdWin.osdQuickCool) ? "#9CA3AF" : "#FFFFFF"
        }

        // Official-style TouchPad indicator (rounded pad + split left/right click zones)
        Item {
            visible: osdWin.osdKind === "touchPad"
            anchors.centerIn: parent
            width: 86
            height: 60

            Rectangle {
                anchors.left: parent.left
                anchors.leftMargin: 3
                anchors.bottom: parent.bottom
                anchors.bottomMargin: 3
                width: 39
                height: 19
                bottomLeftRadius: 7
                antialiasing: true
                color: osdWin.osdQuickCool ? "#1CA892" : "#9CA3AF"
            }

            Rectangle {
                anchors.right: parent.right
                anchors.rightMargin: 3
                anchors.bottom: parent.bottom
                anchors.bottomMargin: 3
                width: 39
                height: 19
                bottomRightRadius: 7
                antialiasing: true
                color: osdWin.osdQuickCool ? "#1CA892" : "#9CA3AF"
            }

            Rectangle {
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.leftMargin: 3
                anchors.rightMargin: 3
                y: 35
                height: 3
                color: "#FFFFFF"
            }

            Rectangle {
                anchors.horizontalCenter: parent.horizontalCenter
                y: 38
                width: 2.8
                height: 19
                color: "#FFFFFF"
            }

            Rectangle {
                anchors.fill: parent
                radius: 10
                antialiasing: true
                color: "transparent"
                border.width: 3.4
                border.color: "#FFFFFF"
            }
        }

        // Official-style [1][2][3] NumLock indicator
        Row {
            visible: osdWin.osdKind === "numLock"
            anchors.centerIn: parent
            spacing: 4

            Repeater {
                model: ["1", "2", "3"]
                delegate: Rectangle {
                    width: 30
                    height: 38
                    radius: 4
                    antialiasing: true
                    color: "transparent"
                    border.width: 2.4
                    border.color: "#FFFFFF"

                    Text {
                        anchors.centerIn: parent
                        text: modelData
                        font.pixelSize: 22
                        font.weight: Font.Medium
                        color: osdWin.osdQuickCool ? "#FFFFFF" : "#9CA3AF"
                    }
                }
            }
        }

        // Diagonal slash when Quick-Cool, NumLock, or TouchPad is turned OFF (matching official toggle-off style)
        Rectangle {
            visible: (osdWin.osdKind === "quickCool" || osdWin.osdKind === "numLock" || osdWin.osdKind === "touchPad") && !osdWin.osdQuickCool
            anchors.centerIn: parent
            width: 84
            height: 5.5
            radius: 2.75
            rotation: -45
            antialiasing: true
            color: "#FFFFFF"
        }
    }
}
