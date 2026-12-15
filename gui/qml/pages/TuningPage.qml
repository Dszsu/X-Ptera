import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import md3.Core
import "../md3"

Controls.ScrollView {
    id: page
    clip: true
    contentWidth: availableWidth

    property int draftSpl: 65
    property int draftSppt: 65
    property int draftFppt: 85
    property int draftTjmax: 95
    property bool draftTjmaxEnabled: false
    property bool powerDirty: false
    property bool dismissedOfficialHint: false
    property var draftFanCurve: []
    property bool fanDirty: false

    readonly property bool tuningEnabled: Backend.mode === "Custom"

    function modeDisplayName(m) {
        if (m === "Quiet") return "静音模式"
        if (m === "Balanced") return "均衡模式"
        if (m === "Performance") return "狂暴模式"
        if (m === "QuietBattery") return "离电静音"
        if (m === "BalancedBattery") return "离电均衡"
        return "非自定义模式"
    }

    onTuningEnabledChanged: {
        if (!tuningEnabled) {
            powerDirty = false
            fanDirty = false
        }
    }

    // Dynamically adapt slider bounds to EC 01.09 firmware limits:
    // - 0x9CFB Custom AC table clamps SPL >= 25W, sPPT >= 25W, fPPT >= 30W
    // - 0x9C78 EC overheat emergency power-off threshold is active only when >= 86°C (<= 85°C ignored)
    readonly property int splMax: Math.min(200, Math.max(120, Math.ceil((Backend.spl + 10) / 10) * 10))
    readonly property int spptMax: Math.min(200, Math.max(140, Math.ceil((Backend.sppt + 10) / 10) * 10))
    readonly property int fpptMax: Math.min(200, Math.max(160, Math.ceil((Backend.fppt + 10) / 10) * 10))
    readonly property int tjmaxMin: 86
    readonly property int tjmaxMax: 105

    function syncFromBackend() {
        if (!powerDirty) {
            if (!splSlider.pressed) draftSpl = Math.max(25, Math.min(splMax, Backend.spl || 65))
            if (!spptSlider.pressed) draftSppt = Math.max(Math.max(25, draftSpl), Math.min(spptMax, Backend.sppt || draftSpl))
            if (!fpptSlider.pressed) draftFppt = Math.max(Math.max(30, draftSppt), Math.min(fpptMax, Backend.fppt || draftSppt))
            if (!tjmaxSlider.pressed) {
                var rawTj = Backend.tjmax
                draftTjmax = (rawTj >= tjmaxMin && rawTj <= tjmaxMax) ? rawTj : 95
            }
            draftTjmaxEnabled = Backend.tjmaxEnabled
        }

        if (!fanDirty && Backend.fanCurve && Backend.fanCurve.length === 10) {
            var copy = []
            for (var i = 0; i < 10; ++i) {
                var r = Backend.fanCurve[i]
                copy.push({
                    cpu_speed: r.cpu_speed,
                    gpu_speed: r.gpu_speed,
                    cpu_down: r.cpu_down,
                    cpu_up: r.cpu_up,
                    gpu_down: r.gpu_down,
                    gpu_up: r.gpu_up
                })
            }
            draftFanCurve = copy
        }
    }

    Component.onCompleted: syncFromBackend()

    Connections {
        target: Backend
        function onSettingsChanged() { page.syncFromBackend() }
        function onDiagnosticsChanged() {
            if (!Backend.officialAppRunning) {
                page.dismissedOfficialHint = false
            }
        }
    }

    ColumnLayout {
        width: page.availableWidth
        spacing: 14
        FastWheelHandler { flickable: page.contentItem }

        // Hint 1: Official ControlCenter background process contention notice
        Rectangle {
            readonly property bool conflictVisible: Backend.officialAppRunning && !page.dismissedOfficialHint
            visible: opacity > 0.01
            opacity: conflictVisible ? 1.0 : 0.0
            clip: true
            Layout.fillWidth: true
            Layout.leftMargin: 24
            Layout.rightMargin: 24
            Layout.topMargin: conflictVisible ? 6 : 0
            Layout.preferredHeight: conflictVisible ? (conflictRow.implicitHeight + 16) : 0
            radius: 18
            color: Theme.color.secondaryContainer

            Behavior on opacity { NumberAnimation { duration: 200; easing.type: Easing.OutCubic } }
            Behavior on Layout.preferredHeight { NumberAnimation { duration: 240; easing.type: Easing.OutCubic } }
            Behavior on color { ColorAnimation { duration: 240; easing.type: Easing.OutCubic } }

            RowLayout {
                id: conflictRow
                anchors.fill: parent
                anchors.margins: 8
                anchors.leftMargin: 14
                anchors.rightMargin: 10
                spacing: 12

                Text {
                    text: "error"
                    font.family: Theme.iconFont.name
                    font.pixelSize: 18
                    color: Theme.color.onSecondaryContainerColor
                }

                Text {
                    Layout.fillWidth: true
                    text: "检测到官方控制台正在后台运行：双方共用 EC 通道且官方不从 EC 回读设置，同时运行可能互相覆盖或串档，建议退出后再调校。"
                    color: Theme.color.onSecondaryContainerColor
                    font.pixelSize: 12
                    wrapMode: Text.WordWrap
                }

                Button {
                    text: "知道了"
                    type: "text"
                    implicitHeight: 32
                    onClicked: page.dismissedOfficialHint = true
                }
            }
        }

        // Context notice banner with smooth animated expand/collapse when toggling Custom Mode
        Rectangle {
            readonly property bool bannerVisible: Backend.mode !== "Custom"
            visible: opacity > 0.01
            opacity: bannerVisible ? 1.0 : 0.0
            clip: true
            Layout.fillWidth: true
            Layout.leftMargin: 24
            Layout.rightMargin: 24
            Layout.topMargin: (bannerVisible && !(Backend.officialAppRunning && !page.dismissedOfficialHint)) ? 6 : 0
            Layout.preferredHeight: bannerVisible ? (bannerRow.implicitHeight + 18) : 0
            radius: 18
            color: Theme.color.tertiaryContainer

            Behavior on opacity { NumberAnimation { duration: 200; easing.type: Easing.OutCubic } }
            Behavior on Layout.preferredHeight { NumberAnimation { duration: 240; easing.type: Easing.OutCubic } }
            Behavior on color { ColorAnimation { duration: 240; easing.type: Easing.OutCubic } }

            RowLayout {
                id: bannerRow
                anchors.fill: parent
                anchors.margins: 9
                anchors.leftMargin: 14
                anchors.rightMargin: 14
                spacing: 12

                Text {
                    text: "info"
                    font.family: Theme.iconFont.name
                    font.pixelSize: 20
                    color: Theme.color.onTertiaryContainerColor
                }

                Text {
                    Layout.fillWidth: true
                    text: Backend.chargeMode
                        ? ("当前处于「" + page.modeDisplayName(Backend.mode) + "」，下方为当前模式预设风扇曲线只读预览（功耗墙数值为自定义模式预设寄存器），调校已禁用；切至「自定义模式」将自动载入自定义参数。")
                        : (Backend.acOnline
                            ? "当前外接电源未达到直流全功率供电（如 PD 充电），硬件仅允许静音 / 均衡模式，性能调校已禁用；接入原装直流电源后可启用自定义调校。"
                            : "当前为电池供电，硬件仅允许静音 / 均衡模式，性能调校已禁用；接入原装直流电源后可启用自定义调校。")
                    color: Theme.color.onTertiaryContainerColor
                    font.pixelSize: 12
                    wrapMode: Text.WordWrap
                }

                Button {
                    visible: Backend.chargeMode
                    text: "切至自定义模式"
                    icon: "tune"
                    type: "filled"
                    onClicked: Backend.setPerformanceMode("custom")
                }
            }
        }

        // === Card 1: CPU Power & Thermal Limits ===
        Card {
            type: "elevated"
            radius: 22
            padding: 16
            enabled: page.tuningEnabled
            opacity: page.tuningEnabled ? 1.0 : 0.45
            Behavior on opacity { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
            Layout.fillWidth: true
            Layout.leftMargin: 24
            Layout.rightMargin: 24
            Layout.topMargin: (Backend.mode === "Custom" && !(Backend.officialAppRunning && !page.dismissedOfficialHint)) ? 6 : 0
            Layout.preferredHeight: powerCol.implicitHeight + 32

            ColumnLayout {
                id: powerCol
                anchors.left: parent.left
                anchors.right: parent.right
                spacing: 12

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 10

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 2
                        Text {
                            Layout.fillWidth: true
                            text: "CPU 功耗墙与 TjMax 温度上限"
                            color: Theme.color.onSurfaceColor
                            font.pixelSize: 16
                            font.weight: Font.Bold
                        }
                        Text {
                            Layout.fillWidth: true
                            text: "EC 固件下限 SPL/sPPT ≥ 25W、fPPT ≥ 30W，拖动时自动维持 SPL ≤ sPPT ≤ fPPT"
                            color: Theme.color.onSurfaceVariantColor
                            font.pixelSize: 12
                        }
                    }

                    RowLayout {
                        spacing: 8
                        Chip {
                            text: "低噪 35W"
                            icon: "eco"
                            type: "assist"
                            onClicked: { page.draftSpl = 35; page.draftSppt = 45; page.draftFppt = 55; page.powerDirty = true }
                        }
                        Chip {
                            text: "均衡 55W"
                            icon: "balance"
                            type: "assist"
                            onClicked: { page.draftSpl = 50; page.draftSppt = 55; page.draftFppt = 70; page.powerDirty = true }
                        }
                        Chip {
                            text: "还原 EC 当前"
                            icon: "history"
                            type: "assist"
                            onClicked: {
                                page.powerDirty = false
                                page.syncFromBackend()
                            }
                        }
                    }
                }

                GridLayout {
                    Layout.fillWidth: true
                    columns: 3
                    columnSpacing: 22

                    // SPL
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 4
                        RowLayout {
                            Layout.fillWidth: true
                            Text { text: "SPL 持续功耗"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium; Layout.fillWidth: true }
                            Rectangle {
                                radius: 10; color: Theme.color.primaryContainer
                                implicitHeight: 24; implicitWidth: splVal.implicitWidth + 14
                                Text { id: splVal; anchors.centerIn: parent; text: page.draftSpl + " W"; color: Theme.color.onPrimaryContainerColor; font.pixelSize: 12; font.weight: Font.Bold }
                            }
                        }
                        Slider {
                            id: splSlider
                            Layout.fillWidth: true
                            controlled: true
                            from: 25; to: page.splMax; stepSize: 1; snapMode: true
                            value: page.draftSpl
                            onMovedTo: function(v) {
                                page.draftSpl = Math.round(v)
                                if (page.draftSppt < page.draftSpl) page.draftSppt = page.draftSpl
                                if (page.draftFppt < Math.max(30, page.draftSppt)) page.draftFppt = Math.max(30, page.draftSppt)
                                page.powerDirty = true
                            }
                        }
                    }

                    // sPPT
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 4
                        RowLayout {
                            Layout.fillWidth: true
                            Text { text: "sPPT 慢速短时"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium; Layout.fillWidth: true }
                            Rectangle {
                                radius: 10; color: Theme.color.primaryContainer
                                implicitHeight: 24; implicitWidth: spptVal.implicitWidth + 14
                                Text { id: spptVal; anchors.centerIn: parent; text: page.draftSppt + " W"; color: Theme.color.onPrimaryContainerColor; font.pixelSize: 12; font.weight: Font.Bold }
                            }
                        }
                        Slider {
                            id: spptSlider
                            Layout.fillWidth: true
                            controlled: true
                            accentColor: Theme.color.primary
                            from: 25; to: page.spptMax; stepSize: 1; snapMode: true
                            value: page.draftSppt
                            onMovedTo: function(v) {
                                page.draftSppt = Math.round(v)
                                if (page.draftSpl > page.draftSppt) page.draftSpl = page.draftSppt
                                if (page.draftFppt < Math.max(30, page.draftSppt)) page.draftFppt = Math.max(30, page.draftSppt)
                                page.powerDirty = true
                            }
                        }
                    }

                    // fPPT
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 4
                        RowLayout {
                            Layout.fillWidth: true
                            Text { text: "fPPT 瞬时爆发"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium; Layout.fillWidth: true }
                            Rectangle {
                                radius: 10; color: Theme.color.primaryContainer
                                implicitHeight: 24; implicitWidth: fpptVal.implicitWidth + 14
                                Text { id: fpptVal; anchors.centerIn: parent; text: page.draftFppt + " W"; color: Theme.color.onPrimaryContainerColor; font.pixelSize: 12; font.weight: Font.Bold }
                            }
                        }
                        Slider {
                            id: fpptSlider
                            Layout.fillWidth: true
                            controlled: true
                            accentColor: Theme.color.primary
                            from: 30; to: page.fpptMax; stepSize: 1; snapMode: true
                            value: page.draftFppt
                            onMovedTo: function(v) {
                                page.draftFppt = Math.round(v)
                                if (page.draftSppt > page.draftFppt) page.draftSppt = page.draftFppt
                                if (page.draftSpl > page.draftSppt) page.draftSpl = page.draftSppt
                                page.powerDirty = true
                            }
                        }
                    }
                }

                Rectangle { Layout.fillWidth: true; height: 1; color: Theme.color.outlineVariant }

                // EC overheat emergency power-off threshold (`EC[198]` + `EC[112] bit 4`, active >= 86°C)
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 4

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 18

                        Switch {
                            autoToggle: false
                            checked: page.draftTjmaxEnabled
                            text: "启用自定义 TjMax"
                            onToggled: function(next) {
                                page.draftTjmaxEnabled = next
                                page.powerDirty = true
                            }
                        }

                        Slider {
                            id: tjmaxSlider
                            Layout.fillWidth: true
                            controlled: true
                            accentColor: Theme.color.error
                            from: page.tjmaxMin; to: page.tjmaxMax; stepSize: 1; snapMode: true
                            value: page.draftTjmax
                            enabled: page.draftTjmaxEnabled
                            onMovedTo: function(v) {
                                page.draftTjmax = Math.round(v)
                                page.powerDirty = true
                            }
                        }

                        Rectangle {
                            radius: 10
                            color: page.draftTjmaxEnabled ? Theme.color.errorContainer : Theme.color.surfaceContainerHighest
                            Behavior on color { ColorAnimation { duration: 180; easing.type: Easing.OutCubic } }
                            implicitHeight: 26
                            implicitWidth: tjLbl.implicitWidth + 16
                            Text {
                                id: tjLbl
                                anchors.centerIn: parent
                                text: page.draftTjmax + " °C"
                                color: page.draftTjmaxEnabled ? Theme.color.onErrorContainerColor : Theme.color.onSurfaceVariantColor
                                font.pixelSize: 12
                                font.weight: Font.Bold
                            }
                        }
                    }

                    Text {
                        Layout.fillWidth: true
                        text: "EC 01.09 固件有效范围 86–105°C：CPU 温度持续达到设定 TjMax 时将由 EC 触发过热保护断电（关闭时默认 120°C），请结合负载谨慎设置。"
                        color: page.draftTjmaxEnabled ? Theme.color.error : Theme.color.onSurfaceVariantColor
                        font.pixelSize: 11
                        wrapMode: Text.WordWrap
                    }
                }

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 10
                    Item { Layout.fillWidth: true }

                    Button {
                        text: "重读硬件"
                        icon: "refresh"
                        type: "outlined"
                        onClicked: { page.powerDirty = false; page.fanDirty = false; Backend.refresh() }
                    }
                    Button {
                        text: page.powerDirty ? "应用功耗与 TjMax *" : "应用功耗与 TjMax"
                        icon: "check"
                        type: "filled"
                        onClicked: {
                            page.powerDirty = false
                            Backend.setPowerLimits(page.draftSpl, page.draftSppt, page.draftFppt, page.draftTjmax, page.draftTjmaxEnabled)
                        }
                    }
                }
            }
        }

        // === Card 2: Interactive 10-Step Fan Curve Editor ===
        Card {
            type: "elevated"
            radius: 22
            padding: 16
            enabled: page.tuningEnabled
            opacity: page.tuningEnabled ? 1.0 : 0.45
            Behavior on opacity { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
            Layout.fillWidth: true
            Layout.leftMargin: 24
            Layout.rightMargin: 24
            Layout.bottomMargin: 18
            Layout.preferredHeight: fanCol.implicitHeight + 32

            ColumnLayout {
                id: fanCol
                anchors.left: parent.left
                anchors.right: parent.right
                spacing: 10

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 12

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 2
                        Text {
                            Layout.fillWidth: true
                            text: "交互式风扇曲线（10 档）"
                            color: Theme.color.onSurfaceColor
                            font.pixelSize: 16
                            font.weight: Font.Bold
                        }
                        Text {
                            Layout.fillWidth: true
                            text: "直接上下拖动曲线节点（档位 1~9）调节各温度转速，虚线指示当前实时温度"
                            color: Theme.color.onSurfaceVariantColor
                            font.pixelSize: 12
                        }
                    }

                    SegmentedButton {
                        autoUpdate: false
                        buttons: [
                            { text: "CPU 风扇", icon: "memory", selected: fanCanvas.editTarget === 0 },
                            { text: "GPU 风扇", icon: "developer_board", selected: fanCanvas.editTarget === 1 },
                            { text: "双扇同步", icon: "link", selected: fanCanvas.editTarget === 2 }
                        ]
                        onClicked: function(idx) { fanCanvas.editTarget = idx }
                    }
                }

                // Hint 2: Malformed EC fan curve notice (e.g., official ControlCenter concurrent write race)
                Rectangle {
                    readonly property bool anomalyVisible: page.tuningEnabled && (Backend.fanCurveTempsMalformed || Backend.fanCurveSpeedsMalformed)
                    visible: opacity > 0.01
                    opacity: anomalyVisible ? 1.0 : 0.0
                    clip: true
                    Layout.fillWidth: true
                    Layout.preferredHeight: anomalyVisible ? (anomalyRow.implicitHeight + 14) : 0
                    radius: 14
                    color: Theme.color.errorContainer

                    Behavior on opacity { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
                    Behavior on Layout.preferredHeight { NumberAnimation { duration: 220; easing.type: Easing.OutCubic } }
                    Behavior on color { ColorAnimation { duration: 220; easing.type: Easing.OutCubic } }

                    RowLayout {
                        id: anomalyRow
                        anchors.fill: parent
                        anchors.margins: 7
                        anchors.leftMargin: 12
                        anchors.rightMargin: 10
                        spacing: 10

                        Text {
                            text: "error"
                            font.family: Theme.iconFont.name
                            font.pixelSize: 18
                            color: Theme.color.onErrorContainerColor
                        }

                        Text {
                            Layout.fillWidth: true
                            text: Backend.fanCurveAnomalyHint
                            color: Theme.color.onErrorContainerColor
                            font.pixelSize: 12
                            wrapMode: Text.WordWrap
                        }

                        Button {
                            text: "一键修复"
                            icon: "check"
                            type: "filledTonal"
                            implicitHeight: 34
                            onClicked: {
                                page.fanDirty = false
                                Backend.repairFanCurve(page.draftFanCurve)
                            }
                        }
                    }
                }

                Md3FanCurveCanvas {
                    id: fanCanvas
                    Layout.fillWidth: true
                    steps: page.draftFanCurve
                    allowPresetPadding: !page.tuningEnabled
                    cpuMaxRpm: Backend.cpuFanMax
                    gpuMaxRpm: Backend.gpuFanMax
                    liveCpuTemp: Backend.cpuTemperature
                    liveGpuTemp: Backend.gpuTemperature
                    onStepsModified: function(updated) {
                        page.draftFanCurve = updated
                        page.fanDirty = true
                    }
                }

                Rectangle { Layout.fillWidth: true; height: 1; color: Theme.color.outlineVariant }

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 10

                    Text {
                        text: "风扇响应灵敏度"
                        color: Theme.color.onSurfaceVariantColor
                        font.pixelSize: 13
                        font.weight: Font.Medium
                    }

                    SegmentedButton {
                        autoUpdate: false
                        buttons: [
                            { text: "默认", selected: Backend.fanSensitivity === "Default" },
                            { text: "灵敏", selected: Backend.fanSensitivity === "Fast" },
                            { text: "平缓", selected: Backend.fanSensitivity === "Slow" }
                        ]
                        onClicked: function(idx) {
                            var modes = ["default", "fast", "slow"]
                            Backend.setFanSensitivity(modes[idx])
                        }
                    }

                    Item { Layout.fillWidth: true }

                    Button {
                        text: "恢复默认曲线"
                        icon: "restart_alt"
                        type: "outlined"
                        onClicked: {
                            page.fanDirty = false
                            Backend.resetFanCurveDefault()
                        }
                    }

                    Button {
                        text: page.fanDirty ? "应用修改到 EC *" : "应用曲线到 EC"
                        icon: "check"
                        type: "filled"
                        onClicked: {
                            page.fanDirty = false
                            Backend.setFanCurve(page.draftFanCurve)
                        }
                    }
                }
            }
        }
    }
}
