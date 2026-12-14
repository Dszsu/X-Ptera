import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import md3.Core
import "../md3"

Controls.ScrollView {
    id: page
    clip: true
    contentWidth: availableWidth

    property bool draftEnabled: false
    property int draftBrightness: 100
    property int draftRed: 38
    property int draftGreen: 167
    property int draftBlue: 145
    property string draftEffect: "Always"
    property bool draftColorSpecify: true

    // Official ControlCenter (Page2.cs) supports ONLY these 4 single-zone RGB modes on YiLong 16X
    readonly property var effectItems: [
        { key: "Always", colorSpecify: true, name: "常亮", desc: "固定单色常亮，自由选色", icon: "lightbulb", role: "primary" },
        { key: "Breath", colorSpecify: true, name: "呼吸", desc: "选定单色呼吸明暗循环", icon: "favorite", role: "secondary" },
        { key: "GradualChange", colorSpecify: false, name: "渐变", desc: "全光谱七彩平滑渐变", icon: "gradient", role: "tertiary" },
        { key: "Breath", colorSpecify: false, name: "渐变呼吸", desc: "七彩轮换伴随呼吸节奏", icon: "auto_awesome", role: "primary" }
    ]

    // Official SendKBSleepTime table (MCU unit = 10s): 0=永不, 2=20秒, 6=1分钟, 180=30分钟, 360=1小时, 1080=3小时
    readonly property var sleepOptions: [
        { units: 0, label: "永不" },
        { units: 2, label: "20秒" },
        { units: 6, label: "1分钟" },
        { units: 180, label: "30分钟" },
        { units: 360, label: "1小时" },
        { units: 1080, label: "3小时" }
    ]

    readonly property bool colorSelectable: draftColorSpecify && draftEffect !== "GradualChange"

    readonly property var colorPresets: [
        { name: "翼龙青", r: 38, g: 167, b: 145 },
        { name: "极光蓝", r: 56, g: 189, b: 248 },
        { name: "蔚海蓝", r: 41, g: 121, b: 255 },
        { name: "星云紫", r: 124, g: 77, b: 255 },
        { name: "樱霞粉", r: 236, g: 64, b: 122 },
        { name: "烈焰红", r: 239, g: 68, b: 68 },
        { name: "日落橙", r: 255, g: 112, b: 67 },
        { name: "暖日黄", r: 250, g: 204, b: 21 },
        { name: "翡翠绿", r: 34, g: 197, b: 94 },
        { name: "冰晶白", r: 255, g: 255, b: 255 },
        { name: "暖月白", r: 255, g: 228, b: 196 },
        { name: "赛博青", r: 0, g: 245, b: 212 }
    ]

    function hexColor(r, g, b) {
        function h(v) {
            var s = Math.max(0, Math.min(255, Math.round(v))).toString(16).toUpperCase()
            return s.length < 2 ? "0" + s : s
        }
        return "#" + h(r) + h(g) + h(b)
    }

    function isEffectSelected(item) {
        if (item.key === "GradualChange") return draftEffect === "GradualChange"
        if (item.key === "Always") return draftEffect === "Always"
        return draftEffect === "Breath" && draftColorSpecify === item.colorSpecify
    }

    function syncFromBackend() {
        draftEnabled = Backend.lightEnabled
        if (!brightSlider.pressed) draftBrightness = Backend.lightBrightness > 0 ? Backend.lightBrightness : 80
        if (!rSlider.pressed) draftRed = Backend.lightRed
        if (!gSlider.pressed) draftGreen = Backend.lightGreen
        if (!bSlider.pressed) draftBlue = Backend.lightBlue
        var eff = Backend.lightEffect || "Always"
        if (eff !== "Always" && eff !== "Breath" && eff !== "GradualChange") {
            eff = "Always"
        }
        draftEffect = eff
        draftColorSpecify = (eff === "GradualChange") ? false : (eff === "Always" ? true : Backend.lightColorSpecify)
    }

    function applyLightNow(forceEnable) {
        if (forceEnable) draftEnabled = true
        Backend.setLight(draftEnabled, draftBrightness, draftRed, draftGreen, draftBlue, draftEffect, draftColorSpecify)
    }

    Component.onCompleted: syncFromBackend()

    Connections {
        target: Backend
        function onSettingsChanged() { page.syncFromBackend() }
    }

    ColumnLayout {
        width: page.availableWidth
        spacing: 14
        FastWheelHandler { flickable: page.contentItem }

        // === Card 1: Live Keyboard Preview + Master Power & Brightness ===
        Card {
            type: "elevated"
            radius: 22
            padding: 16
            Layout.fillWidth: true
            Layout.leftMargin: 24
            Layout.rightMargin: 24
            Layout.topMargin: 6
            Layout.preferredHeight: topCol.implicitHeight + 32

            ColumnLayout {
                id: topCol
                anchors.left: parent.left
                anchors.right: parent.right
                spacing: 10

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 12

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 2
                        Text { Layout.fillWidth: true; text: "键盘 RGB 背光"; color: Theme.color.onSurfaceColor; font.pixelSize: 17; font.weight: Font.Bold }
                        Text { Layout.fillWidth: true; text: "BYD N16 单区 RGB MCU (340e:8002) · 修改即时生效并固化至键盘 Flash"; color: Theme.color.onSurfaceVariantColor; font.pixelSize: 12 }
                    }

                    Switch {
                        autoToggle: false
                        checked: page.draftEnabled
                        text: page.draftEnabled ? "背光已开启" : "背光已关闭"
                        onToggled: function(next) {
                            page.draftEnabled = next
                            page.applyLightNow(false)
                        }
                    }
                }

                Md3KeyboardPreview {
                    Layout.fillWidth: true
                    lightEnabled: page.draftEnabled
                    brightness: page.draftBrightness
                    red: page.draftRed
                    green: page.draftGreen
                    blue: page.draftBlue
                    effect: page.draftEffect
                    colorSpecify: page.draftColorSpecify
                }

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 12
                    enabled: page.draftEnabled
                    opacity: page.draftEnabled ? 1.0 : 0.42
                    Behavior on opacity { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }

                    Text {
                        text: "背光亮度 " + page.draftBrightness + "%"
                        color: Theme.color.onSurfaceColor
                        font.pixelSize: 13
                        font.weight: Font.Medium
                        Layout.preferredWidth: 100
                    }

                    Slider {
                        id: brightSlider
                        Layout.fillWidth: true
                        enabled: page.draftEnabled
                        controlled: true
                        from: 5; to: 100; stepSize: 5; snapMode: true
                        value: page.draftBrightness
                        onMovedTo: function(v) { page.draftBrightness = Math.round(v) }
                        onDragFinished: if (page.draftEnabled) page.applyLightNow(false)
                    }

                    RowLayout {
                        spacing: 6
                        Repeater {
                            model: [25, 50, 75, 100]
                            delegate: Chip {
                                type: "filter"
                                enabled: page.draftEnabled
                                autoToggle: false
                                text: modelData + "%"
                                selected: page.draftEnabled && page.draftBrightness === modelData
                                onClicked: {
                                    if (!page.draftEnabled) return
                                    page.draftBrightness = modelData
                                    page.applyLightNow(false)
                                }
                            }
                        }
                    }
                }
            }
        }

        // === Row 2: 4 Official Modes (Left) + Color Palette & Material You Sync (Right) ===
        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: 24
            Layout.rightMargin: 24
            spacing: 16

            // Left: Exact 4 Official Lighting Modes
            Card {
                type: "elevated"
                radius: 22
                padding: 16
                Layout.fillWidth: true
                Layout.preferredWidth: 50
                Layout.preferredHeight: Math.max(effCol.implicitHeight, colCol.implicitHeight) + 32
                Layout.alignment: Qt.AlignTop
                enabled: page.draftEnabled
                opacity: page.draftEnabled ? 1.0 : 0.45
                Behavior on opacity { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }

                ColumnLayout {
                    id: effCol
                    anchors.left: parent.left
                    anchors.right: parent.right
                    spacing: 12

                    RowLayout {
                        Layout.fillWidth: true
                        Text { text: "灯效模式"; color: Theme.color.onSurfaceColor; font.pixelSize: 16; font.weight: Font.Bold; Layout.fillWidth: true }
                        Rectangle {
                            radius: 10
                            color: page.draftEnabled ? Theme.color.secondaryContainer : Theme.color.surfaceContainerHighest
                            implicitHeight: 22
                            implicitWidth: modeTag.implicitWidth + 12
                            Text {
                                id: modeTag
                                anchors.centerIn: parent
                                text: page.draftEnabled ? "官方 4 模式" : "已禁用"
                                color: page.draftEnabled ? Theme.color.onSecondaryContainerColor : Theme.color.onSurfaceVariantColor
                                font.pixelSize: 11
                                font.weight: Font.DemiBold
                            }
                        }
                    }

                    GridLayout {
                        Layout.fillWidth: true
                        columns: 2
                        columnSpacing: 12
                        rowSpacing: 12

                        Repeater {
                            model: page.effectItems
                            delegate: Rectangle {
                                id: effTile
                                Layout.fillWidth: true
                                implicitHeight: 96
                                radius: 18
                                readonly property bool sel: page.draftEnabled && page.isEffectSelected(modelData)
                                readonly property color roleContainer: Theme.color.primaryContainer
                                readonly property color roleOnContainer: Theme.color.onPrimaryContainerColor
                                readonly property color roleAccent: Theme.color.primary
                                readonly property color roleOnAccent: Theme.color.onPrimaryColor

                                color: effTile.sel ? effTile.roleContainer : Theme.color.surfaceContainerHigh
                                border.width: effTile.sel ? 2 : 1
                                border.color: effTile.sel ? effTile.roleAccent : ((page.draftEnabled && effRipple.containsMouse) ? effTile.roleAccent : Theme.color.outlineVariant)
                                scale: (!page.draftEnabled) ? 1.0 : (effRipple.pressed ? 0.97 : (effRipple.containsMouse ? 1.018 : 1.0))

                                Behavior on color { ColorAnimation { duration: 200; easing.type: Easing.OutCubic } }
                                Behavior on border.color { ColorAnimation { duration: 180; easing.type: Easing.OutCubic } }
                                Behavior on scale { NumberAnimation { duration: 140; easing.type: Easing.OutCubic } }

                                Ripple {
                                    id: effRipple
                                    anchors.fill: parent
                                    enabled: page.draftEnabled
                                    clipRadius: 18
                                    rippleColor: effTile.roleAccent
                                    onClicked: {
                                        if (!page.draftEnabled) return
                                        page.draftEffect = modelData.key
                                        page.draftColorSpecify = modelData.colorSpecify
                                        page.applyLightNow(false)
                                    }
                                }

                                RowLayout {
                                    anchors.fill: parent
                                    anchors.margins: 14
                                    spacing: 12

                                    Rectangle {
                                        width: 40; height: 40; radius: 13
                                        color: effTile.sel ? effTile.roleAccent : Theme.color.surfaceContainerHighest
                                        scale: effTile.sel ? 1.06 : 1.0
                                        Behavior on color { ColorAnimation { duration: 200; easing.type: Easing.OutCubic } }
                                        Behavior on scale { NumberAnimation { duration: 220; easing.type: Easing.OutBack } }
                                        Text {
                                            anchors.centerIn: parent
                                            text: modelData.icon
                                            font.family: Theme.iconFont.name
                                            font.pixelSize: 20
                                            color: !page.draftEnabled ? Theme.color.onSurfaceVariantColor
                                                 : (effTile.sel ? effTile.roleOnAccent : effTile.roleAccent)
                                        }
                                    }

                                    ColumnLayout {
                                        Layout.fillWidth: true
                                        spacing: 3
                                        Text {
                                            Layout.fillWidth: true
                                            text: modelData.name
                                            color: effTile.sel ? effTile.roleOnContainer : Theme.color.onSurfaceColor
                                            font.pixelSize: 15
                                            font.weight: Font.Bold
                                        }
                                        Text {
                                            Layout.fillWidth: true
                                            text: modelData.desc
                                            color: effTile.sel ? effTile.roleOnContainer : Theme.color.onSurfaceVariantColor
                                            opacity: effTile.sel ? 0.85 : 1.0
                                            font.pixelSize: 11
                                            wrapMode: Text.WordWrap
                                        }
                                    }
                                }
                            }
                        }
                    }

                    Text {
                        Layout.fillWidth: true
                        text: page.draftEnabled
                            ? "提示：选择灯效将即时写入键盘并固化；「渐变」与「渐变呼吸」由硬件自动循环七彩。"
                            : "背光已关闭，开启上方背光开关后即可调整亮度、灯效模式与色彩。"
                        color: Theme.color.onSurfaceVariantColor
                        font.pixelSize: 11
                        wrapMode: Text.WordWrap
                    }
                }
            }

            // Right: Color Palette & RGB Sliders (disabled when backlight is off or in rainbow mode)
            Card {
                type: "elevated"
                radius: 22
                padding: 16
                Layout.fillWidth: true
                Layout.preferredWidth: 50
                Layout.preferredHeight: Math.max(effCol.implicitHeight, colCol.implicitHeight) + 32
                Layout.alignment: Qt.AlignTop
                enabled: page.draftEnabled
                opacity: page.draftEnabled ? 1.0 : 0.45
                Behavior on opacity { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }

                ColumnLayout {
                    id: colCol
                    anchors.left: parent.left
                    anchors.right: parent.right
                    spacing: 10

                    RowLayout {
                        Layout.fillWidth: true
                        Text { text: "单色色彩调色板"; color: Theme.color.onSurfaceColor; font.pixelSize: 16; font.weight: Font.Bold; Layout.fillWidth: true }

                        Rectangle {
                            radius: 12
                            color: (!page.draftEnabled || page.colorSelectable) ? Theme.color.surfaceContainerHighest : Theme.color.tertiaryContainer
                            implicitHeight: 24
                            implicitWidth: hexRow.implicitWidth + 14
                            Row {
                                id: hexRow
                                anchors.centerIn: parent
                                spacing: 6
                                Rectangle {
                                    visible: page.draftEnabled && page.colorSelectable
                                    width: 12; height: 12; radius: 6
                                    anchors.verticalCenter: parent.verticalCenter
                                    color: Qt.rgba(page.draftRed / 255.0, page.draftGreen / 255.0, page.draftBlue / 255.0, 1.0)
                                    border.width: 1
                                    border.color: Theme.color.outline
                                }
                                Text {
                                    text: !page.draftEnabled
                                        ? "背光已关闭"
                                        : (page.colorSelectable
                                            ? page.hexColor(page.draftRed, page.draftGreen, page.draftBlue)
                                            : "自动七彩循环")
                                    color: !page.draftEnabled ? Theme.color.onSurfaceVariantColor
                                         : (page.colorSelectable ? Theme.color.onSurfaceColor : Theme.color.onTertiaryContainerColor)
                                    font.pixelSize: 11
                                    font.weight: Font.Bold
                                }
                            }
                        }
                    }

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 10
                        readonly property bool paletteActive: page.draftEnabled && page.colorSelectable
                        enabled: paletteActive
                        opacity: page.draftEnabled ? (page.colorSelectable ? 1.0 : 0.38) : 0.72
                        Behavior on opacity { NumberAnimation { duration: 150 } }

                        // 12 Vibrant preset color circles
                        GridLayout {
                            Layout.fillWidth: true
                            columns: 6
                            columnSpacing: 10
                            rowSpacing: 10

                            Repeater {
                                model: page.colorPresets
                                delegate: Rectangle {
                                    Layout.alignment: Qt.AlignHCenter
                                    width: 32
                                    height: 32
                                    radius: 16
                                    readonly property bool canPick: page.draftEnabled && page.colorSelectable
                                    readonly property bool chosen: canPick && page.draftRed === modelData.r && page.draftGreen === modelData.g && page.draftBlue === modelData.b
                                    color: page.draftEnabled
                                         ? Qt.rgba(modelData.r / 255.0, modelData.g / 255.0, modelData.b / 255.0, 1.0)
                                         : Theme.color.surfaceContainerHighest
                                    border.width: chosen ? 3 : 1
                                    border.color: chosen ? Theme.color.onSurfaceColor : Theme.color.outline

                                    scale: !canPick ? 1.0 : (swMa.pressed ? 0.90 : (chosen ? 1.15 : (swMa.containsMouse ? 1.18 : 1.0)))
                                    Behavior on scale { NumberAnimation { duration: 180; easing.type: Easing.OutBack } }

                                    MouseArea {
                                        id: swMa
                                        anchors.fill: parent
                                        enabled: parent.canPick
                                        hoverEnabled: parent.canPick
                                        cursorShape: parent.canPick ? Qt.PointingHandCursor : Qt.ArrowCursor
                                        onClicked: {
                                            if (!parent.canPick) return
                                            page.draftRed = modelData.r
                                            page.draftGreen = modelData.g
                                            page.draftBlue = modelData.b
                                            page.applyLightNow(false)
                                        }
                                    }
                                }
                            }
                        }

                        // RGB Sliders
                        RowLayout {
                            Layout.fillWidth: true
                            Text { text: "R"; color: page.draftEnabled ? "#EF4444" : Theme.color.onSurfaceVariantColor; font.weight: Font.Bold; Layout.preferredWidth: 16 }
                            Slider {
                                id: rSlider; Layout.fillWidth: true; implicitHeight: 34
                                enabled: page.draftEnabled && page.colorSelectable
                                controlled: true
                                accentColor: "#EF4444"
                                from: 0; to: 255; stepSize: 1; value: page.draftRed
                                onMovedTo: function(v) { page.draftRed = Math.round(v) }
                                onDragFinished: if (page.draftEnabled) page.applyLightNow(false)
                            }
                            Text { text: page.draftRed; color: Theme.color.onSurfaceVariantColor; font.pixelSize: 12; Layout.preferredWidth: 28; horizontalAlignment: Text.AlignRight }
                        }
                        RowLayout {
                            Layout.fillWidth: true
                            Text { text: "G"; color: page.draftEnabled ? "#22C55E" : Theme.color.onSurfaceVariantColor; font.weight: Font.Bold; Layout.preferredWidth: 16 }
                            Slider {
                                id: gSlider; Layout.fillWidth: true; implicitHeight: 34
                                enabled: page.draftEnabled && page.colorSelectable
                                controlled: true
                                accentColor: "#22C55E"
                                from: 0; to: 255; stepSize: 1; value: page.draftGreen
                                onMovedTo: function(v) { page.draftGreen = Math.round(v) }
                                onDragFinished: if (page.draftEnabled) page.applyLightNow(false)
                            }
                            Text { text: page.draftGreen; color: Theme.color.onSurfaceVariantColor; font.pixelSize: 12; Layout.preferredWidth: 28; horizontalAlignment: Text.AlignRight }
                        }
                        RowLayout {
                            Layout.fillWidth: true
                            Text { text: "B"; color: page.draftEnabled ? "#3B82F6" : Theme.color.onSurfaceVariantColor; font.weight: Font.Bold; Layout.preferredWidth: 16 }
                            Slider {
                                id: bSlider; Layout.fillWidth: true; implicitHeight: 34
                                enabled: page.draftEnabled && page.colorSelectable
                                controlled: true
                                accentColor: "#3B82F6"
                                from: 0; to: 255; stepSize: 1; value: page.draftBlue
                                onMovedTo: function(v) { page.draftBlue = Math.round(v) }
                                onDragFinished: if (page.draftEnabled) page.applyLightNow(false)
                            }
                            Text { text: page.draftBlue; color: Theme.color.onSurfaceVariantColor; font.pixelSize: 12; Layout.preferredWidth: 28; horizontalAlignment: Text.AlignRight }
                        }

                        // Material You <-> Keyboard RGB sync chips
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 8
                            Chip {
                                text: "跟随主题色"
                                icon: "palette"
                                type: "assist"
                                enabled: page.draftEnabled && page.colorSelectable
                                onClicked: {
                                    if (!page.draftEnabled || !page.colorSelectable) return
                                    var c = StyleManager.seedColor
                                    page.draftRed = Math.round(c.r * 255)
                                    page.draftGreen = Math.round(c.g * 255)
                                    page.draftBlue = Math.round(c.b * 255)
                                    page.applyLightNow(false)
                                }
                            }
                            Chip {
                                text: "同步为界面主题"
                                icon: "auto_awesome"
                                type: "assist"
                                enabled: page.draftEnabled && page.colorSelectable
                                onClicked: {
                                    if (!page.draftEnabled || !page.colorSelectable) return
                                    StyleManager.seedColor = Qt.rgba(page.draftRed / 255.0, page.draftGreen / 255.0, page.draftBlue / 255.0, 1.0)
                                }
                            }
                        }
                    }
                }
            }
        }

        // === Card 3: Official 6-Option Auto-Sleep & Reset ===
        Card {
            type: "elevated"
            radius: 22
            padding: 16
            Layout.fillWidth: true
            Layout.leftMargin: 24
            Layout.rightMargin: 24
            Layout.bottomMargin: 18
            Layout.preferredHeight: botRow.implicitHeight + 32
            enabled: page.draftEnabled
            opacity: page.draftEnabled ? 1.0 : 0.45
            Behavior on opacity { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }

            RowLayout {
                id: botRow
                anchors.left: parent.left
                anchors.right: parent.right
                spacing: 12

                Text { text: "背光灯自动熄灭"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium }

                SegmentedButton {
                    enabled: page.draftEnabled
                    autoUpdate: false
                    buttons: [
                        { text: "永不", selected: Backend.lightSleepSeconds === 0 },
                        { text: "20秒", selected: Backend.lightSleepSeconds === 2 },
                        { text: "1分钟", selected: Backend.lightSleepSeconds === 6 },
                        { text: "30分钟", selected: Backend.lightSleepSeconds === 180 },
                        { text: "1小时", selected: Backend.lightSleepSeconds === 360 },
                        { text: "3小时", selected: Backend.lightSleepSeconds === 1080 }
                    ]
                    onClicked: function(idx) {
                        if (!page.draftEnabled) return
                        Backend.setLightSleepSeconds(page.sleepOptions[idx].units)
                    }
                }

                Item { Layout.fillWidth: true }

                Button {
                    enabled: page.draftEnabled
                    text: "恢复默认灯效"
                    icon: "restart_alt"
                    type: "outlined"
                    onClicked: {
                        if (!page.draftEnabled) return
                        Backend.resetLight()
                    }
                }
            }
        }
    }
}
