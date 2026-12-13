import QtQuick
import md3.Core

Rectangle {
    id: preview
    property bool lightEnabled: false
    property int brightness: 100
    property int red: 38
    property int green: 167
    property int blue: 145
    property string effect: "Always"
    property bool colorSpecify: true
    property real animPhase: 0.0

    radius: 20
    color: StyleManager.isDarkTheme ? "#12151C" : "#1C2330"
    border.width: lightEnabled ? 1.5 : 1
    border.color: lightEnabled ? Qt.rgba(glowColor.r, glowColor.g, glowColor.b, 0.75) : Qt.rgba(glowColor.r, glowColor.g, glowColor.b, 0.25)
    implicitHeight: 118
    clip: true

    // Exact 4 official single-zone modes:
    // Always (single color), Breath + colorSpecify=true (single color breath),
    // GradualChange (rainbow cycle), Breath + colorSpecify=false (rainbow breath)
    readonly property bool isRainbowEffect: effect === "GradualChange" || (effect === "Breath" && !colorSpecify)

    readonly property color targetGlowColor: isRainbowEffect
        ? Qt.hsla((animPhase % 1.0), 0.88, 0.60, 1.0)
        : Qt.rgba(red / 255.0, green / 255.0, blue / 255.0, 1.0)

    property color glowColor: targetGlowColor
    Behavior on glowColor {
        enabled: !preview.isRainbowEffect
        ColorAnimation { duration: 220; easing.type: Easing.OutCubic }
    }

    readonly property real breathFactor: effect === "Breath"
        ? (0.22 + 0.78 * (0.5 + 0.5 * Math.sin(animPhase * Math.PI * 4)))
        : 1.0

    readonly property real targetOpacity: lightEnabled
        ? Math.max(0.14, (brightness / 100.0) * breathFactor)
        : 0.0

    property real effectiveOpacity: targetOpacity
    Behavior on effectiveOpacity {
        enabled: preview.effect !== "Breath"
        NumberAnimation { duration: 260; easing.type: Easing.OutCubic }
    }

    // Compute single shared border color once per frame instead of 52 JS Qt.rgba() calls across keycaps
    readonly property color keyBorderColor: lightEnabled
        ? Qt.rgba(glowColor.r, glowColor.g, glowColor.b, 0.35 + effectiveOpacity * 0.65)
        : Qt.rgba(glowColor.r, glowColor.g, glowColor.b, 0.30)

    readonly property bool shouldAnimate: preview.visible
        && preview.lightEnabled
        && preview.effect !== "Always"
        && (!preview.Window.window || (preview.Window.window.visible && preview.Window.window.visibility !== Window.Minimized))

    // Cap ambient keyboard preview to 30fps (instead of burning 240fps on high-refresh screens)
    Timer {
        interval: 33
        repeat: true
        running: preview.shouldAnimate
        onTriggered: {
            var step = preview.isRainbowEffect ? (33.0 / 6000.0) : (33.0 / 3200.0)
            preview.animPhase = (preview.animPhase + step) % 1.0
        }
    }

    Rectangle {
        anchors.fill: parent
        opacity: preview.lightEnabled ? (preview.effectiveOpacity * 0.32) : 0.08
        gradient: Gradient {
            GradientStop { position: 0.0; color: "transparent" }
            GradientStop { position: 0.55; color: preview.glowColor }
            GradientStop { position: 1.0; color: "transparent" }
        }
    }

    Column {
        anchors.centerIn: parent
        spacing: 5

        Repeater {
            model: [14, 14, 13, 11]
            delegate: Row {
                id: keyRow
                property int rowIdx: index
                anchors.horizontalCenter: parent.horizontalCenter
                spacing: 5

                Repeater {
                    model: modelData
                    delegate: Rectangle {
                        width: (keyRow.rowIdx === 3 && index === 4) ? 132 : 34
                        height: 18
                        radius: 5
                        color: "#1B212C"
                        border.width: preview.lightEnabled ? 1.4 : 1
                        border.color: preview.keyBorderColor
                    }
                }
            }
        }
    }

    Rectangle {
        anchors.top: parent.top
        anchors.right: parent.right
        anchors.margins: 10
        radius: 12
        color: "#9912151C"
        implicitHeight: 24
        implicitWidth: stLbl.implicitWidth + 16

        Text {
            id: stLbl
            anchors.centerIn: parent
            color: "#F1F5F9"
            font.pixelSize: 11
            font.weight: Font.Medium
            text: preview.lightEnabled ? ("实时预览 · " + preview.brightness + "%") : "背光已关闭 · 配色预览"
        }
    }
}
