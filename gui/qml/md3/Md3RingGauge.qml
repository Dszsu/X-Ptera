import QtQuick
import QtQuick.Shapes
import md3.Core

Item {
    id: gauge
    property real value: 0
    property real maxValue: 100
    property color ringColor: Theme.color.primary
    property string mainText: "0"
    property string unitText: ""
    property string subText: ""

    implicitWidth: 126
    implicitHeight: 126

    readonly property real progress: maxValue > 0 ? Math.max(0, Math.min(1, value / maxValue)) : 0
    property real animatedProgress: progress
    property color animatedRingColor: ringColor

    // Smart 300Hz-friendly transition: snap micro-jitter (<=3°C / <=3.5%) in 1 frame
    // instead of firing 120+ SceneGraph frames per tick; smoothly animate real jumps.
    onProgressChanged: {
        if (Math.abs(progress - animatedProgress) < 0.035) {
            progressAnim.stop()
            animatedProgress = progress
        } else {
            progressAnim.to = progress
            progressAnim.restart()
        }
    }

    NumberAnimation {
        id: progressAnim
        target: gauge
        property: "animatedProgress"
        duration: 180
        easing.type: Easing.OutCubic
    }
    Behavior on animatedRingColor {
        ColorAnimation { duration: 220; easing.type: Easing.OutCubic }
    }

    // 100% GPU-native vector arc (zero CPU QPainter / Canvas backing buffer!)
    Shape {
        anchors.fill: parent
        preferredRendererType: Shape.CurveRenderer

        ShapePath {
            fillColor: "transparent"
            strokeColor: Theme.color.surfaceContainerHighest
            strokeWidth: 8.5
            capStyle: ShapePath.RoundCap

            PathAngleArc {
                centerX: gauge.width / 2
                centerY: gauge.height / 2
                radiusX: Math.min(gauge.width, gauge.height) / 2 - 8
                radiusY: Math.min(gauge.width, gauge.height) / 2 - 8
                startAngle: 135
                sweepAngle: 270
            }
        }

        ShapePath {
            fillColor: "transparent"
            strokeColor: gauge.animatedProgress > 0.005 ? gauge.animatedRingColor : "transparent"
            strokeWidth: 8.5
            capStyle: ShapePath.RoundCap

            PathAngleArc {
                centerX: gauge.width / 2
                centerY: gauge.height / 2
                radiusX: Math.min(gauge.width, gauge.height) / 2 - 8
                radiusY: Math.min(gauge.width, gauge.height) / 2 - 8
                startAngle: 135
                sweepAngle: 270 * gauge.animatedProgress
            }
        }
    }

    Column {
        anchors.centerIn: parent
        spacing: 2

        Row {
            anchors.horizontalCenter: parent.horizontalCenter
            spacing: 2

            Text {
                text: gauge.mainText
                color: Theme.color.onSurfaceColor
                font.pixelSize: gauge.mainText.length >= 4 ? 19 : 23
                font.weight: Font.Bold
                anchors.baseline: unitLbl.baseline
            }

            Text {
                id: unitLbl
                text: gauge.unitText
                color: Theme.color.onSurfaceVariantColor
                font.pixelSize: gauge.unitText.length >= 3 ? 10 : 12
                font.weight: Font.Medium
            }
        }

        Text {
            visible: gauge.subText.length > 0
            anchors.horizontalCenter: parent.horizontalCenter
            text: gauge.subText
            color: Theme.color.onSurfaceVariantColor
            font.pixelSize: 10
            font.weight: Font.Medium
        }
    }
}
