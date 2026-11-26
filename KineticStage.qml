import QtQuick
import qs.Commons
import qs.Ui

// Playable kinetic keycap stage + live cadence oscilloscope + WPM/odometer.
// Click any cap to audition that sound live; real typing ripples the matching
// spatial zone (left/mid/right/space/enter/mouse) with zero keycodes leaked.
Column {
  id: stage

  property var service: null
  property color fg: Color.foreground
  property color dimFg: Qt.darker(fg, 1.45)
  property string mono: Style.font.family
  property bool active: false
  signal sculptRequested()

  spacing: Style.space(7)

  readonly property int stripBars: 36
  property var levels: []
  property real energy: 0

  function hitZone(zone, e) {
    if (!active) return
    energy = Math.min(1.5, energy * 0.55 + Math.max(0.5, e || 0.75))
    stripTick.start()
    if (zone === "left") capL.hit()
    else if (zone === "right") capR.hit()
    else if (zone === "space") capSpace.hit()
    else if (zone === "enter") capEnter.hit()
    else if (zone === "mouse" || zone === "scroll") capMouse.hit()
    else if (zone === "mod") { capL.hit(); capR.hit() }
    else capM.hit()
  }

  Connections {
    target: stage.service
    function onKeyPressed(zone, e) { stage.hitZone(zone, e) }
  }

  // Poll live stats only while panel is open.
  Timer {
    interval: 1500
    running: stage.active && !!stage.service && stage.service.connected
    repeat: true
    triggeredOnStart: true
    onTriggered: if (stage.service) stage.service.pollStats()
  }

  Timer {
    id: stripTick
    interval: 42
    repeat: true
    running: false
    onTriggered: {
      var next = stage.levels.slice(Math.max(0, stage.levels.length - stage.stripBars + 1))
      next.push(Math.min(1.0, stage.energy))
      stage.levels = next
      stage.energy *= 0.58
      var flat = stage.energy < 0.01
      for (var i = 0; flat && i < next.length; i++) if (next[i] > 0.01) flat = false
      if (flat || !stage.active) { stop(); stage.levels = [] }
    }
  }

  function formatCount(n) {
    var v = Number(n) || 0
    if (v >= 10000) return (v / 1000).toFixed(1) + "k"
    return String(v).replace(/\B(?=(\d{3})+(?!\d))/g, ",")
  }

  // Single tactile mini-keycap with skirt, spring dip, and accent ripple.
  component PlayKey: Item {
    id: k
    property string label: ""
    property int keyCode: 30
    property bool accented: false
    property bool isMouse: false
    property real travel: 0
    property real glow: 0
    readonly property real lift: Style.space(4)

    height: Style.space(32)

    function hit() {
      pressAnim.restart()
      ringAnim.restart()
    }

    SequentialAnimation {
      id: pressAnim
      ParallelAnimation {
        NumberAnimation { target: k; property: "travel"; to: 1.0; duration: Style.duration(24); easing.type: Easing.OutQuad }
        NumberAnimation { target: k; property: "glow"; to: 1.0; duration: Style.duration(24); easing.type: Easing.OutQuad }
      }
      ParallelAnimation {
        NumberAnimation { target: k; property: "travel"; to: 0.0; duration: Style.duration(210); easing.type: Easing.OutBack; easing.overshoot: 2.1 }
        NumberAnimation { target: k; property: "glow"; to: 0.0; duration: Style.duration(280); easing.type: Easing.OutCubic }
      }
    }

    Rectangle {
      id: ripple
      anchors.centerIn: skirt
      width: skirt.width
      height: skirt.height
      radius: Style.cornerRadius
      color: "transparent"
      border.color: Color.accent
      border.width: 1
      opacity: 0
      ParallelAnimation {
        id: ringAnim
        NumberAnimation { target: ripple; property: "scale"; from: 1.0; to: 1.32; duration: Style.duration(320); easing.type: Easing.OutCubic }
        NumberAnimation { target: ripple; property: "opacity"; from: 0.65; to: 0.0; duration: Style.duration(320); easing.type: Easing.OutCubic }
      }
    }

    Rectangle {
      id: skirt
      anchors.bottom: parent.bottom
      anchors.left: parent.left
      anchors.right: parent.right
      height: parent.height - k.lift
      radius: Style.cornerRadius
      color: Util.alpha(stage.fg, 0.05)
      border.color: k.accented ? Util.alpha(Color.accent, 0.55) : Util.alpha(stage.fg, 0.28)
      border.width: 1
    }

    Rectangle {
      id: face
      anchors.left: parent.left
      anchors.right: parent.right
      anchors.leftMargin: Style.space(3)
      anchors.rightMargin: Style.space(3)
      y: k.travel * (k.lift + Style.space(1))
      height: skirt.height - Style.space(4)
      radius: Style.cornerRadius
      color: k.glow > 0.02
        ? Util.alpha(Color.accent, 0.14 + k.glow * 0.24)
        : (kHover.hovered ? Util.alpha(stage.fg, 0.14) : Util.alpha(stage.fg, 0.08))
      border.color: k.glow > 0.05 ? Color.accent
        : (k.accented ? Util.alpha(Color.accent, 0.8) : Util.alpha(stage.fg, kHover.hovered ? 0.85 : 0.45))
      border.width: 1

      Text {
        anchors.centerIn: parent
        textFormat: Text.PlainText
        text: k.label
        color: stage.fg
        opacity: 0.78 + k.glow * 0.22
        font.family: stage.mono
        font.pixelSize: Style.font.caption
        font.bold: k.glow > 0.15 || k.accented
      }
    }

    HoverHandler { id: kHover; cursorShape: Qt.PointingHandCursor }
    TapHandler {
      onTapped: {
        if (!stage.service) return
        if (k.isMouse) {
          stage.service.previewUpstroke(k.keyCode)
        } else if (stage.service.upstroke) {
          stage.service.previewUpstroke(k.keyCode)
        } else {
          stage.service.preview(k.keyCode)
        }
      }
    }
  }

  // ---- Playable mini key cluster ----
  Row {
    id: cluster
    width: parent.width
    spacing: Style.space(5)
    readonly property real unit: (width - spacing * 5) / 8.2

    PlayKey { id: capL; width: cluster.unit * 1.1; label: "A"; keyCode: 30 }
    PlayKey { id: capM; width: cluster.unit * 1.1; label: "G"; keyCode: 34 }
    PlayKey { id: capR; width: cluster.unit * 1.1; label: "L"; keyCode: 38 }
    PlayKey {
      id: capSpace
      width: cluster.unit * 2.3
      label: "SPACE"
      keyCode: 57
      accented: !!stage.service && stage.service.accentPack !== ""
    }
    PlayKey {
      id: capEnter
      width: cluster.unit * 1.5
      label: "RET"
      keyCode: 28
      accented: !!stage.service && stage.service.accentPack !== ""
    }
    PlayKey {
      id: capMouse
      width: cluster.unit * 1.1
      label: "󰍽"
      keyCode: 272
      isMouse: true
    }
  }

  // ---- Live cadence oscilloscope ----
  Item {
    width: parent.width
    height: Style.space(16)
    Row {
      anchors.right: parent.right
      anchors.bottom: parent.bottom
      spacing: Style.space(2)
      Repeater {
        model: stage.stripBars
        Rectangle {
          required property int index
          readonly property real v: {
            var i = index - (stage.stripBars - stage.levels.length)
            return i >= 0 ? stage.levels[i] : 0
          }
          anchors.bottom: parent.bottom
          width: Math.max(2, (stage.width - (stage.stripBars - 1) * Style.space(2)) / stage.stripBars)
          height: Math.max(1, v * Style.space(16))
          radius: 1
          color: v > 0.55 ? Color.accent : stage.fg
          opacity: 0.16 + v * 0.84
        }
      }
    }
  }

  // ---- Telemetry & acoustic state badges ----
  Item {
    width: parent.width
    height: Math.max(telemetryText.implicitHeight, badgesRow.implicitHeight)

    Row {
      id: telemetryText
      anchors.left: parent.left
      anchors.verticalCenter: parent.verticalCenter
      spacing: Style.space(6)
      Text {
        textFormat: Text.PlainText
        text: (stage.service ? stage.service.statsWpm : 0) + " WPM"
        color: stage.service && stage.service.statsWpm >= 45 ? Color.accent : stage.fg
        font.family: stage.mono
        font.pixelSize: Style.font.caption
        font.bold: true
      }
      Text {
        textFormat: Text.PlainText
        text: "· " + stage.formatCount(stage.service ? stage.service.statsTotal : 0) + " keys"
        color: stage.dimFg
        font.family: stage.mono
        font.pixelSize: Style.font.caption
      }
    }

    Row {
      id: badgesRow
      anchors.right: parent.right
      anchors.verticalCenter: parent.verticalCenter
      spacing: Style.space(4)

      readonly property var activeTags: {
        if (!stage.service) return []
        var t = []
        if (stage.service.tone <= -15) t.push("THOCK")
        else if (stage.service.tone >= 15) t.push("CRISP")
        if (stage.service.space !== "dry") t.push(stage.service.space.toUpperCase())
        if (stage.service.upstroke) t.push("UP")
        if (stage.service.accentPack !== "") t.push("HYBRID")
        return t
      }

      Repeater {
        model: badgesRow.activeTags
        Rectangle {
          required property string modelData
          width: tagLbl.implicitWidth + Style.space(8)
          height: tagLbl.implicitHeight + Style.space(2)
          radius: Style.cornerRadius
          color: Util.alpha(Color.accent, 0.14)
          border.color: Util.alpha(Color.accent, 0.45)
          border.width: 1
          Text {
            id: tagLbl
            anchors.centerIn: parent
            textFormat: Text.PlainText
            text: parent.modelData
            color: stage.fg
            font.family: stage.mono
            font.pixelSize: Math.max(8, Style.font.caption - 1)
            font.bold: true
          }
          TapHandler { onTapped: stage.sculptRequested() }
          HoverHandler { cursorShape: Qt.PointingHandCursor }
        }
      }
    }
  }
}
