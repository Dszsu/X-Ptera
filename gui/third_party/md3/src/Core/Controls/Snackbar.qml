import QtQuick
import QtQuick.Layouts
import md3.Core

Item {
    id: control
    
    property string text: ""
    property string actionText: ""
    property bool isError: false
    property int timeout: 4000
    
    signal actionClicked()
    signal closed()
    
    visible: false
    opacity: 0

    transform: Translate {
        id: slideTransform
        y: 12
    }

    // Default positioning
    anchors.bottom: parent ? parent.bottom : undefined
    anchors.horizontalCenter: parent ? parent.horizontalCenter : undefined
    anchors.bottomMargin: 24

    // Width constraints
    width: Math.min(600, (parent ? parent.width : 300) - 32)
    height: background.height

    function open() {
        hideAnim.stop()
        visible = true
        showAnim.restart()
        if (timeout > 0) {
            hideTimer.interval = timeout
            hideTimer.restart()
        }
    }

    function close() {
        hideTimer.stop()
        showAnim.stop()
        hideAnim.restart()
    }

    Timer {
        id: hideTimer
        onTriggered: control.close()
    }

    ParallelAnimation {
        id: showAnim
        NumberAnimation {
            target: control
            property: "opacity"
            to: 1.0
            duration: 180
            easing.type: Easing.OutQuad
        }
        NumberAnimation {
            target: slideTransform
            property: "y"
            from: 12
            to: 0
            duration: 220
            easing.type: Easing.OutQuint
        }
    }

    ParallelAnimation {
        id: hideAnim
        NumberAnimation {
            target: control
            property: "opacity"
            to: 0.0
            duration: 140
            easing.type: Easing.InQuad
        }
        NumberAnimation {
            target: slideTransform
            property: "y"
            to: 8
            duration: 140
            easing.type: Easing.InCubic
        }
        onFinished: {
            control.visible = false
            control.closed()
        }
    }
    
    Rectangle {
        id: background
        width: control.width
        height: layout.implicitHeight + 24
        color: control.isError ? Theme.color.errorContainer : Theme.color.inverseSurface
        radius: 14
        border.width: control.isError ? 1 : 0
        border.color: Theme.color.error
        
        RowLayout {
            id: layout
            anchors.fill: parent
            anchors.margins: 12
            spacing: 10
            
            Text {
                visible: control.isError
                text: "error_outline"
                font.family: Theme.iconFont.name
                font.pixelSize: 20
                color: Theme.color.onErrorContainerColor
            }
            
            Text {
                text: control.text
                color: control.isError ? Theme.color.onErrorContainerColor : Theme.color.inverseOnSurface
                font.family: Theme.typography.bodyMedium.family
                font.pixelSize: Theme.typography.bodyMedium.size
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                verticalAlignment: Text.AlignVCenter
            }
            
            // Action Button
            Button {
                visible: control.actionText !== ""
                type: "text"
                Layout.preferredHeight: 36
                
                contentItem: Text {
                    text: control.actionText
                    color: Theme.color.inversePrimary
                    font.family: Theme.typography.labelLarge.family
                    font.pixelSize: Theme.typography.labelLarge.size
                    font.weight: Theme.typography.labelLarge.weight
                    verticalAlignment: Text.AlignVCenter
                    horizontalAlignment: Text.AlignHCenter
                }
                
                onClicked: {
                    control.actionClicked()
                    control.close()
                }
            }
            
            // Close Icon
            Item {
                visible: control.actionText === ""
                Layout.preferredWidth: 36
                Layout.preferredHeight: 36
                
                Ripple {
                    anchors.fill: parent
                    clipRadius: 18
                    rippleColor: control.isError ? Theme.color.onErrorContainerColor : Theme.color.inverseOnSurface
                    onClicked: control.close()
                }
                
                Text {
                    anchors.centerIn: parent
                    text: "close"
                    font.family: Theme.iconFont.name
                    font.pixelSize: 20
                    color: control.isError ? Theme.color.onErrorContainerColor : Theme.color.inverseOnSurface
                }
            }
        }
    }
}
