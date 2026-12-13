import QtQuick
import md3.Core

Item {
    id: editor
    property var steps: []
    property int cpuMaxRpm: 5000
    property int gpuMaxRpm: 5400
    property int liveCpuTemp: 0
    property int liveGpuTemp: 0
    property int editTarget: 0 // 0 = CPU, 1 = GPU, 2 = Sync both
    property bool allowPresetPadding: false
    property int activeStep: -1
    property int hoveredStep: -1

    signal stepsModified(var updatedSteps)

    implicitHeight: 224

    readonly property color cpuColor: StyleManager.isDarkTheme ? "#FF7849" : "#EA580C"
    readonly property color gpuColor: StyleManager.isDarkTheme ? "#22C55E" : "#059669"

    readonly property real padL: 48
    readonly property real padR: 22
    readonly property real padT: 22
    readonly property real padB: 32

    function maxRpmForTarget(target) {
        return target === 1 ? Math.max(1000, gpuMaxRpm) : Math.max(1000, cpuMaxRpm)
    }

    function rawToPercent(raw, maxRpm) {
        if (maxRpm <= 0) return 0
        return Math.max(0, Math.min(100, Math.round(raw * 10000 / maxRpm)))
    }

    function percentToRaw(pct, maxRpm) {
        if (maxRpm <= 0) return 0
        return Math.max(0, Math.min(Math.floor(maxRpm / 100), Math.round(pct * maxRpm / 10000)))
    }

    function rawStepTemp(i, isGpu) {
        if (!steps || i >= steps.length) return (i + 1) * 10
        var s = steps[i]
        var t = isGpu ? s.gpu_up : s.cpu_up
        if ((allowPresetPadding && i > 0 && t >= 200) || (i === 9 && (t >= 200 || t === 0))) return 100
        return t
    }

    function tempsAreStrictlyMonotonic(isGpu) {
        if (!steps || steps.length < 10) return false
        var prev = 0
        var hitTerminal = false
        for (var i = 0; i < 10; ++i) {
            var s = steps[i]
            var raw = isGpu ? s.gpu_up : s.cpu_up
            if (allowPresetPadding && i > 0 && raw >= 200) {
                hitTerminal = true
                continue
            }
            var t = (i === 9 && (raw >= 200 || raw === 0)) ? 100 : raw
            if (hitTerminal || t < 10 || t > 100 || t <= prev) return false
            prev = t
        }
        return true
    }

    function stepTempForTarget(i, isGpu) {
        // Official ControlCenter resets can leave garbled/non-monotonic EC temperature thresholds
        // (e.g. step 0=30, step 1=60, step 2=30). Fall back to the canonical 10..100°C grid
        // whenever EC temperatures are not strictly increasing so the curve never folds backward.
        if (tempsAreStrictlyMonotonic(isGpu)) {
            return rawStepTemp(i, isGpu)
        }
        return Math.min(100, (i + 1) * 10)
    }

    function stepTemp(i) {
        return stepTempForTarget(i, editTarget === 1)
    }

    function xForTemp(t) {
        var w = Math.max(1, width - padL - padR)
        return padL + (Math.max(0, Math.min(100, t)) / 100.0) * w
    }

    function yForPercent(pct) {
        var h = Math.max(1, height - padT - padB)
        return padT + (1.0 - Math.max(0, Math.min(100, pct)) / 100.0) * h
    }

    function percentForY(py) {
        var h = Math.max(1, height - padT - padB)
        var pct = (1.0 - (py - padT) / h) * 100.0
        return Math.max(0, Math.min(100, Math.round(pct)))
    }

    function schedulePaint() {
        if (editor.visible) {
            canvas.requestPaint()
        }
    }

    onVisibleChanged: if (visible) canvas.requestPaint()
    onStepsChanged: schedulePaint()
    onEditTargetChanged: schedulePaint()
    onCpuMaxRpmChanged: schedulePaint()
    onGpuMaxRpmChanged: schedulePaint()
    onAllowPresetPaddingChanged: schedulePaint()
    onActiveStepChanged: schedulePaint()
    onHoveredStepChanged: schedulePaint()
    onWidthChanged: schedulePaint()
    onHeightChanged: schedulePaint()
    onEnabledChanged: {
        if (!enabled) {
            activeStep = -1
            hoveredStep = -1
        }
    }
    Connections {
        target: StyleManager
        function onCurrentSchemeChanged() { editor.schedulePaint() }
    }

    Canvas {
        id: canvas
        anchors.fill: parent
        antialiasing: true

        onPaint: {
            var ctx = getContext("2d")
            ctx.reset()
            var w = width - editor.padL - editor.padR
            var h = height - editor.padT - editor.padB
            if (w <= 10 || h <= 10) return

            ctx.font = Qt.platform.os === "windows" ? "11px 'Microsoft YaHei UI'" : "11px sans-serif"
            ctx.lineWidth = 1
            for (var p = 0; p <= 100; p += 20) {
                var y = editor.yForPercent(p)
                ctx.strokeStyle = Theme.color.outlineVariant
                ctx.beginPath()
                ctx.moveTo(editor.padL, y)
                ctx.lineTo(editor.padL + w, y)
                ctx.stroke()

                ctx.fillStyle = Theme.color.onSurfaceVariantColor
                ctx.textAlign = "right"
                ctx.fillText(p + "%", editor.padL - 8, y + 4)
            }

            for (var t = 0; t <= 100; t += 20) {
                var x = editor.xForTemp(t)
                ctx.strokeStyle = Theme.color.outlineVariant
                ctx.beginPath()
                ctx.moveTo(x, editor.padT)
                ctx.lineTo(x, editor.padT + h)
                ctx.stroke()

                ctx.fillStyle = Theme.color.onSurfaceVariantColor
                ctx.textAlign = "center"
                ctx.fillText(t + "°C", x, editor.padT + h + 20)
            }

            if (!editor.steps || editor.steps.length < 10) return

            function drawCurve(isGpu, isPrimary) {
                var maxRpm = editor.maxRpmForTarget(isGpu ? 1 : 0)
                var strokeCol = Qt.color(isGpu ? editor.gpuColor : editor.cpuColor)
                var pts = []
                for (var i = 0; i < 10; ++i) {
                    var s = editor.steps[i]
                    var raw = isGpu ? s.gpu_speed : s.cpu_speed
                    var tempVal = editor.stepTempForTarget(i, isGpu)
                    var pct = editor.rawToPercent(raw, maxRpm)
                    pts.push({ x: editor.xForTemp(tempVal), y: editor.yForPercent(pct) })
                }

                if (isPrimary) {
                    var grad = ctx.createLinearGradient(0, editor.padT, 0, editor.padT + h)
                    grad.addColorStop(0, Qt.rgba(strokeCol.r, strokeCol.g, strokeCol.b, 0.30))
                    grad.addColorStop(1, Qt.rgba(strokeCol.r, strokeCol.g, strokeCol.b, 0.02))
                    ctx.beginPath()
                    ctx.moveTo(pts[0].x, editor.padT + h)
                    for (var a = 0; a < pts.length; ++a) ctx.lineTo(pts[a].x, pts[a].y)
                    ctx.lineTo(pts[pts.length - 1].x, editor.padT + h)
                    ctx.closePath()
                    ctx.fillStyle = grad
                    ctx.fill()
                }

                ctx.beginPath()
                for (var j = 0; j < pts.length; ++j) {
                    if (j === 0) ctx.moveTo(pts[j].x, pts[j].y)
                    else ctx.lineTo(pts[j].x, pts[j].y)
                }
                ctx.lineJoin = "round"
                ctx.lineCap = "round"
                ctx.lineWidth = isPrimary ? 2.8 : 1.5
                ctx.strokeStyle = isPrimary ? strokeCol : Qt.rgba(strokeCol.r, strokeCol.g, strokeCol.b, 0.45)
                ctx.stroke()

                if (isPrimary) {
                    for (var k = 0; k < pts.length; ++k) {
                        var isFocused = (k === editor.activeStep || k === editor.hoveredStep)
                        if (isFocused) {
                            ctx.beginPath()
                            ctx.arc(pts[k].x, pts[k].y, 13, 0, Math.PI * 2)
                            ctx.fillStyle = Qt.rgba(strokeCol.r, strokeCol.g, strokeCol.b, 0.22)
                            ctx.fill()
                        }
                        var radius = isFocused ? 8 : (k === 0 ? 4.5 : 6)
                        ctx.beginPath()
                        ctx.arc(pts[k].x, pts[k].y, radius, 0, Math.PI * 2)
                        ctx.fillStyle = k === 0 ? Theme.color.outline : strokeCol
                        ctx.fill()
                        ctx.lineWidth = 2.2
                        ctx.strokeStyle = Theme.color.surfaceContainerLow
                        ctx.stroke()
                    }
                }
            }

            if (editor.editTarget === 1) {
                drawCurve(false, false)
                drawCurve(true, true)
            } else {
                drawCurve(true, false)
                drawCurve(false, true)
            }
        }
    }

    // Pure QML live-temperature dashed indicator (decoupled from Canvas -> ZERO Canvas repaints on telemetry ticks!)
    Item {
        id: liveTempGuide
        readonly property int liveTemp: editor.editTarget === 1 ? editor.liveGpuTemp : editor.liveCpuTemp
        visible: editor.visible && liveTemp > 0 && editor.height > (editor.padT + editor.padB + 10)
        x: Math.round(editor.xForTemp(liveTemp)) - 1
        y: editor.padT
        width: 2
        height: Math.max(0, editor.height - editor.padT - editor.padB)
        clip: true
        z: 2

        Column {
            anchors.horizontalCenter: parent.horizontalCenter
            spacing: 4
            Repeater {
                model: Math.ceil(liveTempGuide.height / 8)
                delegate: Rectangle {
                    width: 2
                    height: 4
                    radius: 1
                    color: editor.editTarget === 1 ? editor.gpuColor : editor.cpuColor
                }
            }
        }
    }

    Rectangle {
        id: tooltip
        readonly property bool shown: editor.enabled && (editor.activeStep >= 0 || editor.hoveredStep >= 0) && editor.steps && editor.steps.length === 10
        visible: opacity > 0.01
        opacity: shown ? 1.0 : 0.0
        scale: shown ? 1.0 : 0.88
        Behavior on opacity { NumberAnimation { duration: 140; easing.type: Easing.OutCubic } }
        Behavior on scale { NumberAnimation { duration: 160; easing.type: Easing.OutBack } }
        Behavior on x { enabled: editor.activeStep < 0; NumberAnimation { duration: 75; easing.type: Easing.OutQuad } }
        Behavior on y { enabled: editor.activeStep < 0; NumberAnimation { duration: 75; easing.type: Easing.OutQuad } }
        radius: 12
        color: Theme.color.inverseSurface
        implicitHeight: 30
        implicitWidth: tipText.implicitWidth + 18
        z: 10

        readonly property int idx: editor.activeStep >= 0 ? editor.activeStep : Math.max(0, editor.hoveredStep)
        readonly property var stepObj: (editor.steps && editor.steps.length === 10) ? editor.steps[idx] : null
        readonly property int rawSpeed: stepObj ? (editor.editTarget === 1 ? stepObj.gpu_speed : stepObj.cpu_speed) : 0
        readonly property int maxRpm: editor.maxRpmForTarget(editor.editTarget === 1 ? 1 : 0)
        readonly property int pct: editor.rawToPercent(rawSpeed, maxRpm)
        readonly property int tempVal: editor.stepTemp(idx)

        x: Math.max(editor.padL, Math.min(editor.width - width - 8, editor.xForTemp(tempVal) - width / 2))
        y: Math.max(4, editor.yForPercent(pct) - 40)

        Text {
            id: tipText
            anchors.centerIn: parent
            color: Theme.color.inverseOnSurface
            font.pixelSize: 12
            font.weight: Font.DemiBold
            text: "档位 " + tooltip.idx + " · " + tooltip.tempVal + "°C · "
                  + (tooltip.rawSpeed * 100) + " RPM (" + tooltip.pct + "%)"
        }
    }

    MouseArea {
        anchors.fill: parent
        hoverEnabled: true
        preventStealing: true
        cursorShape: (editor.enabled && (editor.hoveredStep >= 1 || editor.activeStep >= 1)) ? Qt.SizeVerCursor : Qt.ArrowCursor

        property var dragBaseSteps: []

        function cloneSteps(src) {
            var copy = []
            if (!src || src.length < 10) return copy
            for (var i = 0; i < 10; ++i) {
                var o = src[i]
                copy.push({
                    cpu_speed: o.cpu_speed,
                    gpu_speed: o.gpu_speed,
                    cpu_down: o.cpu_down,
                    cpu_up: o.cpu_up,
                    gpu_down: o.gpu_down,
                    gpu_up: o.gpu_up
                })
            }
            return copy
        }

        function findHitStep(mx, my, allowColumnSnap) {
            if (!editor.steps || editor.steps.length < 10) return { idx: -1, direct: false }
            var isGpu = (editor.editTarget === 1)
            var maxRpm = editor.maxRpmForTarget(isGpu ? 1 : 0)
            var best = -1
            var bestDist = 28
            // Prefer draggable nodes (1..9) over locked step 0
            for (var i = 1; i < 10; ++i) {
                var s = editor.steps[i]
                var raw = isGpu ? s.gpu_speed : s.cpu_speed
                var px = editor.xForTemp(editor.stepTemp(i))
                var py = editor.yForPercent(editor.rawToPercent(raw, maxRpm))
                var d = Math.hypot(mx - px, my - py)
                if (d < bestDist) {
                    bestDist = d
                    best = i
                }
            }
            if (best >= 1) return { idx: best, direct: true }

            // On press inside the plot area, snap to nearest draggable step column so users can click-and-drag freely
            if (allowColumnSnap && mx >= editor.padL - 12 && mx <= editor.width - editor.padR + 12
                && my >= editor.padT - 12 && my <= editor.height - editor.padB + 12) {
                var bestX = 48
                for (var j = 1; j < 10; ++j) {
                    var cx = editor.xForTemp(editor.stepTemp(j))
                    var dx = Math.abs(mx - cx)
                    if (dx < bestX) {
                        bestX = dx
                        best = j
                    }
                }
                if (best >= 1) return { idx: best, direct: false }
            }

            // Fallback hover for step 0 tooltip only
            if (!allowColumnSnap) {
                var s0 = editor.steps[0]
                var raw0 = isGpu ? s0.gpu_speed : s0.cpu_speed
                var px0 = editor.xForTemp(editor.stepTemp(0))
                var py0 = editor.yForPercent(editor.rawToPercent(raw0, maxRpm))
                if (Math.hypot(mx - px0, my - py0) < 22) return { idx: 0, direct: true }
            }
            return { idx: -1, direct: false }
        }

        function dragStepToY(idx, my) {
            var base = (dragBaseSteps && dragBaseSteps.length === 10) ? dragBaseSteps : editor.steps
            if (idx < 1 || !base || base.length < 10) return
            var pct = editor.percentForY(my)
            var copy = cloneSteps(base)

            if (editor.editTarget === 0 || editor.editTarget === 2) {
                var rawCpu = editor.percentToRaw(pct, editor.maxRpmForTarget(0))
                copy[idx].cpu_speed = rawCpu
                for (var a = 1; a < idx; ++a) if (copy[a].cpu_speed > rawCpu) copy[a].cpu_speed = rawCpu
                for (var b = idx + 1; b < 10; ++b) if (copy[b].cpu_speed < rawCpu) copy[b].cpu_speed = rawCpu
            }
            if (editor.editTarget === 1 || editor.editTarget === 2) {
                var rawGpu = editor.percentToRaw(pct, editor.maxRpmForTarget(1))
                copy[idx].gpu_speed = rawGpu
                for (var c = 1; c < idx; ++c) if (copy[c].gpu_speed > rawGpu) copy[c].gpu_speed = rawGpu
                for (var d = idx + 1; d < 10; ++d) if (copy[d].gpu_speed < rawGpu) copy[d].gpu_speed = rawGpu
            }

            // Emit only (do NOT imperatively assign `editor.steps = copy`, which breaks declarative QML bindings!)
            editor.stepsModified(copy)
        }

        onPressed: function(mouse) {
            var hit = findHitStep(mouse.x, mouse.y, true)
            if (hit.idx >= 1) {
                mouse.accepted = true
                editor.activeStep = hit.idx
                editor.hoveredStep = hit.idx
                dragBaseSteps = cloneSteps(editor.steps)
                if (!hit.direct) {
                    dragStepToY(hit.idx, mouse.y)
                }
            } else {
                mouse.accepted = false
            }
        }

        onPositionChanged: function(mouse) {
            if (pressed && editor.activeStep >= 1) {
                dragStepToY(editor.activeStep, mouse.y)
            } else {
                editor.hoveredStep = findHitStep(mouse.x, mouse.y, false).idx
            }
        }

        onReleased: {
            editor.activeStep = -1
            dragBaseSteps = []
        }
        onCanceled: {
            editor.activeStep = -1
            dragBaseSteps = []
        }
        onExited: if (!pressed) editor.hoveredStep = -1
    }
}
