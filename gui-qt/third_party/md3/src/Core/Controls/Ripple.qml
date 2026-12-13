import QtQuick
import md3.Core

MouseArea {
    id: root

    property color rippleColor: Theme.color.onSurfaceColor
    property real rippleOpacity: 0.14
    property real clipRadius: 0
    property real clipTopLeftRadius: -1
    property real clipTopRightRadius: -1
    property real clipBottomLeftRadius: -1
    property real clipBottomRightRadius: -1

    hoverEnabled: true

    // Zero-FBO, Software & RHI friendly MD3 press ripple wash matching exact corner radii
    Rectangle {
        id: rippleWash
        anchors.fill: parent
        radius: root.clipRadius
        topLeftRadius: root.clipTopLeftRadius >= 0 ? root.clipTopLeftRadius : root.clipRadius
        topRightRadius: root.clipTopRightRadius >= 0 ? root.clipTopRightRadius : root.clipRadius
        bottomLeftRadius: root.clipBottomLeftRadius >= 0 ? root.clipBottomLeftRadius : root.clipRadius
        bottomRightRadius: root.clipBottomRightRadius >= 0 ? root.clipBottomRightRadius : root.clipRadius
        color: root.rippleColor
        opacity: 0
        visible: opacity > 0.001
    }

    NumberAnimation {
        id: fadeInAnim
        target: rippleWash
        property: "opacity"
        to: root.rippleOpacity
        duration: 130
        easing.type: Easing.OutQuad
    }

    NumberAnimation {
        id: fadeOutAnim
        target: rippleWash
        property: "opacity"
        to: 0
        duration: 240
        easing.type: Easing.OutCubic
    }

    onPressed: {
        fadeOutAnim.stop()
        fadeInAnim.restart()
    }

    onReleased: fadeOutAnim.restart()
    onCanceled: fadeOutAnim.restart()
    onExited: if (!pressed) fadeOutAnim.restart()
}

