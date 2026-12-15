import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import QtQuick.Shapes
import md3.Core
import "../md3"

Controls.ScrollView {
    id: page
    signal navigateTo(int pageIndex)

    clip: true
    contentWidth: availableWidth

    // High-contrast semantic colors for CPU (Warm Orange) vs GPU (Emerald Green)
    readonly property color cpuAccent: StyleManager.isDarkTheme ? "#FF7849" : "#EA580C"
    readonly property color gpuAccent: StyleManager.isDarkTheme ? "#22C55E" : "#059669"

    function thermalColor(temp) {
        if (temp <= 0) return Theme.color.outline
        if (temp < 55) return "#38BDF8"
        if (temp < 72) return "#34D399"
        if (temp < 85) return "#FBBF24"
        return "#F87171"
    }

    function gpuModeDisplay(m) {
        if (m === "Discrete") return "独显直连"
        if (m === "Hybrid") return "混合输出"
        if (m === "Integrated") return "仅核显"
        return m || "--"
    }

    function batteryHealthDisplay(m) {
        if (m === "Standard") return "标准充满"
        if (m === "Balanced") return "均衡养护"
        if (m === "LongLife") return "长寿命保护"
        return m || "--"
    }

    function isModeSelected(code) {
        var m = Backend.mode
        if (code === "quiet") return m === "Quiet" || m === "QuietBattery"
        if (code === "balanced") return m === "Balanced" || m === "BalancedBattery"
        if (code === "performance") return m === "Performance"
        if (code === "custom") return m === "Custom"
        return false
    }

    ColumnLayout {
        width: page.availableWidth
        spacing: 18
        FastWheelHandler { flickable: page.contentItem }

        // === Hero Card: Subtle Tonal MD3 Header + Quick Cool + 4-Mode Selector ===
        Rectangle {
            Layout.fillWidth: true
            Layout.leftMargin: 24
            Layout.rightMargin: 24
            Layout.topMargin: 6
            Layout.preferredHeight: heroCol.implicitHeight + 44
            radius: 28
            antialiasing: true
            color: Theme.color.surfaceContainerHigh
            border.width: 1
            border.color: Theme.color.outlineVariant
            Behavior on color { ColorAnimation { duration: 240; easing.type: Easing.OutCubic } }
            Behavior on border.color { ColorAnimation { duration: 240; easing.type: Easing.OutCubic } }

            ColumnLayout {
                id: heroCol
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.top: parent.top
                anchors.margins: 22
                spacing: 18

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 14

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 6

                        RowLayout {
                            spacing: 10
                            Text {
                                text: "机械革命 · 翼龙 16X"
                                color: Theme.color.onSurfaceColor
                                font.pixelSize: 22
                                font.weight: Font.Bold
                            }

                            // Colorful Adapter / USB / Battery Pill
                            Rectangle {
                                radius: 12
                                color: Backend.chargeMode ? Theme.color.primaryContainer : Theme.color.tertiaryContainer
                                implicitHeight: 26
                                implicitWidth: acRow.implicitWidth + 16
                                Row {
                                    id: acRow
                                    anchors.centerIn: parent
                                    spacing: 5
                                    Text {
                                        text: Backend.chargeMode ? "power" : (Backend.acOnline ? "usb" : "battery_std")
                                        font.family: Theme.iconFont.name
                                        font.pixelSize: 14
                                        color: Backend.chargeMode ? Theme.color.onPrimaryContainerColor : Theme.color.onTertiaryContainerColor
                                        anchors.verticalCenter: parent.verticalCenter
                                    }
                                    Text {
                                        text: (Backend.chargeMode ? "适配器供电" : (Backend.acOnline ? "USB供电" : "电池供电")) + " · " + Backend.batteryPercent + "%"
                                        color: Backend.chargeMode ? Theme.color.onPrimaryContainerColor : Theme.color.onTertiaryContainerColor
                                        font.pixelSize: 11
                                        font.weight: Font.DemiBold
                                        anchors.verticalCenter: parent.verticalCenter
                                    }
                                }
                            }

                            // Secondary GPU MUX Pill
                            Rectangle {
                                radius: 12
                                color: Theme.color.secondaryContainer
                                implicitHeight: 26
                                implicitWidth: muxRow.implicitWidth + 16
                                Row {
                                    id: muxRow
                                    anchors.centerIn: parent
                                    spacing: 5
                                    Text {
                                        text: "monitor"
                                        font.family: Theme.iconFont.name
                                        font.pixelSize: 14
                                        color: Theme.color.onSecondaryContainerColor
                                        anchors.verticalCenter: parent.verticalCenter
                                    }
                                    Text {
                                        text: page.gpuModeDisplay(Backend.gpuMode)
                                        color: Theme.color.onSecondaryContainerColor
                                        font.pixelSize: 11
                                        font.weight: Font.DemiBold
                                        anchors.verticalCenter: parent.verticalCenter
                                    }
                                }
                            }
                        }

                        Text {
                            Layout.fillWidth: true
                            text: (Backend.cpuName.length > 0 ? (Backend.cpuName + "  ·  ") : "")
                                  + (Backend.gpuAvailable && Backend.gpuName.length > 0 ? Backend.gpuName : (Backend.dGpuOnline ? "独立显卡在线" : "独显休眠"))
                                  + "  ·  EC " + (Backend.ecVersion || "--")
                            color: Theme.color.onSurfaceVariantColor
                            font.pixelSize: 12
                            elide: Text.ElideRight
                        }
                    }

                    // Prominent MD3 Quick Cool Button
                    Button {
                        text: Backend.quickCool ? "强冷运行中" : "一键强冷"
                        icon: "ac_unit"
                        type: Backend.quickCool ? "filled" : "filledTonal"
                        onClicked: Backend.setQuickCool(!Backend.quickCool)
                    }
                }

                // 4 Expressive Colorful MD3 Performance Mode Cards
                GridLayout {
                    Layout.fillWidth: true
                    columns: 4
                    columnSpacing: 12

                    Repeater {
                        model: [
                            { code: "quiet", title: "静音", sub: "低噪长续航", icon: "eco", needsAc: false },
                            { code: "balanced", title: "均衡", sub: "日常全能", icon: "balance", needsAc: false },
                            { code: "performance", title: "狂暴", sub: "满血游戏", icon: "bolt", needsAc: true },
                            { code: "custom", title: "自定义", sub: "功耗与曲线", icon: "tune", needsAc: true }
                        ]

                        delegate: Rectangle {
                            id: modeTile
                            Layout.fillWidth: true
                            implicitHeight: 86
                            radius: 20
                            readonly property bool selected: page.isModeSelected(modelData.code)
                            readonly property bool disabled: modelData.needsAc && !Backend.chargeMode

                            readonly property color roleContainer: Theme.color.primaryContainer
                            readonly property color roleOnContainer: Theme.color.onPrimaryContainerColor
                            readonly property color roleAccent: Theme.color.primary
                            readonly property color roleOnAccent: Theme.color.onPrimaryColor

                            opacity: disabled ? 0.42 : 1.0
                            scale: (!disabled && modeRipple.pressed) ? 0.97 : ((!disabled && modeRipple.containsMouse) ? 1.018 : 1.0)
                            color: selected ? roleContainer : Theme.color.surfaceContainerLow
                            border.width: selected ? 2 : 1
                            border.color: selected ? roleAccent : ((!disabled && modeRipple.containsMouse) ? roleAccent : Theme.color.outlineVariant)

                            Behavior on color { ColorAnimation { duration: 200; easing.type: Easing.OutCubic } }
                            Behavior on border.color { ColorAnimation { duration: 180; easing.type: Easing.OutCubic } }
                            Behavior on scale { NumberAnimation { duration: 140; easing.type: Easing.OutCubic } }

                            Ripple {
                                id: modeRipple
                                anchors.fill: parent
                                clipRadius: 20
                                enabled: !modeTile.disabled
                                rippleColor: modeTile.roleAccent
                                onClicked: Backend.setPerformanceMode(modelData.code)
                            }

                            RowLayout {
                                anchors.fill: parent
                                anchors.margins: 14
                                spacing: 12

                                Rectangle {
                                    width: 44
                                    height: 44
                                    radius: 14
                                    color: modeTile.selected ? modeTile.roleAccent : Theme.color.surfaceContainerHighest
                                    scale: modeTile.selected ? 1.05 : 1.0
                                    Behavior on color { ColorAnimation { duration: 200; easing.type: Easing.OutCubic } }
                                    Behavior on scale { NumberAnimation { duration: 220; easing.type: Easing.OutBack } }

                                    Text {
                                        anchors.centerIn: parent
                                        text: modelData.icon
                                        font.family: Theme.iconFont.name
                                        font.pixelSize: 22
                                        color: modeTile.selected ? modeTile.roleOnAccent : modeTile.roleAccent
                                    }
                                }

                                ColumnLayout {
                                    Layout.fillWidth: true
                                    spacing: 2

                                    Text {
                                        text: modelData.title
                                        color: modeTile.selected ? modeTile.roleOnContainer : Theme.color.onSurfaceColor
                                        font.pixelSize: 15
                                        font.weight: Font.Bold
                                    }

                                    Text {
                                        text: modeTile.disabled ? "需适配器供电" : modelData.sub
                                        color: modeTile.selected ? modeTile.roleOnContainer : Theme.color.onSurfaceVariantColor
                                        opacity: modeTile.selected ? 0.85 : 1.0
                                        font.pixelSize: 11
                                        elide: Text.ElideRight
                                        Layout.fillWidth: true
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // === 4 Real-Time Telemetry Gauge Cards ===
        GridLayout {
            Layout.fillWidth: true
            Layout.leftMargin: 24
            Layout.rightMargin: 24
            columns: 4
            columnSpacing: 14

            // 1. CPU Temp
            Card {
                type: "elevated"
                radius: 22
                padding: 16
                Layout.fillWidth: true
                Layout.preferredHeight: cpuCol.implicitHeight + 32

                ColumnLayout {
                    id: cpuCol
                    anchors.left: parent.left
                    anchors.right: parent.right
                    spacing: 10

                    RowLayout {
                        Layout.fillWidth: true
                        Rectangle {
                            width: 28; height: 28; radius: 10
                            color: Qt.rgba(page.cpuAccent.r, page.cpuAccent.g, page.cpuAccent.b, StyleManager.isDarkTheme ? 0.22 : 0.14)
                            Text {
                                anchors.centerIn: parent
                                text: "memory"
                                font.family: Theme.iconFont.name
                                font.pixelSize: 16
                                color: page.cpuAccent
                            }
                        }
                        Text {
                            text: "CPU 温度"
                            color: Theme.color.onSurfaceColor
                            font.pixelSize: 13
                            font.weight: Font.DemiBold
                            Layout.fillWidth: true
                        }
                        Text {
                            text: Backend.cpuUtilization + "%"
                            color: page.cpuAccent
                            font.pixelSize: 11
                            font.weight: Font.Bold
                        }
                    }

                    Md3RingGauge {
                        Layout.alignment: Qt.AlignHCenter
                        value: Backend.cpuTemperature
                        maxValue: Math.max(105, (Backend.tjmaxEnabled && Backend.tjmax >= 86) ? Backend.tjmax + 5 : 105)
                        ringColor: Backend.cpuTemperature >= ((Backend.tjmaxEnabled && Backend.tjmax >= 86) ? Math.max(80, Backend.tjmax - 6) : 88) ? "#EF4444" : page.cpuAccent
                        mainText: Backend.cpuTemperature.toString()
                        unitText: "°C"
                        subText: Backend.cpuPowerAvailable
                            ? (Backend.spl > 0
                               ? (Backend.cpuPowerWatts.toFixed(1) + " / " + Backend.spl + " W")
                               : (Backend.cpuPowerWatts.toFixed(1) + " W"))
                            : ((Backend.tjmaxEnabled && Backend.tjmax >= 86)
                               ? ("TjMax " + Backend.tjmax + "°C")
                               : (Backend.cpuTemperature >= 88 ? "高负载" : "TjMax 默认"))
                    }

                    Rectangle {
                        Layout.alignment: Qt.AlignHCenter
                        radius: 10
                        color: Theme.color.surfaceContainerHighest
                        implicitHeight: 22
                        implicitWidth: pwrLbl.implicitWidth + 14
                        Text {
                            id: pwrLbl
                            anchors.centerIn: parent
                            text: Backend.cpuClockMhz > 0
                                ? (Backend.cpuClockMhz + " MHz")
                                : (Backend.mode === "Custom"
                                   ? (Backend.spl + " / " + Backend.sppt + " / " + Backend.fppt + " W")
                                   : "硬件预设功耗")
                            color: Theme.color.onSurfaceVariantColor
                            font.pixelSize: 11
                            font.weight: Font.Medium
                        }
                    }
                }
            }

            // 2. GPU Temp & NVML
            Card {
                type: "elevated"
                radius: 22
                padding: 16
                Layout.fillWidth: true
                Layout.preferredHeight: gpuCol.implicitHeight + 32

                ColumnLayout {
                    id: gpuCol
                    anchors.left: parent.left
                    anchors.right: parent.right
                    spacing: 10

                    RowLayout {
                        Layout.fillWidth: true
                        Rectangle {
                            width: 28; height: 28; radius: 10
                            color: Qt.rgba(page.gpuAccent.r, page.gpuAccent.g, page.gpuAccent.b, StyleManager.isDarkTheme ? 0.22 : 0.14)
                            Text {
                                anchors.centerIn: parent
                                text: "developer_board"
                                font.family: Theme.iconFont.name
                                font.pixelSize: 16
                                color: page.gpuAccent
                            }
                        }
                        Text {
                            text: "GPU 温度"
                            color: Theme.color.onSurfaceColor
                            font.pixelSize: 13
                            font.weight: Font.DemiBold
                            Layout.fillWidth: true
                        }
                        Text {
                            text: Backend.gpuAvailable ? (Backend.gpuUtilization + "%") : (Backend.dGpuOnline ? "在线" : "休眠")
                            color: page.gpuAccent
                            font.pixelSize: 11
                            font.weight: Font.Bold
                        }
                    }

                    Md3RingGauge {
                        Layout.alignment: Qt.AlignHCenter
                        value: Backend.gpuTemperature
                        maxValue: 95
                        ringColor: Backend.gpuTemperature >= 82 ? "#EF4444" : page.gpuAccent
                        mainText: Backend.gpuTemperature.toString()
                        unitText: "°C"
                        subText: Backend.gpuAvailable
                            ? (Backend.gpuPowerLimitWatts > 0
                               ? (Backend.gpuPowerWatts.toFixed(1) + " / " + Math.round(Backend.gpuPowerLimitWatts) + " W")
                               : (Backend.gpuPowerWatts.toFixed(1) + " W"))
                            : (Backend.dGpuOnline ? "独显在线" : "独显休眠")
                    }

                    Rectangle {
                        Layout.alignment: Qt.AlignHCenter
                        radius: 10
                        color: Theme.color.surfaceContainerHighest
                        implicitHeight: 22
                        implicitWidth: clkLbl.implicitWidth + 14
                        Text {
                            id: clkLbl
                            anchors.centerIn: parent
                            text: Backend.gpuAvailable
                                ? (Backend.gpuCoreClock + " / " + Backend.gpuMemClock + " MHz")
                                : "等待独显唤醒"
                            color: Theme.color.onSurfaceVariantColor
                            font.pixelSize: 11
                            font.weight: Font.Medium
                        }
                    }
                }
            }

            // 3. CPU Fan
            Card {
                type: "elevated"
                radius: 22
                padding: 16
                Layout.fillWidth: true
                Layout.preferredHeight: fan1Col.implicitHeight + 32

                ColumnLayout {
                    id: fan1Col
                    anchors.left: parent.left
                    anchors.right: parent.right
                    spacing: 10

                    RowLayout {
                        Layout.fillWidth: true
                        Rectangle {
                            width: 28; height: 28; radius: 10
                            color: Theme.color.primaryContainer
                            Text {
                                anchors.centerIn: parent
                                text: "air"
                                font.family: Theme.iconFont.name
                                font.pixelSize: 16
                                color: Theme.color.onPrimaryContainerColor
                            }
                        }
                        Text {
                            text: "CPU 风扇"
                            color: Theme.color.onSurfaceColor
                            font.pixelSize: 13
                            font.weight: Font.DemiBold
                            Layout.fillWidth: true
                        }
                    }

                    Md3RingGauge {
                        Layout.alignment: Qt.AlignHCenter
                        value: Backend.cpuFan
                        maxValue: Math.max(1000, Backend.cpuFanMax)
                        ringColor: Theme.color.primary
                        mainText: Backend.cpuFan.toString()
                        unitText: "RPM"
                        subText: Math.round(Backend.cpuFan * 100 / Math.max(1, Backend.cpuFanMax)) + "%"
                    }

                    Rectangle {
                        Layout.alignment: Qt.AlignHCenter
                        radius: 10
                        color: Theme.color.surfaceContainerHighest
                        implicitHeight: 22
                        implicitWidth: f1Lbl.implicitWidth + 14
                        Text {
                            id: f1Lbl
                            anchors.centerIn: parent
                            text: Backend.cpuFan === 0 ? "低温静默停转" : (Backend.cpuFanMax > 0 ? ("上限 " + Backend.cpuFanMax + " RPM") : "运行中")
                            color: Theme.color.onSurfaceVariantColor
                            font.pixelSize: 11
                            font.weight: Font.Medium
                        }
                    }
                }
            }

            // 4. GPU Fan
            Card {
                type: "elevated"
                radius: 22
                padding: 16
                Layout.fillWidth: true
                Layout.preferredHeight: fan2Col.implicitHeight + 32

                ColumnLayout {
                    id: fan2Col
                    anchors.left: parent.left
                    anchors.right: parent.right
                    spacing: 10

                    RowLayout {
                        Layout.fillWidth: true
                        Rectangle {
                            width: 28; height: 28; radius: 10
                            color: Theme.color.primaryContainer
                            Text {
                                anchors.centerIn: parent
                                text: "wind_power"
                                font.family: Theme.iconFont.name
                                font.pixelSize: 16
                                color: Theme.color.onPrimaryContainerColor
                            }
                        }
                        Text {
                            text: "GPU 风扇"
                            color: Theme.color.onSurfaceColor
                            font.pixelSize: 13
                            font.weight: Font.DemiBold
                            Layout.fillWidth: true
                        }
                    }

                    Md3RingGauge {
                        Layout.alignment: Qt.AlignHCenter
                        value: Backend.gpuFan
                        maxValue: Math.max(1000, Backend.gpuFanMax)
                        ringColor: Theme.color.primary
                        mainText: Backend.gpuFan.toString()
                        unitText: "RPM"
                        subText: Math.round(Backend.gpuFan * 100 / Math.max(1, Backend.gpuFanMax)) + "%"
                    }

                    Rectangle {
                        Layout.alignment: Qt.AlignHCenter
                        radius: 10
                        color: Theme.color.surfaceContainerHighest
                        implicitHeight: 22
                        implicitWidth: f2Lbl.implicitWidth + 14
                        Text {
                            id: f2Lbl
                            anchors.centerIn: parent
                            text: Backend.gpuFan === 0 ? "低温静默停转" : (Backend.gpuFanMax > 0 ? ("上限 " + Backend.gpuFanMax + " RPM") : "运行中")
                            color: Theme.color.onSurfaceVariantColor
                            font.pixelSize: 11
                            font.weight: Font.Medium
                        }
                    }
                }
            }
        }

        // === Bottom Row: Live Thermal Sparkline + Ergonomic Quick Toggles ===
        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: 24
            Layout.rightMargin: 24
            Layout.bottomMargin: 24
            spacing: 16

            // Left: Live temperature sparkline
            Card {
                type: "elevated"
                radius: 22
                padding: 20
                Layout.fillWidth: true
                Layout.preferredWidth: 58
                Layout.preferredHeight: Math.max(trendCol.implicitHeight, quickCol.implicitHeight) + 40
                Layout.alignment: Qt.AlignTop

                ColumnLayout {
                    id: trendCol
                    anchors.left: parent.left
                    anchors.right: parent.right
                    spacing: 12

                    RowLayout {
                        Layout.fillWidth: true
                        Text {
                            text: "实时温度曲线"
                            color: Theme.color.onSurfaceColor
                            font.pixelSize: 16
                            font.weight: Font.Bold
                            Layout.fillWidth: true
                        }

                        Row {
                            spacing: 14
                            Row {
                                spacing: 5
                                Rectangle { width: 10; height: 10; radius: 5; color: page.cpuAccent; anchors.verticalCenter: parent.verticalCenter }
                                Text { text: "CPU " + Backend.cpuTemperature + "°C"; color: Theme.color.onSurfaceColor; font.pixelSize: 12; font.weight: Font.DemiBold }
                            }
                            Row {
                                spacing: 5
                                Rectangle { width: 10; height: 10; radius: 5; color: page.gpuAccent; anchors.verticalCenter: parent.verticalCenter }
                                Text { text: "GPU " + Backend.gpuTemperature + "°C"; color: Theme.color.onSurfaceColor; font.pixelSize: 12; font.weight: Font.DemiBold }
                            }
                        }
                    }

                    // Pure GPU-native vector temperature sparkline (zero CPU Canvas / QPainter texture!)
                    Item {
                        id: trendChart
                        Layout.fillWidth: true
                        implicitHeight: 170

                        readonly property real padL: 34
                        readonly property real padR: 10
                        readonly property real padT: 10
                        readonly property real padB: 18
                        readonly property real plotW: Math.max(10, width - padL - padR)
                        readonly property real plotH: Math.max(10, height - padT - padB)

                        property var cpuLinePts: []
                        property var cpuAreaPts: []
                        property var gpuLinePts: []
                        property var gpuAreaPts: []
                        property real cpuDotY: -100
                        property real gpuDotY: -100
                        property bool cpuSinglePoint: false
                        property bool gpuSinglePoint: false

                        function tempToY(val) {
                            return padT + (1.0 - Math.max(0, Math.min(1, (val - 20) / 85.0))) * plotH
                        }

                        function rebuildSeries(arr) {
                            if (!arr || arr.length === 0) {
                                return { line: [], area: [], dotY: -100, single: false }
                            }
                            var stepX = plotW / 29.0
                            if (arr.length === 1) {
                                var y0 = tempToY(arr[0])
                                return {
                                    line: [Qt.point(padL, y0), Qt.point(padL + plotW, y0)],
                                    area: [],
                                    dotY: y0,
                                    single: true
                                }
                            }
                            var startIdx = 30 - arr.length
                            var line = new Array(arr.length)
                            var area = new Array(arr.length + 2)
                            for (var i = 0; i < arr.length; ++i) {
                                var pt = Qt.point(padL + (startIdx + i) * stepX, tempToY(arr[i]))
                                line[i] = pt
                                area[i] = pt
                            }
                            area[arr.length] = Qt.point(padL + (startIdx + arr.length - 1) * stepX, padT + plotH)
                            area[arr.length + 1] = Qt.point(padL + startIdx * stepX, padT + plotH)
                            return {
                                line: line,
                                area: area,
                                dotY: line[arr.length - 1].y,
                                single: false
                            }
                        }

                        function refreshChartPaths() {
                            if (!page.visible || width <= 40 || height <= 30) return
                            var c = rebuildSeries(Backend.cpuTempHistory)
                            var g = rebuildSeries(Backend.gpuTempHistory)
                            cpuLinePts = c.line
                            cpuAreaPts = c.area
                            cpuDotY = c.dotY
                            cpuSinglePoint = c.single
                            gpuLinePts = g.line
                            gpuAreaPts = g.area
                            gpuDotY = g.dotY
                            gpuSinglePoint = g.single
                        }

                        Component.onCompleted: refreshChartPaths()
                        onWidthChanged: refreshChartPaths()
                        onHeightChanged: refreshChartPaths()

                        Connections {
                            target: page
                            function onVisibleChanged() {
                                if (page.visible) trendChart.refreshChartPaths()
                            }
                        }
                        Connections {
                            target: Backend
                            function onTelemetryChanged() {
                                if (page.visible) trendChart.refreshChartPaths()
                            }
                        }

                        // Static grid lines & degree labels
                        Repeater {
                            model: [30, 50, 70, 90]
                            delegate: Item {
                                anchors.fill: parent
                                readonly property real lineY: trendChart.tempToY(modelData)
                                Rectangle {
                                    x: trendChart.padL
                                    y: Math.round(parent.lineY)
                                    width: trendChart.plotW
                                    height: 1
                                    color: Theme.color.outlineVariant
                                }
                                Text {
                                    x: 0
                                    y: Math.round(parent.lineY - height / 2)
                                    width: trendChart.padL - 6
                                    horizontalAlignment: Text.AlignRight
                                    text: modelData + "°"
                                    color: Theme.color.onSurfaceVariantColor
                                    font.pixelSize: 10
                                }
                            }
                        }

                        // Vector fills & curves (single-pass precomputed point arrays, zero hidden rebuilds)
                        Shape {
                            anchors.fill: parent
                            visible: page.visible
                            preferredRendererType: Shape.CurveRenderer

                            // GPU soft gradient fill
                            ShapePath {
                                strokeWidth: 0
                                strokeColor: "transparent"
                                fillGradient: LinearGradient {
                                    x1: 0; y1: trendChart.padT
                                    x2: 0; y2: trendChart.padT + trendChart.plotH
                                    GradientStop { position: 0.0; color: Qt.rgba(page.gpuAccent.r, page.gpuAccent.g, page.gpuAccent.b, 0.22) }
                                    GradientStop { position: 1.0; color: Qt.rgba(page.gpuAccent.r, page.gpuAccent.g, page.gpuAccent.b, 0.0) }
                                }
                                PathPolyline {
                                    path: trendChart.gpuAreaPts
                                }
                            }

                            // CPU soft gradient fill
                            ShapePath {
                                strokeWidth: 0
                                strokeColor: "transparent"
                                fillGradient: LinearGradient {
                                    x1: 0; y1: trendChart.padT
                                    x2: 0; y2: trendChart.padT + trendChart.plotH
                                    GradientStop { position: 0.0; color: Qt.rgba(page.cpuAccent.r, page.cpuAccent.g, page.cpuAccent.b, 0.22) }
                                    GradientStop { position: 1.0; color: Qt.rgba(page.cpuAccent.r, page.cpuAccent.g, page.cpuAccent.b, 0.0) }
                                }
                                PathPolyline {
                                    path: trendChart.cpuAreaPts
                                }
                            }

                            // GPU line
                            ShapePath {
                                fillColor: "transparent"
                                strokeColor: trendChart.gpuSinglePoint
                                             ? Qt.rgba(page.gpuAccent.r, page.gpuAccent.g, page.gpuAccent.b, 0.55)
                                             : page.gpuAccent
                                strokeWidth: trendChart.gpuSinglePoint ? 1.5 : 2.4
                                strokeStyle: trendChart.gpuSinglePoint
                                             ? ShapePath.DashLine : ShapePath.SolidLine
                                dashPattern: [4, 4]
                                joinStyle: ShapePath.RoundJoin
                                capStyle: ShapePath.RoundCap
                                PathPolyline {
                                    path: trendChart.gpuLinePts
                                }
                            }

                            // CPU line
                            ShapePath {
                                fillColor: "transparent"
                                strokeColor: trendChart.cpuSinglePoint
                                             ? Qt.rgba(page.cpuAccent.r, page.cpuAccent.g, page.cpuAccent.b, 0.55)
                                             : page.cpuAccent
                                strokeWidth: trendChart.cpuSinglePoint ? 1.5 : 2.4
                                strokeStyle: trendChart.cpuSinglePoint
                                             ? ShapePath.DashLine : ShapePath.SolidLine
                                dashPattern: [4, 4]
                                joinStyle: ShapePath.RoundJoin
                                capStyle: ShapePath.RoundCap
                                PathPolyline {
                                    path: trendChart.cpuLinePts
                                }
                            }
                        }

                        // GPU latest value dot
                        Rectangle {
                            visible: trendChart.gpuDotY >= 0
                            width: 8; height: 8; radius: 4
                            color: page.gpuAccent
                            x: trendChart.padL + trendChart.plotW - 4
                            y: trendChart.gpuDotY - 4
                        }

                        // CPU latest value dot
                        Rectangle {
                            visible: trendChart.cpuDotY >= 0
                            width: 8; height: 8; radius: 4
                            color: page.cpuAccent
                            x: trendChart.padL + trendChart.plotW - 4
                            y: trendChart.cpuDotY - 4
                        }
                    }
                }
            }

            // Right: Ergonomic Quick Switches
            Card {
                type: "elevated"
                radius: 22
                padding: 20
                Layout.fillWidth: true
                Layout.preferredWidth: 42
                Layout.preferredHeight: Math.max(trendCol.implicitHeight, quickCol.implicitHeight) + 40
                Layout.alignment: Qt.AlignTop

                ColumnLayout {
                    id: quickCol
                    anchors.left: parent.left
                    anchors.right: parent.right
                    spacing: 12

                    RowLayout {
                        Layout.fillWidth: true
                        Text {
                            text: "快捷控制"
                            color: Theme.color.onSurfaceColor
                            font.pixelSize: 16
                            font.weight: Font.Bold
                            Layout.fillWidth: true
                        }
                        Rectangle {
                            radius: 10
                            color: Theme.color.primaryContainer
                            implicitHeight: 22
                            implicitWidth: bhLbl.implicitWidth + 12
                            Text {
                                id: bhLbl
                                anchors.centerIn: parent
                                text: page.batteryHealthDisplay(Backend.batteryHealth)
                                color: Theme.color.onPrimaryContainerColor
                                font.pixelSize: 11
                                font.weight: Font.DemiBold
                            }
                        }
                    }

                    // Keyboard backlight
                    RowLayout {
                        Layout.fillWidth: true
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 1
                            Text { Layout.fillWidth: true; text: "键盘 RGB 背光"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium }
                            Text { Layout.fillWidth: true; text: Backend.lightEnabled ? ("已开启 · 亮度 " + Backend.lightBrightness + "%") : "已关闭"; color: Theme.color.onSurfaceVariantColor; font.pixelSize: 11 }
                        }
                        Switch {
                            autoToggle: false
                            checked: Backend.lightEnabled
                            onToggled: function(next) {
                                Backend.setLight(next, Backend.lightBrightness > 0 ? Backend.lightBrightness : 80,
                                                 Backend.lightRed, Backend.lightGreen, Backend.lightBlue,
                                                 Backend.lightEffect || "Always", Backend.lightColorSpecify)
                            }
                        }
                    }

                    Rectangle { Layout.fillWidth: true; height: 1; color: Theme.color.outlineVariant }

                    // Win key lock
                    RowLayout {
                        Layout.fillWidth: true
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 1
                            Text { Layout.fillWidth: true; text: "Win 键硬件锁"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium }
                            Text { Layout.fillWidth: true; text: "防止游戏中误触 Windows 键"; color: Theme.color.onSurfaceVariantColor; font.pixelSize: 11 }
                        }
                        Switch {
                            autoToggle: false
                            checked: Backend.winKeyLocked
                            onToggled: function(next) { Backend.setWinKeyLock(next) }
                        }
                    }

                    Rectangle { Layout.fillWidth: true; height: 1; color: Theme.color.outlineVariant }

                    // Fn key lock
                    RowLayout {
                        Layout.fillWidth: true
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 1
                            Text { Layout.fillWidth: true; text: "Fn 键硬件锁"; color: Theme.color.onSurfaceColor; font.pixelSize: 13; font.weight: Font.Medium }
                            Text { Layout.fillWidth: true; text: "锁定顶部 F1–F12 功能键模式"; color: Theme.color.onSurfaceVariantColor; font.pixelSize: 11 }
                        }
                        Switch {
                            autoToggle: false
                            checked: Backend.fnKeyLocked
                            onToggled: function(next) { Backend.setFnKeyLock(next) }
                        }
                    }
                }
            }
        }
    }
}
