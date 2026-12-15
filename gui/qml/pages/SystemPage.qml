import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import md3.Core
import "../md3"

Controls.ScrollView {
    id: page
    signal requestMuxSwitch(string modeCode, string modeLabel)

    clip: true
    contentWidth: availableWidth

    property bool showLogs: false
    property bool showColorStudio: false

    Component.onCompleted: Backend.refreshDeviceToggles()

    ColumnLayout {
        width: page.availableWidth
        spacing: 18
        FastWheelHandler { flickable: page.contentItem }

        // === Card 1: GPU MUX Output Mode ===
        Card {
            type: "elevated"
            radius: 24
            padding: 20
            Layout.fillWidth: true
            Layout.leftMargin: 24
            Layout.rightMargin: 24
            Layout.topMargin: 6
            Layout.preferredHeight: muxCol.implicitHeight + 40

            ColumnLayout {
                id: muxCol
                anchors.left: parent.left
                anchors.right: parent.right
                spacing: 14

                RowLayout {
                    Layout.fillWidth: true
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 2
                        Text { Layout.fillWidth: true; text: "显卡输出模式（硬件 MUX）"; color: Theme.color.onSurfaceColor; font.pixelSize: 17; font.weight: Font.Bold }
                        Text { Layout.fillWidth: true; text: "写入 EC RAM 0xC0 寄存器，切换后需重启由 BIOS 切换物理显示通道"; color: Theme.color.onSurfaceVariantColor; font.pixelSize: 12 }
                    }
                    Rectangle {
                        radius: 12
                        color: Backend.dGpuOnline ? Theme.color.primaryContainer : Theme.color.surfaceContainerHighest
                        implicitHeight: 26
                        implicitWidth: dgLbl.implicitWidth + 16
                        Text {
                            id: dgLbl
                            anchors.centerIn: parent
                            text: Backend.dGpuOnline ? "独立显卡在线" : "独显休眠 / 仅核显"
                            color: Backend.dGpuOnline ? Theme.color.onPrimaryContainerColor : Theme.color.onSurfaceVariantColor
                            font.pixelSize: 11
                            font.weight: Font.DemiBold
                        }
                    }
                }

                GridLayout {
                    Layout.fillWidth: true
                    columns: 3
                    columnSpacing: 12

                    Repeater {
                        model: [
                            { key: "Hybrid", code: "hybrid", title: "混合输出", desc: "核显负责日常显示，游戏自动调用独显，兼顾性能与续航", icon: "alt_route", role: "secondary" },
                            { key: "Discrete", code: "discrete", title: "独显直连", desc: "独显直接驱动内屏，最低延迟与满血帧率，游戏首选", icon: "sports_esports", role: "tertiary" },
                            { key: "Integrated", code: "integrated", title: "仅核显模式", desc: "彻底关闭独立显卡，最低整机功耗，移动极致续航", icon: "battery_saver", role: "primary" }
                        ]
                        delegate: Rectangle {
                            id: muxTile
                            Layout.fillWidth: true
                            implicitHeight: 104
                            radius: 18
                            readonly property bool active: Backend.gpuMode === modelData.key
                            readonly property color roleContainer: Theme.color.primaryContainer
                            readonly property color roleOnContainer: Theme.color.onPrimaryContainerColor
                            readonly property color roleAccent: Theme.color.primary

                            color: muxTile.active ? muxTile.roleContainer : Theme.color.surfaceContainerHigh
                            border.width: muxTile.active ? 2 : 1
                            border.color: muxTile.active ? muxTile.roleAccent : (muxRipple.containsMouse ? muxTile.roleAccent : Theme.color.outlineVariant)
                            scale: muxRipple.pressed ? 0.975 : (muxRipple.containsMouse ? 1.015 : 1.0)

                            Behavior on color { ColorAnimation { duration: 200; easing.type: Easing.OutCubic } }
                            Behavior on border.color { ColorAnimation { duration: 180; easing.type: Easing.OutCubic } }
                            Behavior on scale { NumberAnimation { duration: 140; easing.type: Easing.OutCubic } }

                            Ripple {
                                id: muxRipple
                                anchors.fill: parent
                                clipRadius: 18
                                rippleColor: muxTile.roleAccent
                                onClicked: {
                                    if (!muxTile.active) page.requestMuxSwitch(modelData.code, modelData.title)
                                }
                            }

                            ColumnLayout {
                                anchors.fill: parent
                                anchors.margins: 14
                                spacing: 6

                                RowLayout {
                                    Layout.fillWidth: true
                                    Text {
                                        text: modelData.icon
                                        font.family: Theme.iconFont.name
                                        font.pixelSize: 20
                                        color: muxTile.active ? muxTile.roleAccent : Theme.color.onSurfaceVariantColor
                                    }
                                    Text {
                                        text: modelData.title
                                        color: muxTile.active ? muxTile.roleOnContainer : Theme.color.onSurfaceColor
                                        font.pixelSize: 14
                                        font.weight: Font.Bold
                                        Layout.fillWidth: true
                                    }
                                    Text {
                                        visible: muxTile.active
                                        text: "当前"
                                        color: muxTile.roleAccent
                                        font.pixelSize: 11
                                        font.weight: Font.Bold
                                    }
                                }

                                Text {
                                    text: modelData.desc
                                    color: muxTile.active ? muxTile.roleOnContainer : Theme.color.onSurfaceVariantColor
                                    opacity: muxTile.active ? 0.88 : 1.0
                                    font.pixelSize: 11
                                    wrapMode: Text.WordWrap
                                    Layout.fillWidth: true
                                }
                            }
                        }
                    }
                }
            }
        }

        // === Card 2: Battery Health & Power Management ===
        Card {
            type: "elevated"
            radius: 24
            padding: 20
            Layout.fillWidth: true
            Layout.leftMargin: 24
            Layout.rightMargin: 24
            Layout.preferredHeight: batCol.implicitHeight + 40

            ColumnLayout {
                id: batCol
                anchors.left: parent.left
                anchors.right: parent.right
                spacing: 14

                ColumnLayout {
                    spacing: 2
                    Text { text: "电池养护与电源管理"; color: Theme.color.onSurfaceColor; font.pixelSize: 17; font.weight: Font.Bold }
                    Text { text: "当前电量 " + Backend.batteryPercent + "% · " + (Backend.chargeMode ? "适配器供电" : (Backend.acOnline ? "USB供电" : "电池供电")); color: Theme.color.onSurfaceVariantColor; font.pixelSize: 12 }
                }

                GridLayout {
                    Layout.fillWidth: true
                    columns: 3
                    columnSpacing: 12

                    Repeater {
                        model: [
                            { key: "Standard", code: "standard", title: "标准充满 (100%)", desc: "充满至 100%，适合经常携带外出", icon: "battery_full" },
                            { key: "Balanced", code: "balanced", title: "均衡养护", desc: "智能调节充放电区间，平衡续航与寿命", icon: "battery_5_bar" },
                            { key: "LongLife", code: "long-life", title: "长寿命模式", desc: "长期插电办公/游戏推荐，延缓电池老化", icon: "favorite" }
                        ]
                        delegate: Rectangle {
                            Layout.fillWidth: true
                            implicitHeight: 88
                            radius: 18
                            readonly property bool active: Backend.batteryHealth === modelData.key
                            color: active ? Theme.color.primaryContainer : Theme.color.surfaceContainerHigh
                            border.width: active ? 2 : 1
                            border.color: active ? Theme.color.primary : (batRipple.containsMouse ? Theme.color.primary : Theme.color.outlineVariant)
                            scale: batRipple.pressed ? 0.975 : (batRipple.containsMouse ? 1.015 : 1.0)

                            Behavior on color { ColorAnimation { duration: 200; easing.type: Easing.OutCubic } }
                            Behavior on border.color { ColorAnimation { duration: 180; easing.type: Easing.OutCubic } }
                            Behavior on scale { NumberAnimation { duration: 140; easing.type: Easing.OutCubic } }

                            Ripple {
                                id: batRipple
                                anchors.fill: parent
                                clipRadius: 18
                                rippleColor: Theme.color.primary
                                onClicked: Backend.setBatteryHealth(modelData.code)
                            }

                            ColumnLayout {
                                anchors.fill: parent
                                anchors.margins: 14
                                spacing: 4

                                RowLayout {
                                    Layout.fillWidth: true
                                    Text {
                                        text: modelData.icon
                                        font.family: Theme.iconFont.name
                                        font.pixelSize: 18
                                        color: active ? Theme.color.primary : Theme.color.onSurfaceVariantColor
                                    }
                                    Text {
                                        text: modelData.title
                                        color: active ? Theme.color.onPrimaryContainerColor : Theme.color.onSurfaceColor
                                        font.pixelSize: 13
                                        font.weight: Font.Bold
                                        Layout.fillWidth: true
                                    }
                                }
                                Text {
                                    text: modelData.desc
                                    color: active ? Theme.color.onPrimaryContainerColor : Theme.color.onSurfaceVariantColor
                                    font.pixelSize: 11
                                    wrapMode: Text.WordWrap
                                    Layout.fillWidth: true
                                }
                            }
                        }
                    }
                }

                Rectangle { Layout.fillWidth: true; height: 1; color: Theme.color.outlineVariant }

                RowLayout {
                    Layout.fillWidth: true
                    ColumnLayout {
                        Layout.fillWidth: true; spacing: 1
                        Text { Layout.fillWidth: true; text: "关机 USB 对外充电"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium }
                        Text { Layout.fillWidth: true; text: "同步写入 EC 与 BIOS SMI，关机后继续为外设充电"; color: Theme.color.onSurfaceVariantColor; font.pixelSize: 11 }
                    }
                    Switch {
                        autoToggle: false
                        checked: Backend.usbCharging
                        onToggled: function(next) { Backend.setUsbCharging(next) }
                    }
                }

                Rectangle { Layout.fillWidth: true; height: 1; color: Theme.color.outlineVariant }

                RowLayout {
                    Layout.fillWidth: true
                    ColumnLayout {
                        Layout.fillWidth: true; spacing: 1
                        Text { Layout.fillWidth: true; text: "通电 / 开盖自动开机"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium }
                        Text { Layout.fillWidth: true; text: "接入电源适配器或掀开屏幕时自动启动系统"; color: Theme.color.onSurfaceVariantColor; font.pixelSize: 11 }
                    }
                    Switch {
                        autoToggle: false
                        checked: Backend.autoPowerOn
                        onToggled: function(next) { Backend.setAutoPowerOn(next) }
                    }
                }

                Rectangle { Layout.fillWidth: true; height: 1; color: Theme.color.outlineVariant }

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 10
                    ColumnLayout {
                        Layout.fillWidth: true; spacing: 1
                        Text { Layout.fillWidth: true; text: "关机查看电量保持"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium }
                        Text { Layout.fillWidth: true; text: "关机后允许轻按按键查看电量，超时后 EC 深度休眠"; color: Theme.color.onSurfaceVariantColor; font.pixelSize: 11 }
                    }

                    RowLayout {
                        visible: opacity > 0.01
                        opacity: Backend.ecSleepEnabled ? 1.0 : 0.0
                        Behavior on opacity { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
                        spacing: 6
                        Repeater {
                            model: [1, 3, 7, 14, 30, 60]
                            delegate: Chip {
                                type: "filter"
                                autoToggle: false
                                text: modelData + "天"
                                selected: Backend.ecSleepDays === modelData
                                onClicked: Backend.setEcSleep(true, modelData)
                            }
                        }
                    }

                    Switch {
                        autoToggle: false
                        checked: Backend.ecSleepEnabled
                        onToggled: function(next) { Backend.setEcSleep(next, Backend.ecSleepDays > 0 ? Backend.ecSleepDays : 3) }
                    }
                }
            }
        }

        // === Card 2.5: Keyboard & Hardware Device Toggles (matching official Page 3) ===
        Card {
            type: "elevated"
            radius: 24
            padding: 20
            Layout.fillWidth: true
            Layout.leftMargin: 24
            Layout.rightMargin: 24
            Layout.preferredHeight: keyCol.implicitHeight + 40

            ColumnLayout {
                id: keyCol
                anchors.left: parent.left
                anchors.right: parent.right
                spacing: 12

                ColumnLayout {
                    spacing: 2
                    Text { text: "键盘与外设快捷开关"; color: Theme.color.onSurfaceColor; font.pixelSize: 16; font.weight: Font.Bold }
                    Text { text: "通过硬件 MCU 与系统原生接口一键控制键盘锁、触摸板、蓝牙、摄像头及数字键盘"; color: Theme.color.onSurfaceVariantColor; font.pixelSize: 12 }
                }

                RowLayout {
                    Layout.fillWidth: true
                    ColumnLayout {
                        Layout.fillWidth: true; spacing: 1
                        Text { Layout.fillWidth: true; text: "Win 键硬件锁"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium }
                        Text { Layout.fillWidth: true; text: "禁用 Windows 键，防止游戏中误切回桌面"; color: Theme.color.onSurfaceVariantColor; font.pixelSize: 11 }
                    }
                    Switch {
                        autoToggle: false
                        checked: Backend.winKeyLocked
                        onToggled: function(next) { Backend.setWinKeyLock(next) }
                    }
                }

                Rectangle { Layout.fillWidth: true; height: 1; color: Theme.color.outlineVariant }

                RowLayout {
                    Layout.fillWidth: true
                    ColumnLayout {
                        Layout.fillWidth: true; spacing: 1
                        Text { Layout.fillWidth: true; text: "Fn 键硬件锁"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium }
                        Text { Layout.fillWidth: true; text: "锁定顶部 F1–F12 功能键模式"; color: Theme.color.onSurfaceVariantColor; font.pixelSize: 11 }
                    }
                    Switch {
                        autoToggle: false
                        checked: Backend.fnKeyLocked
                        onToggled: function(next) { Backend.setFnKeyLock(next) }
                    }
                }

                Rectangle { Layout.fillWidth: true; height: 1; color: Theme.color.outlineVariant }

                RowLayout {
                    Layout.fillWidth: true
                    ColumnLayout {
                        Layout.fillWidth: true; spacing: 1
                        Text { Layout.fillWidth: true; text: "数字键盘锁定（NumLock）"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium }
                        Text { Layout.fillWidth: true; text: "快速切换右侧数字小键盘输入状态"; color: Theme.color.onSurfaceVariantColor; font.pixelSize: 11 }
                    }
                    Switch {
                        autoToggle: false
                        checked: Backend.numLockEnabled
                        onToggled: function(next) { Backend.setNumLockEnabled(next) }
                    }
                }

                Rectangle { Layout.fillWidth: true; height: 1; color: Theme.color.outlineVariant }

                RowLayout {
                    Layout.fillWidth: true
                    ColumnLayout {
                        Layout.fillWidth: true; spacing: 1
                        Text { Layout.fillWidth: true; text: "触摸板开关"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium }
                        Text {
                            Layout.fillWidth: true
                            text: Backend.touchpadAvailable
                                ? "启用或禁用精确式触摸板"
                                : "当前未检测到可用触摸板控制接口"
                            color: Theme.color.onSurfaceVariantColor
                            font.pixelSize: 11
                        }
                    }
                    Switch {
                        autoToggle: false
                        enabled: Backend.touchpadAvailable
                        checked: Backend.touchpadEnabled
                        onToggled: function(next) { Backend.setTouchpadEnabled(next) }
                    }
                }

                Rectangle { Layout.fillWidth: true; height: 1; color: Theme.color.outlineVariant }

                RowLayout {
                    Layout.fillWidth: true
                    ColumnLayout {
                        Layout.fillWidth: true; spacing: 1
                        Text { Layout.fillWidth: true; text: "蓝牙开关"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium }
                        Text {
                            Layout.fillWidth: true
                            text: Backend.bluetoothAvailable
                                ? "通过系统原生无线电接口开关本机蓝牙模块"
                                : "当前未检测到蓝牙适配器"
                            color: Theme.color.onSurfaceVariantColor
                            font.pixelSize: 11
                        }
                    }
                    Switch {
                        autoToggle: false
                        enabled: Backend.bluetoothAvailable
                        checked: Backend.bluetoothEnabled
                        onToggled: function(next) { Backend.setBluetoothEnabled(next) }
                    }
                }

                Rectangle { Layout.fillWidth: true; height: 1; color: Theme.color.outlineVariant }

                RowLayout {
                    Layout.fillWidth: true
                    ColumnLayout {
                        Layout.fillWidth: true; spacing: 1
                        Text { Layout.fillWidth: true; text: "网络摄像头"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium }
                        Text {
                            Layout.fillWidth: true
                            text: Backend.cameraAvailable
                                ? "启用或禁用本机摄像头硬件"
                                : "当前未检测到可用摄像头设备"
                            color: Theme.color.onSurfaceVariantColor
                            font.pixelSize: 11
                        }
                    }
                    Switch {
                        autoToggle: false
                        enabled: Backend.cameraAvailable
                        checked: Backend.cameraEnabled
                        onToggled: function(next) { Backend.setCameraEnabled(next) }
                    }
                }
            }
        }

        // === Card 2.8: App Startup & Background Behavior ===
        Card {
            type: "elevated"
            radius: 24
            padding: 20
            Layout.fillWidth: true
            Layout.leftMargin: 24
            Layout.rightMargin: 24
            Layout.preferredHeight: appBehaviorCol.implicitHeight + 40

            ColumnLayout {
                id: appBehaviorCol
                anchors.left: parent.left
                anchors.right: parent.right
                spacing: 12

                ColumnLayout {
                    spacing: 2
                    Text { text: "应用与后台行为"; color: Theme.color.onSurfaceColor; font.pixelSize: 16; font.weight: Font.Bold }
                    Text { text: "控制登录自启动驻留托盘及系统快捷键浮窗提示"; color: Theme.color.onSurfaceVariantColor; font.pixelSize: 12 }
                }

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 12
                    ColumnLayout {
                        Layout.fillWidth: true; spacing: 1
                        Text { Layout.fillWidth: true; text: "开机后台自启动"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium }
                        Text {
                            Layout.fillWidth: true
                            text: "登录系统时自动在后台静默启动，不弹出主窗口"
                            color: Theme.color.onSurfaceVariantColor
                            font.pixelSize: 11
                            wrapMode: Text.WordWrap
                        }
                    }
                    Switch {
                        autoToggle: false
                        checked: Backend.autoStartEnabled
                        onToggled: function(next) { Backend.setAutoStartEnabled(next) }
                    }
                }

                Rectangle { Layout.fillWidth: true; height: 1; color: Theme.color.outlineVariant }

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 12
                    ColumnLayout {
                        Layout.fillWidth: true; spacing: 1
                        Text { Layout.fillWidth: true; text: "状态切换浮窗提示（OSD）"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium }
                        Text {
                            Layout.fillWidth: true
                            text: "切换性能模式、一键强冷、触摸板或数字键盘时弹出极简浮窗；关闭后将停止对应状态监听与轮询"
                            color: Theme.color.onSurfaceVariantColor
                            font.pixelSize: 11
                            wrapMode: Text.WordWrap
                        }
                    }
                    Switch {
                        autoToggle: false
                        checked: Backend.osdEnabled
                        onToggled: function(next) { Backend.setOsdEnabled(next) }
                    }
                }
            }
        }

        // === Card 3: Material You Dynamic Theme Customizer ===
        Card {
            type: "elevated"
            radius: 24
            padding: 20
            Layout.fillWidth: true
            Layout.leftMargin: 24
            Layout.rightMargin: 24
            Layout.preferredHeight: themeCol.implicitHeight + 40

            ColumnLayout {
                id: themeCol
                anchors.left: parent.left
                anchors.right: parent.right
                spacing: 12

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 12
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 2
                        Text { Layout.fillWidth: true; text: "Material You 多彩主题"; color: Theme.color.onSurfaceColor; font.pixelSize: 16; font.weight: Font.Bold }
                        Text { Layout.fillWidth: true; text: "由 Google material-color-utilities 实时生成全套 MD3 和谐色阶"; color: Theme.color.onSurfaceVariantColor; font.pixelSize: 12 }
                    }

                    Switch {
                        autoToggle: false
                        checked: StyleManager.isDarkTheme
                        text: StyleManager.isDarkTheme ? "深色模式" : "浅色模式"
                        onToggled: function(next) { StyleManager.isDarkTheme = next }
                    }

                    Button {
                        text: page.showColorStudio ? "收起 HCT 调色" : "高级 HCT 调色"
                        icon: "palette"
                        type: "filledTonal"
                        onClicked: page.showColorStudio = !page.showColorStudio
                    }
                }

                Item {
                    Layout.fillWidth: true
                    clip: true
                    visible: Layout.preferredHeight > 1
                    Layout.preferredHeight: page.showColorStudio && colorPickerLoader.item ? colorPickerLoader.item.implicitHeight : 0
                    opacity: page.showColorStudio ? 1.0 : 0.0
                    Behavior on Layout.preferredHeight { NumberAnimation { duration: 260; easing.type: Easing.OutCubic } }
                    Behavior on opacity { NumberAnimation { duration: 200; easing.type: Easing.OutCubic } }

                    Loader {
                        id: colorPickerLoader
                        width: parent.width
                        active: page.showColorStudio || parent.Layout.preferredHeight > 1
                        sourceComponent: Component {
                            ColorPicker {
                                width: colorPickerLoader.width
                                asSeedColor: true
                                hueText: "色相 (Hue)"
                                chromaText: "色度 (Chroma)"
                                toneText: "明度 (Tone)"
                            }
                        }
                    }
                }
            }
        }

        // === Card 4: Hardware Info & Collapsible Diagnostics Log ===
        Card {
            type: "elevated"
            radius: 24
            padding: 20
            Layout.fillWidth: true
            Layout.leftMargin: 24
            Layout.rightMargin: 24
            Layout.bottomMargin: 24
            Layout.preferredHeight: infoCol.implicitHeight + 40

            ColumnLayout {
                id: infoCol
                anchors.left: parent.left
                anchors.right: parent.right
                spacing: 14

                RowLayout {
                    Layout.fillWidth: true
                    Text { text: "硬件信息与运行日志"; color: Theme.color.onSurfaceColor; font.pixelSize: 16; font.weight: Font.Bold; Layout.fillWidth: true }
                    Button {
                        text: page.showLogs ? "收起日志" : ("运行日志 (" + Backend.log.length + ")")
                        icon: "terminal"
                        type: "outlined"
                        onClicked: page.showLogs = !page.showLogs
                    }
                }

                GridLayout {
                    Layout.fillWidth: true
                    columns: 3
                    columnSpacing: 14
                    rowSpacing: 10

                    Repeater {
                        model: [
                            { label: "EC 固件版本", val: Backend.ecVersion || "--" },
                            { label: "主板 SSID", val: Backend.ssid || "--" },
                            { label: "硬件阶段 / SKU", val: (Backend.phase || "--") + " / SKU " + Backend.skuId },
                            { label: "硬件驱动状态", val: Backend.ready ? "核心运行正常" : "初始化中" },
                            { label: "风扇上限 (CPU / GPU)", val: Backend.cpuFanMax + " / " + Backend.gpuFanMax + " RPM" },
                            { label: "独立显卡", val: Backend.gpuAvailable && Backend.gpuName.length > 0 ? Backend.gpuName : (Backend.dGpuOnline ? "在线" : "未检测到") }
                        ]
                        delegate: Rectangle {
                            Layout.fillWidth: true
                            implicitHeight: 56
                            radius: 14
                            color: Theme.color.surfaceContainerHigh

                            ColumnLayout {
                                anchors.fill: parent
                                anchors.leftMargin: 14
                                anchors.rightMargin: 14
                                anchors.topMargin: 8
                                anchors.bottomMargin: 8
                                spacing: 2
                                Text { text: modelData.label; color: Theme.color.onSurfaceVariantColor; font.pixelSize: 11 }
                                Text {
                                    text: modelData.val
                                    color: Theme.color.onSurfaceColor
                                    font.pixelSize: 13
                                    font.weight: Font.DemiBold
                                    elide: Text.ElideRight
                                    Layout.fillWidth: true
                                }
                            }
                        }
                    }
                }

                Item {
                    Layout.fillWidth: true
                    clip: true
                    visible: Layout.preferredHeight > 1
                    Layout.preferredHeight: page.showLogs && logLoader.item ? logLoader.item.implicitHeight : 0
                    opacity: page.showLogs ? 1.0 : 0.0
                    Behavior on Layout.preferredHeight { NumberAnimation { duration: 260; easing.type: Easing.OutCubic } }
                    Behavior on opacity { NumberAnimation { duration: 200; easing.type: Easing.OutCubic } }

                    Loader {
                        id: logLoader
                        width: parent.width
                        active: page.showLogs || parent.Layout.preferredHeight > 1
                        sourceComponent: Component {
                            ColumnLayout {
                                width: logLoader.width
                                spacing: 8

                                Rectangle {
                                    Layout.fillWidth: true
                                    implicitHeight: 150
                                    radius: 14
                                    color: Theme.color.surfaceContainerLowest
                                    border.width: 1
                                    border.color: Theme.color.outlineVariant
                                    clip: true

                                    ListView {
                                        anchors.fill: parent
                                        anchors.margins: 10
                                        model: Backend.log
                                        spacing: 4
                                        delegate: Text {
                                            text: modelData
                                            color: modelData.indexOf("[ERROR]") >= 0 ? Theme.color.error : Theme.color.onSurfaceVariantColor
                                            font.family: Qt.platform.os === "windows" ? "Consolas" : "monospace"
                                            font.pixelSize: 11
                                            wrapMode: Text.WrapAnywhere
                                            width: ListView.view.width
                                        }
                                    }
                                }

                                RowLayout {
                                    Layout.fillWidth: true
                                    Item { Layout.fillWidth: true }
                                    Button {
                                        text: "清空日志"
                                        type: "text"
                                        onClicked: Backend.clearLog()
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
