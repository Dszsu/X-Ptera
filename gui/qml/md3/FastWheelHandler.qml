import QtQuick

WheelHandler {
    id: root
    property Flickable flickable: null
    property real mouseStepPx: 85
    property real touchpadScale: 1.0
    property real smoothRate: 12.5

    property real _targetY: 0
    property real _lastAppliedY: 0

    acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
    orientation: Qt.Vertical

    // Frame-rate-independent exponential inertial glide (works smoothly at 60/240/300Hz,
    // never resets velocity between consecutive notches, stops automatically at rest -> 0% idle CPU).
    property FrameAnimation _glide: FrameAnimation {
        running: false
        onTriggered: {
            if (!root.flickable) {
                running = false
                return
            }
            // Cancel immediately if user drags scrollbar or flicks directly
            if (root.flickable.dragging || Math.abs(root.flickable.contentY - root._lastAppliedY) > 2.0) {
                running = false
                return
            }
            var maxY = Math.max(0, root.flickable.contentHeight - root.flickable.height)
            var target = Math.max(0, Math.min(maxY, root._targetY))
            var diff = target - root.flickable.contentY
            if (Math.abs(diff) < 0.5) {
                root.flickable.contentY = target
                root._lastAppliedY = target
                running = false
                return
            }
            var dt = Math.min(frameTime > 0 ? frameTime : 0.016, 0.05)
            var alpha = 1.0 - Math.exp(-dt * root.smoothRate)
            var nextY = root.flickable.contentY + diff * alpha
            root.flickable.contentY = nextY
            root._lastAppliedY = nextY
        }
    }

    onWheel: function(event) {
        if (!root.flickable || root.flickable.contentHeight <= root.flickable.height) {
            event.accepted = false
            return
        }
        var maxY = Math.max(0, root.flickable.contentHeight - root.flickable.height)
        if (event.pixelDelta && event.pixelDelta.y !== 0) {
            root._glide.running = false
            var nextPx = Math.max(0, Math.min(maxY, root.flickable.contentY - event.pixelDelta.y * root.touchpadScale))
            root.flickable.contentY = nextPx
            root._targetY = nextPx
            root._lastAppliedY = nextPx
            event.accepted = true
            return
        }
        if (!event.angleDelta || event.angleDelta.y === 0) {
            event.accepted = false
            return
        }
        var delta = (event.angleDelta.y / 120.0) * root.mouseStepPx
        var base = root._glide.running ? root._targetY : root.flickable.contentY
        var nextY = Math.max(0, Math.min(maxY, base - delta))
        if (Math.abs(nextY - root.flickable.contentY) < 0.5 && !root._glide.running) {
            event.accepted = true
            return
        }
        root._targetY = nextY
        root._lastAppliedY = root.flickable.contentY
        if (!root._glide.running) {
            root._glide.running = true
        }
        event.accepted = true
    }
}
