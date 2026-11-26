import QtQuick
import Quickshell
import qs.Commons
import qs.Ui

// Omaclack v3 popup: balanced single-page panel with playable kinetic key
// cluster, favorite/shuffle pack picker, collapsible Sound Sculptor drawer,
// mouse + scroll detents, and collapsible Auto & Quiet drawer.
Panel {
  id: root
  moduleName: "io.github.diogo7dias.omaclack"
  ipcTarget: ""
  manageIpc: false

  property var anchorItem: null
  property var hostWidget: null
  property var service: null
  readonly property var barIdentity: hostWidget || root

  readonly property color fg: bar ? bar.foreground : Color.foreground
  readonly property color dimFg: Qt.darker(fg, 1.45)
  readonly property string mono: bar ? bar.fontFamily : Style.font.family
  readonly property bool live: !!service && service.connected
  readonly property bool on: service ? service.enabled : false
  readonly property bool mouseOn: service ? service.mouseEnabled : false
  readonly property var packs: service ? service.packs : []
  readonly property var mousePacks: service ? service.mousePacks : []
  property bool favsOnly: false
  property real diceSpin: 0

  onOpenedChanged: {
    if (opened && service) {
      service.pollPacks()
      service.pollStats()
    }
  }

  readonly property var kindOrder: ["clicky", "tactile", "linear", "buckling spring"]
  readonly property var visiblePacks: {
    if (!favsOnly || !service) return packs
    var favs = packs.filter(function(p) { return service.isFavorite(p.id) })
    return favs.length ? favs : packs
  }
  readonly property var packGroups: {
    var groups = [], byKind = {}, src = visiblePacks
    for (var i = 0; i < src.length; i++) {
      var k = kindOrder.indexOf(src[i].kind) >= 0 ? src[i].kind : "yours"
      if (!byKind[k]) byKind[k] = []
      byKind[k].push(src[i])
    }
    var order = kindOrder.concat(["yours"])
    for (var j = 0; j < order.length; j++) if (byKind[order[j]]) groups.push({ kind: order[j], packs: byKind[order[j]] })
    return groups
  }

  function shortName(p) { return p.name.replace(/^(Cherry|Everglide) /, "") + (p.user ? " ·" : "") }

  readonly property string statusText: !service ? "starting"
    : !live ? "daemon offline"
    : service.inputDenied ? "silent · no /dev/input access"
    : service.meetingMuted ? "muted · microphone in use"
    : service.suppressed ? "muted · " + service.activeApp
    : !service.enabled ? "off"
    : service.inQuietHours ? "quiet hours · " + service.quietPercent + "% volume"
    : (service.currentPackMeta ? service.currentPackMeta.name : "on")
      + (service.activeAppBoundPack ? " · " + service.activeApp : "")

  function switchPanel(direction) {
    if (bar && typeof bar.switchPanelFrom === "function") return bar.switchPanelFrom(root.barIdentity, direction)
    return false
  }

  Connections {
    target: root.service
    function onKeyPressed(zone, energy) {
      if (root.opened) keycap.hit()
    }
  }

  component SectionLabel: Item {
    property string text: ""
    property string rightText: ""
    width: parent ? parent.width : 0
    height: lbl.implicitHeight
    PanelSectionHeader { id: lbl; text: parent.text; foreground: root.fg; fontFamily: root.mono }
    Text {
      anchors.right: parent.right
      anchors.baseline: lbl.baseline
      textFormat: Text.PlainText
      text: parent.rightText
      color: root.dimFg
      font.family: root.mono
      font.pixelSize: Style.font.caption
      font.bold: true
    }
  }

  component Chip: Button {
    property bool current: false
    fontFamily: root.mono
    fontSize: Style.font.caption
    foreground: root.fg
    selected: current
    bordered: true
    horizontalPadding: Style.space(8)
    verticalPadding: Style.space(3)
  }

  component PackChips: Flow {
    property var list: []
    property string current: ""
    property bool allowFavorite: false
    signal picked(string id)
    signal favoriteToggled(string id)
    spacing: Style.space(5)
    Repeater {
      model: parent.list
      Chip {
        required property var modelData
        readonly property bool starred: parent.allowFavorite && !!root.service && root.service.isFavorite(modelData.id)
        text: (starred ? "★ " : "") + root.shortName(modelData)
        tooltipText: modelData.name
          + (modelData.credit ? " · " + modelData.credit : "")
          + (parent.allowFavorite ? " · right-click to " + (starred ? "unstar" : "favorite") : "")
        current: modelData.id === parent.current
        onClicked: parent.picked(modelData.id)
        onRightClicked: if (parent.allowFavorite) parent.favoriteToggled(modelData.id)
      }
    }
  }

  // Hero keycap that dips with a subtle accent bloom on every hit.
  component LiveKeycap: Item {
    id: cap
    property real travel: 0
    readonly property real lift: Style.space(5)
    implicitWidth: Style.space(44)
    implicitHeight: Style.space(44)

    function hit() { press.restart(); ring.restart() }

    SequentialAnimation {
      id: press
      NumberAnimation { target: cap; property: "travel"; to: 1; duration: Style.duration(26); easing.type: Easing.OutQuad }
      NumberAnimation { target: cap; property: "travel"; to: 0; duration: Style.duration(240); easing.type: Easing.OutBack; easing.overshoot: 2.4 }
    }

    Rectangle {
      id: ripple
      anchors.centerIn: skirt
      width: skirt.width; height: skirt.height
      radius: Style.cornerRadius
      color: "transparent"
      border.color: Color.accent
      border.width: 1
      opacity: 0
      ParallelAnimation {
        id: ring
        NumberAnimation { target: ripple; property: "scale"; from: 1.0; to: 1.5; duration: Style.duration(360); easing.type: Easing.OutCubic }
        NumberAnimation { target: ripple; property: "opacity"; from: 0.6; to: 0; duration: Style.duration(360); easing.type: Easing.OutCubic }
      }
    }

    Rectangle {
      id: skirt
      anchors.bottom: parent.bottom
      anchors.horizontalCenter: parent.horizontalCenter
      width: parent.width
      height: parent.height - cap.lift
      radius: Style.cornerRadius
      color: Util.alpha(root.fg, 0.05)
      border.color: Util.alpha(root.fg, 0.35)
      border.width: 1
    }

    Rectangle {
      id: top
      width: skirt.width - Style.space(10)
      height: skirt.height - Style.space(10)
      anchors.horizontalCenter: parent.horizontalCenter
      y: Style.space(1) + cap.travel * (cap.lift + Style.space(3))
      radius: Style.cornerRadius
      color: cap.travel > 0.05 ? Util.alpha(Color.accent, 0.14 + cap.travel * 0.22) : Util.alpha(root.fg, 0.10)
      border.color: cap.travel > 0.05 ? Color.accent : root.fg
      border.width: 1
      Text {
        anchors.centerIn: parent
        textFormat: Text.PlainText
        text: "󰌓"
        color: root.fg
        opacity: 0.8 + cap.travel * 0.2
        font.family: root.mono
        font.pixelSize: Style.font.display
      }
    }
  }

  PopupCard {
    id: popup
    anchorItem: root.anchorItem
    bar: root.bar
    owner: root.barIdentity
    open: root.opened
    contentWidth: popup.fittedContentWidth(Style.space(380))
    contentHeight: popup.fittedContentHeight(Math.min(column.implicitHeight, Style.space(760)))

    Flickable {
      anchors.fill: parent
      contentWidth: width
      contentHeight: column.implicitHeight
      clip: true
      interactive: contentHeight > height
      boundsBehavior: Flickable.StopAtBounds

      Column {
        id: column
        width: parent.width
        spacing: Style.space(11)

        // ---- hero ----
        PanelHero {
          width: parent.width
          title: "Omaclack"
          meta: root.statusText
          foreground: root.service && root.service.inputDenied ? Color.urgent : root.fg
          fontFamily: root.mono
          iconOpacity: root.on && root.live ? 1.0 : 0.5
          iconComponent: Component { LiveKeycap { id: keycapItem; Component.onCompleted: keycap.target = keycapItem } }
          trailingControl: Component {
            Row {
              spacing: Style.space(8)
              Button {
                anchors.verticalCenter: parent.verticalCenter
                iconText: "󰒟"
                iconSize: Style.font.icon
                iconRotation: root.diceSpin
                foreground: root.fg
                bordered: true
                horizontalPadding: Style.space(6)
                verticalPadding: Style.space(4)
                tooltipText: "Surprise me · shuffle pack"
                onClicked: {
                  if (!root.service) return
                  diceAnim.restart()
                  root.service.shufflePack()
                }
                NumberAnimation {
                  id: diceAnim
                  target: root
                  property: "diceSpin"
                  from: 0; to: 360
                  duration: Style.duration(360)
                  easing.type: Easing.OutCubic
                }
              }
              ToggleSwitch {
                anchors.verticalCenter: parent.verticalCenter
                foreground: root.fg
                checked: root.on
                onToggled: if (root.service) root.service.toggle()
              }
            }
          }
        }
        QtObject {
          id: keycap
          property var target: null
          function hit() { if (target) target.hit() }
        }

        // ---- playable kinetic stage + cadence oscilloscope + WPM ----
        KineticStage {
          width: parent.width
          service: root.service
          fg: root.fg
          dimFg: root.dimFg
          mono: root.mono
          active: root.opened
          onSculptRequested: sculptDrawer.expanded = !sculptDrawer.expanded
        }

        Text {
          visible: !!root.service && root.service.inputDenied
          width: parent.width
          wrapMode: Text.WordWrap
          textFormat: Text.PlainText
          text: "This session cannot read /dev/input, so no key can sound. Join the input group (see README), then log out and back in."
          color: Color.urgent
          font.family: root.mono
          font.pixelSize: Style.font.caption
        }

        // ---- keyboard ----
        Column {
          width: parent.width
          spacing: Style.space(8)
          opacity: root.on ? 1 : 0.55

          Item {
            width: parent.width
            height: Math.max(kbHdr.implicitHeight, favChip.implicitHeight)
            PanelSectionHeader { id: kbHdr; anchors.left: parent.left; anchors.verticalCenter: parent.verticalCenter; text: "KEYBOARD"; foreground: root.fg; fontFamily: root.mono }
            Row {
              anchors.right: parent.right
              anchors.verticalCenter: parent.verticalCenter
              spacing: Style.space(8)
              Chip {
                id: favChip
                visible: !!root.service && root.service.favorites.length > 0
                text: root.favsOnly ? "★ favs" : "★ " + (root.service ? root.service.favorites.length : 0)
                current: root.favsOnly
                tooltipText: "Show only ★ favorite packs (right-click any pack to star)"
                onClicked: root.favsOnly = !root.favsOnly
              }
              Text {
                anchors.verticalCenter: parent.verticalCenter
                textFormat: Text.PlainText
                text: (root.service ? root.service.volume : 0) + "%"
                color: root.dimFg
                font.family: root.mono
                font.pixelSize: Style.font.caption
                font.bold: true
              }
            }
          }

          PanelSlider {
            bar: root.bar; width: parent.width; minimum: 0; maximum: 100; step: 1; integer: true
            value: root.service ? root.service.volume : 0
            enabled: !!root.service
            onMoved: function(v) { if (root.service) root.service.setVolume(v) }
            onReleased: function(v) { if (root.service) root.service.preview(30) }
          }

          Repeater {
            model: root.packGroups
            Item {
              required property var modelData
              width: parent.width
              height: Math.max(kindLabel.implicitHeight, chips.implicitHeight)
              Text {
                id: kindLabel
                width: Style.space(70)
                y: Style.space(4)
                textFormat: Text.PlainText
                text: parent.modelData.kind.toUpperCase()
                color: root.dimFg
                font.family: root.mono
                font.pixelSize: Style.font.caption
                font.letterSpacing: 1
                wrapMode: Text.WordWrap
              }
              PackChips {
                id: chips
                anchors.left: kindLabel.right
                anchors.right: parent.right
                allowFavorite: true
                list: parent.modelData.packs
                current: root.service ? root.service.activePackId : ""
                onPicked: function(id) { if (!root.service) return; root.service.setPack(id); root.service.audition() }
                onFavoriteToggled: function(id) { if (root.service) root.service.toggleFavorite(id) }
              }
            }
          }
        }

        PanelSeparator { foreground: root.fg }

        // ---- collapsible Sound Sculptor ----
        SculptDrawer {
          id: sculptDrawer
          width: parent.width
          bar: root.bar
          service: root.service
          fg: root.fg
          dimFg: root.dimFg
          mono: root.mono
          opacity: root.on ? 1 : 0.55
        }

        PanelSeparator { foreground: root.fg }

        // ---- mouse & scroll ----
        Column {
          width: parent.width
          spacing: Style.space(8)
          opacity: root.on ? 1 : 0.55

          Item {
            width: parent.width
            height: Math.max(mouseLabel.height, mouseSwitch.implicitHeight)
            SectionLabel {
              id: mouseLabel
              anchors.verticalCenter: parent.verticalCenter
              width: parent.width - mouseSwitch.width - Style.space(10)
              text: "MOUSE"
              rightText: root.mouseOn ? (root.service ? root.service.mouseVolume : 0) + "%" : "off"
            }
            ToggleSwitch {
              id: mouseSwitch
              anchors.right: parent.right
              anchors.verticalCenter: parent.verticalCenter
              foreground: root.fg
              trackHeight: 18
              checked: root.mouseOn
              onToggled: if (root.service) root.service.setMouseEnabled(!root.service.mouseEnabled)
            }
          }
          PanelSlider {
            visible: root.mouseOn
            bar: root.bar; width: parent.width; minimum: 0; maximum: 100; step: 1; integer: true
            value: root.service ? root.service.mouseVolume : 0
            enabled: !!root.service
            onMoved: function(v) { if (root.service) root.service.setMouseVolume(v) }
            onReleased: function(v) { if (root.service) root.service.previewUpstroke(272) }
          }
          PackChips {
            visible: root.mouseOn
            width: parent.width
            list: root.mousePacks
            current: root.service ? root.service.mousePack : ""
            onPicked: function(id) { if (!root.service) return; root.service.setMousePack(id); root.service.previewUpstroke(272) }
          }
          Item {
            visible: root.mouseOn
            width: parent.width
            height: Math.max(scrollCol.implicitHeight, scrollSw.implicitHeight)
            Column {
              id: scrollCol
              anchors.left: parent.left
              anchors.right: scrollSw.left
              anchors.rightMargin: Style.space(10)
              anchors.verticalCenter: parent.verticalCenter
              spacing: Style.space(1)
              Text { textFormat: Text.PlainText; text: "Scroll detents"; color: root.fg; font.family: root.mono; font.pixelSize: Style.font.body }
              Text { textFormat: Text.PlainText; text: "mouse wheel & 2-finger touchpad scroll"; color: root.dimFg; font.family: root.mono; font.pixelSize: Style.font.caption }
            }
            ToggleSwitch {
              id: scrollSw
              anchors.right: parent.right
              anchors.verticalCenter: parent.verticalCenter
              foreground: root.fg
              trackHeight: 18
              checked: !!root.service && root.service.scrollEnabled
              onToggled: {
                if (!root.service) return
                root.service.setScrollEnabled(!root.service.scrollEnabled)
                if (root.service.scrollEnabled) root.service.previewScroll()
              }
            }
          }
          Row {
            visible: root.mouseOn && !!root.service && root.service.scrollEnabled
            spacing: Style.space(5)
            Repeater {
              model: [
                { id: "watch", label: "Watch", tip: "Silky watch-crown / aperture detent with flywheel glide" },
                { id: "marimba", label: "Marimba", tip: "Warm wooden pentatonic micro-drop" },
                { id: "ratchet", label: "Ratchet", tip: "Precision anodized mouse-wheel tactile click" }
              ]
              Chip {
                required property var modelData
                text: modelData.label
                tooltipText: modelData.tip
                current: !!root.service && root.service.scrollStyle === modelData.id
                onClicked: {
                  if (!root.service) return
                  root.service.setScrollStyle(modelData.id)
                  root.service.previewScroll()
                }
              }
            }
          }
        }

        PanelSeparator { foreground: root.fg }

        // ---- collapsible Auto, Profiles & Quiet ----
        AutoDrawer {
          id: autoDrawer
          width: parent.width
          bar: root.bar
          service: root.service
          fg: root.fg
          dimFg: root.dimFg
          mono: root.mono
          onCloseRequested: root.close()
        }

        PanelSeparator { foreground: root.fg }

        // ---- footer ----
        Item {
          width: parent.width
          height: Math.max(credit.implicitHeight, footerRow.implicitHeight)
          Text {
            id: credit
            anchors.left: parent.left
            anchors.right: footerRow.left
            anchors.rightMargin: Style.space(8)
            anchors.verticalCenter: parent.verticalCenter
            textFormat: Text.PlainText
            text: root.service && root.service.currentPackMeta ? "sounds: " + root.service.currentPackMeta.credit : ""
            color: root.dimFg
            font.family: root.mono
            font.pixelSize: Style.font.caption
            font.underline: creditHover.hovered
            elide: Text.ElideRight
            HoverHandler { id: creditHover; cursorShape: Qt.PointingHandCursor }
            TapHandler {
              onTapped: if (root.bar && root.service && root.service.currentPackMeta && root.service.currentPackMeta.source)
                root.bar.run("xdg-open " + root.service.currentPackMeta.source)
            }
          }
          Row {
            id: footerRow
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            spacing: Style.space(6)
            Chip {
              text: "packs folder"
              tooltipText: "Your own packs live here; import with tools/omaclack-import"
              onClicked: if (root.bar && root.service) root.bar.run("mkdir -p '" + root.service.userPacksDir + "' && xdg-open '" + root.service.userPacksDir + "'")
            }
            Chip {
              text: "rescan"
              onClicked: if (root.service) root.service.refreshPacks()
            }
          }
        }
      }
    }
  }
}
