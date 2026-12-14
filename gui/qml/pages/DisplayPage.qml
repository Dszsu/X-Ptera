import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import md3.Core

Controls.ScrollView {
    id: page
    clip: true
    contentWidth: availableWidth

    Component.onCompleted: Display.refreshDisplayInfo()

    function applySliderUpdate(overrides) {
        var br = overrides.brightness !== undefined ? overrides.brightness : Display.brightness
        var tp = overrides.temperature !== undefined ? overrides.temperature : Display.temperature
        var sa = overrides.saturation !== undefined ? overrides.saturation : Display.saturation
        var co = overrides.contrast !== undefined ? overrides.contrast : Display.contrast
        var ga = overrides.gamma !== undefined ? overrides.gamma : Display.gamma
        var rr = overrides.red !== undefined ? overrides.red : Display.red
        var gg = overrides.green !== undefined ? overrides.green : Display.green
        var bb = overrides.blue !== undefined ? overrides.blue : Display.blue
        Display.setColorParams(br, tp, sa, co, ga, rr, gg, bb)
    }

    function firstCalibratedProfileIndex() {
        var names = Display.iccProfileNames
        for (var i = 0; i < names.length; ++i) {
            if (names[i].toLowerCase() !== "srgb color space profile.icm") {
                return i
            }
        }
        return names.length > 0 ? 0 : -1
    }

    ColumnLayout {
        width: page.availableWidth
        spacing: 16

        // === Card 1: Refresh Rate & AC/DC Auto-Switch ===
        Card {
            type: "elevated"
            radius: 24
            padding: 20
            Layout.fillWidth: true
            Layout.leftMargin: 24
            Layout.rightMargin: 24
            Layout.topMargin: 6
            Layout.preferredHeight: refreshCol.implicitHeight + 40

            ColumnLayout {
                id: refreshCol
                anchors.left: parent.left
                anchors.right: parent.right
                spacing: 14

                RowLayout {
                    Layout.fillWidth: true
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 2
                        Text {
                            text: "屏幕刷新率"
                            color: Theme.color.onSurfaceColor
                            font.pixelSize: 16
                            font.weight: Font.Bold
                        }
                        Text {
                            Layout.fillWidth: true
                            text: "动态读取当前屏幕支持的刷新率档位；开启自动切换后插电自动高刷、离电自动低刷省电"
                            color: Theme.color.onSurfaceVariantColor
                            font.pixelSize: 12
                            wrapMode: Text.WordWrap
                        }
                    }

                    Rectangle {
                        radius: 12
                        color: Theme.color.primaryContainer
                        implicitHeight: 26
                        implicitWidth: hzBadge.implicitWidth + 16
                        Text {
                            id: hzBadge
                            anchors.centerIn: parent
                            text: Display.currentRefreshRate > 0 ? (Display.currentRefreshRate + " Hz") : "未检测"
                            color: Theme.color.onPrimaryContainerColor
                            font.pixelSize: 12
                            font.weight: Font.Bold
                        }
                    }
                }

                Flow {
                    Layout.fillWidth: true
                    spacing: 8
                    enabled: !Display.autoRefreshSwitch && Display.refreshRates.length > 0
                    opacity: enabled ? 1.0 : 0.45
                    Behavior on opacity { NumberAnimation { duration: 160; easing.type: Easing.OutCubic } }

                    Repeater {
                        model: Display.refreshRates
                        delegate: Chip {
                            type: "filter"
                            autoToggle: false
                            text: modelData + " Hz"
                            selected: Display.currentRefreshRate === modelData
                            onClicked: Display.setRefreshRate(modelData)
                        }
                    }
                }

                Rectangle { Layout.fillWidth: true; height: 1; color: Theme.color.outlineVariant }

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 12
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 1
                        Text {
                            Layout.fillWidth: true
                            text: "刷新率自动切换"
                            color: Theme.color.onSurfaceColor
                            font.pixelSize: 13
                            font.weight: Font.Medium
                        }
                        Text {
                            Layout.fillWidth: true
                            text: "接入交流电源自动切至最高刷新率，使用电池供电自动切至低刷新率以延长续航"
                            color: Theme.color.onSurfaceVariantColor
                            font.pixelSize: 11
                            wrapMode: Text.WordWrap
                        }
                    }

                    Switch {
                        autoToggle: false
                        enabled: Display.refreshRates.length >= 2
                        checked: Display.autoRefreshSwitch
                        onToggled: function(next) { Display.setAutoRefreshSwitch(next, Backend.acOnline) }
                    }
                }
            }
        }

        // === Card 2: Color Enhancement (Official 6 Presets + 8 Gamma LUT Sliders) ===
        Card {
            type: "elevated"
            radius: 24
            padding: 20
            Layout.fillWidth: true
            Layout.leftMargin: 24
            Layout.rightMargin: 24
            Layout.preferredHeight: colorCol.implicitHeight + 40

            ColumnLayout {
                id: colorCol
                anchors.left: parent.left
                anchors.right: parent.right
                spacing: 14

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 12

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 2
                        Text {
                            text: "色彩增强"
                            color: Theme.color.onSurfaceColor
                            font.pixelSize: 16
                            font.weight: Font.Bold
                        }
                        Text {
                            Layout.fillWidth: true
                            text: Display.colorEnhanceSupported
                                ? "基于显示 Gamma LUT 实时调节色温、对比度、饱和度与 RGB 增益，关闭后无损恢复原始色彩"
                                : "当前 Wayland 会话由桌面合成器接管色彩管理，Gamma LUT 增强仅支持 Windows 与 Linux X11"
                            color: Theme.color.onSurfaceVariantColor
                            font.pixelSize: 12
                            wrapMode: Text.WordWrap
                        }
                    }

                    Button {
                        text: "恢复默认"
                        icon: "restart_alt"
                        type: "outlined"
                        enabled: Display.colorEnhanceSupported
                        onClicked: Display.resetColorEnhance()
                    }

                    Switch {
                        autoToggle: false
                        enabled: Display.colorEnhanceSupported
                        checked: Display.colorEnhanceEnabled
                        onToggled: function(next) { Display.setColorEnhanceEnabled(next) }
                    }
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 14
                    enabled: Display.colorEnhanceSupported && Display.colorEnhanceEnabled
                    opacity: enabled ? 1.0 : 0.42
                    Behavior on opacity { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }

                    // 6 Official Presets
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 10
                        Text {
                            text: "预设效果"
                            color: Theme.color.onSurfaceVariantColor
                            font.pixelSize: 13
                            font.weight: Font.Medium
                        }
                        Flow {
                            Layout.fillWidth: true
                            spacing: 8
                            Repeater {
                                model: Display.colorPresetNames
                                delegate: Chip {
                                    type: "filter"
                                    autoToggle: false
                                    text: modelData
                                    selected: Display.colorPresetIndex === index
                                    onClicked: Display.setColorPresetIndex(index)
                                }
                            }
                        }
                    }

                    Rectangle { Layout.fillWidth: true; height: 1; color: Theme.color.outlineVariant }

                    // 8 Real-Time Sliders (2-column grid for clean readability)
                    GridLayout {
                        Layout.fillWidth: true
                        columns: 2
                        columnSpacing: 24
                        rowSpacing: 10

                        // 1. Brightness (10..100, default 50)
                        ColumnLayout {
                            Layout.fillWidth: true; spacing: 2
                            RowLayout {
                                Layout.fillWidth: true
                                Text { text: "亮度"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium; Layout.fillWidth: true }
                                Text { text: Display.brightness; color: Theme.color.primary; font.pixelSize: 12; font.weight: Font.Bold }
                            }
                            Slider {
                                Layout.fillWidth: true
                                controlled: true
                                from: 10; to: 100; stepSize: 1; snapMode: true
                                value: Display.brightness
                                onMovedTo: function(v) { page.applySliderUpdate({ brightness: Math.round(v) }) }
                            }
                        }

                        // 2. Color Temperature (3000..10000 K, default 6500)
                        ColumnLayout {
                            Layout.fillWidth: true; spacing: 2
                            RowLayout {
                                Layout.fillWidth: true
                                Text { text: "色温"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium; Layout.fillWidth: true }
                                Text { text: Display.temperature + " K"; color: Theme.color.primary; font.pixelSize: 12; font.weight: Font.Bold }
                            }
                            Slider {
                                Layout.fillWidth: true
                                controlled: true
                                from: 3000; to: 10000; stepSize: 100; snapMode: true
                                value: Display.temperature
                                onMovedTo: function(v) { page.applySliderUpdate({ temperature: Math.round(v) }) }
                            }
                        }

                        // 3. Saturation (0.0..2.0, default 1.0)
                        ColumnLayout {
                            Layout.fillWidth: true; spacing: 2
                            RowLayout {
                                Layout.fillWidth: true
                                Text { text: "饱和度"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium; Layout.fillWidth: true }
                                Text { text: Math.round(Display.saturation * 100) + "%"; color: Theme.color.primary; font.pixelSize: 12; font.weight: Font.Bold }
                            }
                            Slider {
                                Layout.fillWidth: true
                                controlled: true
                                from: 0; to: 200; stepSize: 5; snapMode: true
                                value: Math.round(Display.saturation * 100)
                                onMovedTo: function(v) { page.applySliderUpdate({ saturation: Math.round(v) / 100.0 }) }
                            }
                        }

                        // 4. Contrast (0.5..1.5, default 1.0)
                        ColumnLayout {
                            Layout.fillWidth: true; spacing: 2
                            RowLayout {
                                Layout.fillWidth: true
                                Text { text: "对比度"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium; Layout.fillWidth: true }
                                Text { text: Math.round(Display.contrast * 100) + "%"; color: Theme.color.primary; font.pixelSize: 12; font.weight: Font.Bold }
                            }
                            Slider {
                                Layout.fillWidth: true
                                controlled: true
                                from: 50; to: 150; stepSize: 2; snapMode: true
                                value: Math.round(Display.contrast * 100)
                                onMovedTo: function(v) { page.applySliderUpdate({ contrast: Math.round(v) / 100.0 }) }
                            }
                        }

                        // 5. Gamma (0.5..2.0, default 1.0)
                        ColumnLayout {
                            Layout.fillWidth: true; spacing: 2
                            RowLayout {
                                Layout.fillWidth: true
                                Text { text: "伽马"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium; Layout.fillWidth: true }
                                Text { text: Display.gamma.toFixed(2); color: Theme.color.primary; font.pixelSize: 12; font.weight: Font.Bold }
                            }
                            Slider {
                                Layout.fillWidth: true
                                controlled: true
                                from: 50; to: 200; stepSize: 5; snapMode: true
                                value: Math.round(Display.gamma * 100)
                                onMovedTo: function(v) { page.applySliderUpdate({ gamma: Math.round(v) / 100.0 }) }
                            }
                        }

                        // 6. Red (50..200, default 128)
                        ColumnLayout {
                            Layout.fillWidth: true; spacing: 2
                            RowLayout {
                                Layout.fillWidth: true
                                Text { text: "红色"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium; Layout.fillWidth: true }
                                Text { text: Display.red; color: "#EF4444"; font.pixelSize: 12; font.weight: Font.Bold }
                            }
                            Slider {
                                Layout.fillWidth: true
                                controlled: true
                                accentColor: "#EF4444"
                                from: 50; to: 200; stepSize: 1; snapMode: true
                                value: Display.red
                                onMovedTo: function(v) { page.applySliderUpdate({ red: Math.round(v) }) }
                            }
                        }

                        // 7. Green (50..200, default 128)
                        ColumnLayout {
                            Layout.fillWidth: true; spacing: 2
                            RowLayout {
                                Layout.fillWidth: true
                                Text { text: "绿色"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium; Layout.fillWidth: true }
                                Text { text: Display.green; color: "#22C55E"; font.pixelSize: 12; font.weight: Font.Bold }
                            }
                            Slider {
                                Layout.fillWidth: true
                                controlled: true
                                accentColor: "#22C55E"
                                from: 50; to: 200; stepSize: 1; snapMode: true
                                value: Display.green
                                onMovedTo: function(v) { page.applySliderUpdate({ green: Math.round(v) }) }
                            }
                        }

                        // 8. Blue (50..200, default 128)
                        ColumnLayout {
                            Layout.fillWidth: true; spacing: 2
                            RowLayout {
                                Layout.fillWidth: true
                                Text { text: "蓝色"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium; Layout.fillWidth: true }
                                Text { text: Display.blue; color: "#3B82F6"; font.pixelSize: 12; font.weight: Font.Bold }
                            }
                            Slider {
                                Layout.fillWidth: true
                                controlled: true
                                accentColor: "#3B82F6"
                                from: 50; to: 200; stepSize: 1; snapMode: true
                                value: Display.blue
                                onMovedTo: function(v) { page.applySliderUpdate({ blue: Math.round(v) }) }
                            }
                        }
                    }
                }
            }
        }

        // === Card 3: Color Calibration (ICC / ICM Profile Switch) ===
        Card {
            type: "elevated"
            radius: 24
            padding: 20
            Layout.fillWidth: true
            Layout.leftMargin: 24
            Layout.rightMargin: 24
            Layout.bottomMargin: 24
            Layout.preferredHeight: calCol.implicitHeight + 40

            ColumnLayout {
                id: calCol
                anchors.left: parent.left
                anchors.right: parent.right
                spacing: 12

                RowLayout {
                    Layout.fillWidth: true
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 2
                        Text {
                            text: "色彩矫正（ICC 配置文件）"
                            color: Theme.color.onSurfaceColor
                            font.pixelSize: 16
                            font.weight: Font.Bold
                        }
                        Text {
                            Layout.fillWidth: true
                            text: "切换标准 sRGB 或应用系统已安装的出厂/校色 ICC 配置文件（无需管理员权限）"
                            color: Theme.color.onSurfaceVariantColor
                            font.pixelSize: 12
                            wrapMode: Text.WordWrap
                        }
                    }

                    Rectangle {
                        radius: 12
                        color: Theme.color.secondaryContainer
                        implicitHeight: 26
                        implicitWidth: iccBadge.implicitWidth + 16
                        Text {
                            id: iccBadge
                            anchors.centerIn: parent
                            text: Display.activeIccProfile.length > 0 ? Display.activeIccProfile : "系统默认"
                            color: Theme.color.onSecondaryContainerColor
                            font.pixelSize: 11
                            font.weight: Font.DemiBold
                        }
                    }
                }

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 10

                    Button {
                        text: "标准"
                        icon: "palette"
                        type: !Display.calibrationActive ? "filled" : "outlined"
                        onClicked: Display.applyStandardCalibration()
                    }

                    Button {
                        text: "矫正"
                        icon: "verified"
                        type: Display.calibrationActive ? "filled" : "outlined"
                        enabled: page.firstCalibratedProfileIndex() >= 0
                        onClicked: {
                            var idx = page.firstCalibratedProfileIndex()
                            if (idx >= 0) Display.applyIccProfileByIndex(idx)
                        }
                    }

                    Item { Layout.fillWidth: true }
                }

                Flow {
                    Layout.fillWidth: true
                    spacing: 8
                    visible: Display.iccProfileNames.length > 0

                    Repeater {
                        model: Display.iccProfileNames
                        delegate: Chip {
                            type: "filter"
                            autoToggle: false
                            text: modelData
                            selected: Display.activeIccProfile.toLowerCase() === modelData.toLowerCase()
                            onClicked: Display.applyIccProfileByIndex(index)
                        }
                    }
                }
            }
        }
    }
}
