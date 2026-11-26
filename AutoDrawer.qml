import QtQuick
import qs.Commons
import qs.Ui

// Collapsible Auto, Profiles & Quiet drawer: pack auto-rotation, per-app and
// per-theme bindings, 1-click mute active app, call mute, quiet hours, denylist.
Column {
  id: drawer

  property var bar: null
  property var service: null
  property color fg: Color.foreground
  property color dimFg: Qt.darker(fg, 1.45)
  property string mono: Style.font.family
  property bool expanded: false
  signal closeRequested()

  spacing: 0

  readonly property var appBindingEntries: {
    var out = [], m = service ? service.appPacks : ({})
    for (var k in m) out.push({ key: k, pack: m[k] })
    return out
  }
  readonly property var themeBindingEntries: {
    var out = [], m = service ? service.themePacks : ({})
    for (var k in m) out.push({ key: k, pack: m[k] })
    return out
  }

  readonly property string summaryText: {
    if (!service) return ""
    var parts = []
    if (service.rotateMode !== "off") parts.push(service.rotateMode.charAt(0).toUpperCase() + service.rotateMode.slice(1))
    if (appBindingEntries.length > 0) parts.push(appBindingEntries.length + " app" + (appBindingEntries.length > 1 ? "s" : ""))
    if (themeBindingEntries.length > 0) parts.push(themeBindingEntries.length + " theme" + (themeBindingEntries.length > 1 ? "s" : ""))
    if (service.muteInMeetings) parts.push("Calls")
    if (service.quietHours) parts.push("Quiet")
    return parts.length ? parts.join(" · ") : "Manual"
  }

  function packTitle(id) {
    if (!service) return id
    var m = service.metaFor(service.packs, id)
    return m ? m.name.replace(/^(Cherry|Everglide) /, "") : id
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
      PanelSectionHeader { text: "AUTO & QUIET"; foreground: drawer.fg; fontFamily: drawer.mono }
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

      // ---- Pack auto-rotation ----
      Column {
        width: parent.width
        spacing: Style.space(4)
        Item {
          width: parent.width
          height: Math.max(rotLbl.implicitHeight, rotRow.implicitHeight)
          Text {
            id: rotLbl
            anchors.left: parent.left
            anchors.verticalCenter: parent.verticalCenter
            textFormat: Text.PlainText
            text: "Auto-rotate"
            color: drawer.fg
            font.family: drawer.mono
            font.pixelSize: Style.font.body
          }
          Row {
            id: rotRow
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            spacing: Style.space(4)
            Repeater {
              model: [
                { id: "off", label: "Off" },
                { id: "session", label: "Session" },
                { id: "hourly", label: "Hourly" },
                { id: "daily", label: "Daily" }
              ]
              MiniChip {
                required property var modelData
                text: modelData.label
                current: !!drawer.service && drawer.service.rotateMode === modelData.id
                onClicked: if (drawer.service) drawer.service.setRotateMode(modelData.id)
              }
            }
          }
        }
        Text {
          textFormat: Text.PlainText
          text: "cycles ★ favorites when 2+ are starred, else all packs"
          color: drawer.dimFg
          font.family: drawer.mono
          font.pixelSize: Style.font.caption
        }
      }

      // ---- Active app quick bind / mute ----
      Column {
        visible: !!drawer.service && (drawer.service.activeApp !== "" || drawer.appBindingEntries.length > 0)
        width: parent.width
        spacing: Style.space(5)
        Item {
          visible: !!drawer.service && drawer.service.activeApp !== ""
          width: parent.width
          height: Math.max(appLbl.implicitHeight, appBtns.implicitHeight)
          Text {
            id: appLbl
            anchors.left: parent.left
            anchors.right: appBtns.left
            anchors.rightMargin: Style.space(6)
            anchors.verticalCenter: parent.verticalCenter
            textFormat: Text.PlainText
            text: "App: " + (drawer.service ? drawer.service.activeApp : "")
            color: drawer.fg
            font.family: drawer.mono
            font.pixelSize: Style.font.body
            elide: Text.ElideRight
          }
          Row {
            id: appBtns
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            spacing: Style.space(4)
            MiniChip {
              readonly property bool bound: !!drawer.service && drawer.service.activeAppBoundPack !== ""
              text: bound ? "Unbind" : "Bind pack"
              current: bound
              tooltipText: bound
                ? "Remove pack override for " + drawer.service.activeApp
                : "Always use current pack in " + drawer.service.activeApp
              onClicked: {
                if (!drawer.service) return
                if (bound) drawer.service.unbindAppPack(drawer.service.activeApp)
                else drawer.service.bindAppPack(drawer.service.activeApp, drawer.service.activePackId)
              }
            }
            MiniChip {
              readonly property bool muted: !!drawer.service && drawer.service.suppressed
              text: muted ? "Unmute" : "Mute app"
              current: muted
              onClicked: if (drawer.service) drawer.service.toggleMuteApp(drawer.service.activeApp)
            }
          }
        }
        Flow {
          visible: drawer.appBindingEntries.length > 0
          width: parent.width
          spacing: Style.space(4)
          Repeater {
            model: drawer.appBindingEntries
            MiniChip {
              required property var modelData
              text: modelData.key + " → " + drawer.packTitle(modelData.pack) + " ×"
              tooltipText: "Click to remove binding"
              onClicked: if (drawer.service) drawer.service.unbindAppPack(modelData.key)
            }
          }
        }
      }

      // ---- Omarchy theme quick bind ----
      Column {
        visible: !!drawer.service && (drawer.service.currentTheme !== "" || drawer.themeBindingEntries.length > 0)
        width: parent.width
        spacing: Style.space(5)
        Item {
          visible: !!drawer.service && drawer.service.currentTheme !== ""
          width: parent.width
          height: Math.max(thLbl.implicitHeight, thBtn.implicitHeight)
          Text {
            id: thLbl
            anchors.left: parent.left
            anchors.right: thBtn.left
            anchors.rightMargin: Style.space(6)
            anchors.verticalCenter: parent.verticalCenter
            textFormat: Text.PlainText
            text: "Theme: " + (drawer.service ? drawer.service.currentTheme : "")
            color: drawer.fg
            font.family: drawer.mono
            font.pixelSize: Style.font.body
            elide: Text.ElideRight
          }
          MiniChip {
            id: thBtn
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            readonly property bool bound: !!drawer.service && drawer.service.currentThemeBoundPack !== ""
            text: bound ? "Unbind" : "Bind pack"
            current: bound
            tooltipText: bound
              ? "Remove theme pack for " + drawer.service.currentTheme
              : "Switch to current pack whenever Omarchy applies " + drawer.service.currentTheme
            onClicked: {
              if (!drawer.service) return
              if (bound) drawer.service.unbindThemePack(drawer.service.currentTheme)
              else drawer.service.bindThemePack(drawer.service.currentTheme, drawer.service.activePackId)
            }
          }
        }
        Flow {
          visible: drawer.themeBindingEntries.length > 0
          width: parent.width
          spacing: Style.space(4)
          Repeater {
            model: drawer.themeBindingEntries
            MiniChip {
              required property var modelData
              text: modelData.key + " → " + drawer.packTitle(modelData.pack) + " ×"
              tooltipText: "Click to remove theme binding"
              onClicked: if (drawer.service) drawer.service.unbindThemePack(modelData.key)
            }
          }
        }
      }

      ToggleRow {
        title: "Mute in calls"
        subtitle: drawer.service && drawer.service.micInUse ? "microphone in use right now" : "while any app records the microphone"
        checked: drawer.service ? drawer.service.muteInMeetings : false
        onToggled: if (drawer.service) drawer.service.setMuteInMeetings(!drawer.service.muteInMeetings)
      }

      ToggleRow {
        title: "Quiet hours"
        subtitle: drawer.service ? drawer.service.quietFrom + " – " + drawer.service.quietTo + " at " + drawer.service.quietPercent + "%" : ""
        checked: drawer.service ? drawer.service.quietHours : false
        onToggled: if (drawer.service) drawer.service.setQuietHours(!drawer.service.quietHours)
      }

      Row {
        visible: !!drawer.service && drawer.service.quietHours
        width: parent.width
        spacing: Style.space(6)
        TextField {
          id: fromField; width: Style.space(64); foreground: drawer.fg; font.family: drawer.mono; font.pixelSize: Style.font.caption
          text: drawer.service ? drawer.service.quietFrom : ""
          onEditingFinished: if (drawer.service) drawer.service.setQuietRange(text, toField.text)
        }
        Text { anchors.verticalCenter: parent.verticalCenter; textFormat: Text.PlainText; text: "to"; color: drawer.dimFg; font.family: drawer.mono; font.pixelSize: Style.font.caption }
        TextField {
          id: toField; width: Style.space(64); foreground: drawer.fg; font.family: drawer.mono; font.pixelSize: Style.font.caption
          text: drawer.service ? drawer.service.quietTo : ""
          onEditingFinished: if (drawer.service) drawer.service.setQuietRange(fromField.text, text)
        }
        PanelSlider {
          anchors.verticalCenter: parent.verticalCenter
          bar: drawer.bar; width: parent.width - fromField.width - toField.width - Style.space(40)
          minimum: 0; maximum: 100; step: 5; integer: true
          value: drawer.service ? drawer.service.quietPercent : 0
          onMoved: function(v) { if (drawer.service) drawer.service.setQuietPercent(v) }
        }
      }

      TextField {
        width: parent.width
        foreground: drawer.fg
        font.family: drawer.mono
        font.pixelSize: Style.font.caption
        placeholderText: drawer.service && drawer.service.activeApp !== "" ? "ignore apps, e.g. " + drawer.service.activeApp : "ignore apps by id, comma separated"
        text: drawer.service ? drawer.service.denylistText() : ""
        onEditingFinished: if (drawer.service) drawer.service.setDenylistText(text)
        Keys.onEscapePressed: drawer.closeRequested()
      }
    }
  }
}
