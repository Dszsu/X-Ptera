import QtQuick
import QtQuick.Layouts
import md3.Core
Item {
    id: control
    
    property bool checked: false
    property bool autoToggle: true
    property string text: ""
    
    property bool showIcon: true 
    property string icon: "check"
    
    signal clicked()
    signal toggled(bool nextChecked)
    
    implicitWidth: rowLayout.implicitWidth
    implicitHeight: Math.max(32, rowLayout.implicitHeight)
    
    // Theme Colors Lookup
    property var _colors: Theme.color
    
    // Helper to resolve onSurface with alpha
    function disabledColor(alphaValue) {
        let c = Qt.color(_colors.onSurfaceColor)
        return Qt.rgba(c.r, c.g, c.b, alphaValue)
    }
    
    // Helper to resolve primary with alpha
    function primaryAlpha(alphaValue) {
        let c = Qt.color(_colors.primary)
        return Qt.rgba(c.r, c.g, c.b, alphaValue)
    }

    RowLayout {
        id: rowLayout
        anchors.centerIn: parent
        spacing: 12
        
        // Switch Container (Track + Thumb)
        Item {
            implicitWidth: 52
            implicitHeight: 32
            
            // Track
            Rectangle {
                anchors.fill: parent
                radius: 16

                color: {
                    if (!control.enabled) {
                        return control.disabledColor(0.12)
                    }
                    return control.checked ? _colors.primary : control.primaryAlpha(0.12)
                }

                // Keep constant border.width so Qt Quick never snaps border geometry mid-transition;
                // match border.color to track fill when checked (or transparent when disabled).
                border.width: 2
                border.color: {
                    if (!control.enabled) {
                        return control.checked ? "transparent" : control.disabledColor(0.12)
                    }
                    return control.checked ? _colors.primary : control.primaryAlpha(0.68)
                }

                Behavior on color { ColorAnimation { duration: 140; easing.type: Easing.OutCubic } }
                Behavior on border.color { ColorAnimation { duration: 140; easing.type: Easing.OutCubic } }
            }

            // Thumb slot: horizontal position depends ONLY on control.checked so press scaling
            // never mutates target x mid-animation and restarts Behavior on x.
            Item {
                id: thumbSlot
                width: 28
                height: 28
                anchors.verticalCenter: parent.verticalCenter
                x: control.checked ? (parent.width - width - 2) : 2

                Behavior on x {
                    NumberAnimation { duration: 170; easing.type: Easing.OutCubic }
                }

                Rectangle {
                    id: thumb
                    readonly property bool isPressed: control.enabled && switchRipple.pressed
                    anchors.centerIn: parent
                    width: 24
                    height: 24
                    radius: 12
                    antialiasing: true

                    scale: isPressed ? (26.0 / 24.0) : (control.checked ? 1.0 : (16.0 / 24.0))
                    Behavior on scale {
                        NumberAnimation { duration: 140; easing.type: Easing.OutCubic }
                    }

                    color: {
                        if (!control.enabled) {
                            return control.checked ? _colors.surface : control.disabledColor(0.38)
                        }
                        return control.checked ? _colors.onPrimaryColor : _colors.primary
                    }
                    Behavior on color { ColorAnimation { duration: 140; easing.type: Easing.OutCubic } }
                }

                // Checkmark rendered with pure opacity transition inside thumbSlot (avoids glyph rescale hitches)
                Text {
                    id: iconItem
                    anchors.centerIn: parent
                    text: control.icon
                    font.family: Theme.iconFont.name
                    font.pixelSize: 16
                    visible: control.showIcon && opacity > 0.01
                    opacity: control.checked ? 1.0 : 0.0
                    Behavior on opacity {
                        NumberAnimation { duration: 120; easing.type: Easing.OutCubic }
                    }

                    color: {
                        if (!control.enabled) return control.disabledColor(0.38)
                        return _colors.primary
                    }
                }
            }

            // Ripple
            Ripple {
                id: switchRipple
                anchors.fill: parent
                clipRadius: 16
                enabled: control.enabled
                rippleColor: _colors.primary

                onClicked: {
                    var next = !control.checked
                    if (control.autoToggle) {
                        control.checked = next
                    }
                    control.toggled(next)
                    control.clicked()
                }
            }
        }
        
        // Label
        Text {
            text: control.text
            visible: control.text.length > 0
            font.family: Theme.typography.labelLarge.family
            font.pixelSize: Theme.typography.labelLarge.size
            font.weight: Theme.typography.labelLarge.weight
            color: control.enabled ? _colors.onSurfaceColor : control.disabledColor(0.38)
            Layout.fillWidth: true
            
            MouseArea {
                anchors.fill: parent
                enabled: control.enabled
                onClicked: {
                    var next = !control.checked
                    if (control.autoToggle) {
                        control.checked = next
                    }
                    control.toggled(next)
                    control.clicked()
                }
            }
        }
    }
}

