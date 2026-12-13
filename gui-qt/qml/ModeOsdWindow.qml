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

    property string osdKind: "mode"
    property string osdMode: "Balanced"
    property bool osdQuickCool: false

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
            tile.opacity = 1.0
            osdWin.visible = true
            return
        }

        if (!osdWin.visible) {
            tile.opacity = 0.0
            osdWin.visible = true
            fadeInAnim.restart()
        } else {
            tile.opacity = 1.0
        }
        holdTimer.restart()
    }

    Timer {
        id: holdTimer
        interval: 950
        repeat: false
        onTriggered: fadeOutAnim.restart()
    }

    NumberAnimation {
        id: fadeInAnim
        target: tile
        property: "opacity"
        from: 0.0; to: 1.0
        duration: 120
        easing.type: Easing.OutCubic
    }

    NumberAnimation {
        id: fadeOutAnim
        target: tile
        property: "opacity"
        to: 0.0
        duration: 180
        easing.type: Easing.InCubic
        onFinished: {
            osdWin.visible = false
            osdWin.dismissed()
        }
    }

    Rectangle {
        id: tile
        anchors.centerIn: parent
        width: 132
        height: 132
        radius: 18
        antialiasing: true
        color: "#B32B2B2B"

        // Mode & Quick-Cool icon
        Text {
            visible: osdWin.osdKind !== "numLock"
            anchors.centerIn: parent
            text: osdWin.modeIcon
            font.family: Theme.iconFont.name
            font.pixelSize: 74
            color: (osdWin.osdKind === "quickCool" && !osdWin.osdQuickCool) ? "#9CA3AF" : "#FFFFFF"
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

        // Diagonal slash when Quick-Cool or NumLock is turned OFF (matching official toggle-off style)
        Rectangle {
            visible: (osdWin.osdKind === "quickCool" || osdWin.osdKind === "numLock") && !osdWin.osdQuickCool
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
