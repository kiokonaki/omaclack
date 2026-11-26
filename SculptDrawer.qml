import QtQuick
import qs.Commons
import qs.Ui

// Collapsible Sound Sculptor drawer: Humanize, Velocity, Key Upstroke,
// Real-time Tone (Thock <-> Crisp), Space (Dry / Desk / Studio), Frankenswitch.
Column {
  id: drawer

  property var bar: null
  property var service: null
  property color fg: Color.foreground
  property color dimFg: Qt.darker(fg, 1.45)
  property string mono: Style.font.family
  property bool expanded: false

  spacing: 0

  readonly property string summaryText: {
    if (!service) return ""
    var parts = []
    if (service.tone <= -15) parts.push("Thock")
    else if (service.tone >= 15) parts.push("Crisp")
    else parts.push("Flat")
    if (service.space !== "dry") parts.push(service.space.charAt(0).toUpperCase() + service.space.slice(1))
    if (service.upstroke) parts.push("Up")
    if (service.accentPack) parts.push("Hybrid")
    return parts.join(" · ")
  }

  function toneLabel(v) {
    if (v <= -55) return "Deep thock " + v
    if (v <= -12) return "Warm " + v
    if (v >= 55) return "Bright " + "+" + v
    if (v >= 12) return "Crisp +" + v
    return "Neutral"
  }

  function shortName(p) {
    return p.name.replace(/^(Cherry|Everglide) /, "")
  }

  component MiniChip: Button {
    property bool current: false
    fontFamily: drawer.mono
    fontSize: Style.font.caption
    foreground: drawer.fg
    selected: current
    bordered: true
    horizontalPadding: Style.space(8)
    verticalPadding: Style.space(3)
  }

  component ToggleRow: Item {
    property string title: ""
    property string subtitle: ""
    property bool checked: false
    signal toggled()
    width: parent ? parent.width : 0
    height: Math.max(col.implicitHeight, sw.implicitHeight)
    Column {
      id: col
      anchors.left: parent.left
      anchors.right: sw.left
      anchors.rightMargin: Style.space(10)
      anchors.verticalCenter: parent.verticalCenter
      spacing: Style.space(1)
      Text { textFormat: Text.PlainText; text: parent.parent.title; color: drawer.fg; font.family: drawer.mono; font.pixelSize: Style.font.body }
      Text {
        textFormat: Text.PlainText; text: parent.parent.subtitle; color: drawer.dimFg
        font.family: drawer.mono; font.pixelSize: Style.font.caption; visible: text !== ""
        width: parent.width; elide: Text.ElideRight
      }
    }
    ToggleSwitch {
      id: sw
      anchors.right: parent.right
      anchors.verticalCenter: parent.verticalCenter
      foreground: drawer.fg
      trackHeight: 18
      checked: parent.checked
      onToggled: parent.toggled()
    }
  }

  // ---- Header trigger ----
  Item {
    width: parent.width
    height: Math.max(hdrLeft.implicitHeight, hdrRight.implicitHeight) + Style.space(4)

    Row {
      id: hdrLeft
      anchors.left: parent.left
      anchors.verticalCenter: parent.verticalCenter
      spacing: Style.space(6)
      Text {
        textFormat: Text.PlainText
        text: drawer.expanded ? "▾" : "▸"
        color: drawer.expanded ? Color.accent : drawer.dimFg
        font.family: drawer.mono
        font.pixelSize: Style.font.body
        font.bold: true
      }
      PanelSectionHeader { text: "SOUND SCULPT"; foreground: drawer.fg; fontFamily: drawer.mono }
    }

    Text {
      id: hdrRight
      anchors.right: parent.right
      anchors.verticalCenter: parent.verticalCenter
      textFormat: Text.PlainText
      text: drawer.summaryText
      color: drawer.dimFg
      font.family: drawer.mono
      font.pixelSize: Style.font.caption
      font.bold: true
    }

    HoverHandler { cursorShape: Qt.PointingHandCursor }
    TapHandler { onTapped: drawer.expanded = !drawer.expanded }
  }

  // ---- Collapsible body ----
  Item {
    width: parent.width
    height: drawer.expanded ? bodyCol.implicitHeight + Style.space(10) : 0
    clip: true
    opacity: drawer.expanded ? 1 : 0
    visible: height > 0

    Behavior on height {
      NumberAnimation { duration: Style.duration(180); easing.type: Easing.Bezier; easing.bezierCurve: Style.easeOut }
    }
    Behavior on opacity {
      NumberAnimation { duration: Style.duration(150); easing.type: Easing.OutCubic }
    }

    Column {
      id: bodyCol
      y: Style.space(8)
      width: parent.width
      spacing: Style.space(9)

      ToggleRow {
        title: "Organic humanize"
        subtitle: "subtle pitch & touch variance per press"
        checked: drawer.service ? drawer.service.humanize : false
        onToggled: if (drawer.service) drawer.service.setHumanize(!drawer.service.humanize)
      }

      ToggleRow {
        title: "Velocity dynamics"
        subtitle: "louder and snappier in fast typing flow"
        checked: drawer.service ? drawer.service.velocity : false
        onToggled: if (drawer.service) drawer.service.setVelocity(!drawer.service.velocity)
      }

      ToggleRow {
        title: "Key upstroke"
        subtitle: "damped stem top-out click on key release"
        checked: drawer.service ? drawer.service.upstroke : false
        onToggled: {
          if (!drawer.service) return
          drawer.service.setUpstroke(!drawer.service.upstroke)
          if (drawer.service.upstroke) drawer.service.previewUpstroke(30)
        }
      }

      Row {
        visible: !!drawer.service && drawer.service.upstroke
        width: parent.width
        spacing: Style.space(8)
        Text {
          anchors.verticalCenter: parent.verticalCenter
          textFormat: Text.PlainText
          text: "Release " + (drawer.service ? drawer.service.upstrokeGain : 0) + "%"
          color: drawer.dimFg
          font.family: drawer.mono
          font.pixelSize: Style.font.caption
          width: Style.space(76)
        }
        PanelSlider {
          anchors.verticalCenter: parent.verticalCenter
          bar: drawer.bar
          width: parent.width - Style.space(84)
          minimum: 5; maximum: 80; step: 1; integer: true
          value: drawer.service ? drawer.service.upstrokeGain : 32
          onMoved: function(v) { if (drawer.service) drawer.service.setUpstrokeGain(v) }
          onReleased: function(v) { if (drawer.service) drawer.service.previewUpstroke(30) }
        }
      }

      // ---- Tone tilt (Thock <-> Crisp) ----
      Column {
        width: parent.width
        spacing: Style.space(4)
        Item {
          width: parent.width
          height: toneTitle.implicitHeight
          Text {
            id: toneTitle
            anchors.left: parent.left
            textFormat: Text.PlainText
            text: "Tone (Thock ↔ Crisp)"
            color: drawer.fg
            font.family: drawer.mono
            font.pixelSize: Style.font.body
          }
          Text {
            anchors.right: parent.right
            textFormat: Text.PlainText
            text: drawer.toneLabel(drawer.service ? drawer.service.tone : 0)
            color: drawer.service && drawer.service.tone !== 0 ? Color.accent : drawer.dimFg
            font.family: drawer.mono
            font.pixelSize: Style.font.caption
            font.bold: true
            HoverHandler { cursorShape: Qt.PointingHandCursor }
            TapHandler {
              onTapped: if (drawer.service) { drawer.service.setTone(0); drawer.service.preview(30) }
            }
          }
        }
        PanelSlider {
          bar: drawer.bar
          width: parent.width
          minimum: -100; maximum: 100; step: 5; integer: true
          value: drawer.service ? drawer.service.tone : 0
          onMoved: function(v) { if (drawer.service) drawer.service.setTone(v) }
          onReleased: function(v) { if (drawer.service) drawer.service.audition() }
        }
      }

      // ---- Acoustic space ----
      Item {
        width: parent.width
        height: Math.max(spaceLbl.implicitHeight, spaceChips.implicitHeight)
        Text {
          id: spaceLbl
          anchors.left: parent.left
          anchors.verticalCenter: parent.verticalCenter
          textFormat: Text.PlainText
          text: "Space"
          color: drawer.fg
          font.family: drawer.mono
          font.pixelSize: Style.font.body
        }
        Row {
          id: spaceChips
          anchors.right: parent.right
          anchors.verticalCenter: parent.verticalCenter
          spacing: Style.space(5)
          Repeater {
            model: [
              { id: "dry", label: "Dry" },
              { id: "desk", label: "Desk" },
              { id: "studio", label: "Studio" }
            ]
            MiniChip {
              required property var modelData
              text: modelData.label
              current: !!drawer.service && drawer.service.space === modelData.id
              onClicked: {
                if (!drawer.service) return
                drawer.service.setSpace(modelData.id)
                drawer.service.miniAudition()
              }
            }
          }
        }
      }

      // ---- Frankenswitch (stabilized accent pack) ----
      Column {
        width: parent.width
        spacing: Style.space(5)
        Item {
          width: parent.width
          height: frankLbl.implicitHeight
          Text {
            id: frankLbl
            anchors.left: parent.left
            textFormat: Text.PlainText
            text: "Frankenswitch"
            color: drawer.fg
            font.family: drawer.mono
            font.pixelSize: Style.font.body
          }
          Text {
            anchors.right: parent.right
            textFormat: Text.PlainText
            text: drawer.service && drawer.service.accentPackMeta
              ? "Space/Enter: " + drawer.shortName(drawer.service.accentPackMeta)
              : "Space/Enter/Shift"
            color: drawer.service && drawer.service.accentPack !== "" ? Color.accent : drawer.dimFg
            font.family: drawer.mono
            font.pixelSize: Style.font.caption
          }
        }
        Flow {
          width: parent.width
          spacing: Style.space(4)
          MiniChip {
            text: "Off"
            current: !drawer.service || drawer.service.accentPack === ""
            onClicked: if (drawer.service) drawer.service.setAccentPack("")
          }
          Repeater {
            model: drawer.service ? drawer.service.packs : []
            MiniChip {
              required property var modelData
              text: drawer.shortName(modelData)
              tooltipText: "Use " + modelData.name + " for Space, Enter, Backspace, Shift"
              current: !!drawer.service && drawer.service.accentPack === modelData.id
              onClicked: {
                if (!drawer.service) return
                drawer.service.setAccentPack(modelData.id)
                drawer.service.miniAudition()
              }
            }
          }
        }
      }
    }
  }
}
