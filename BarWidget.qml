import QtQuick
import qs.Commons
import qs.Ui

// Kinetic bar entry: reacts to live typing with a micro keycap dip and an
// accent cadence pip beneath the glyph. Left click toggles panel, right click
// toggles mute, middle click cycles favorite packs, wheel nudges volume.
BarWidget {
  id: root
  moduleName: "io.github.diogo7dias.omaclack"

  readonly property var service: bar && bar.shell && typeof bar.shell.serviceFor === "function"
    ? bar.shell.serviceFor("io.github.diogo7dias.omaclack") : null
  readonly property bool soundOn: service ? (service.enabled && !service.suppressed && !service.meetingMuted) : false

  readonly property bool opened: panelLoader.item ? panelLoader.item.opened === true : false
  function open() { if (panelLoader.item) panelLoader.item.open() }
  function close() { if (panelLoader.item) panelLoader.item.close() }
  function togglePanel() { if (panelLoader.item) panelLoader.item.toggle() }
  readonly property bool popoutSwitchClosing: panelLoader.item ? panelLoader.item.popoutSwitchClosing === true : false
  function closeForPopoutSwitch() { if (panelLoader.item) panelLoader.item.closeForPopoutSwitch() }

  // Live typing kinetic pulse (decays to 0 and stops timer when idle).
  property real pulse: 0
  property real dip: 0

  Connections {
    target: root.service
    function onKeyPressed(zone, energy) {
      if (!root.soundOn) return
      root.pulse = Math.min(1.0, root.pulse * 0.45 + Math.max(0.4, energy))
      dipAnim.restart()
      pulseDecay.start()
    }
    function onPackSwitched(name) {
      root.pulse = 1.0
      dipAnim.restart()
      pulseDecay.start()
    }
  }

  SequentialAnimation {
    id: dipAnim
    NumberAnimation { target: root; property: "dip"; to: 1.0; duration: Style.duration(26); easing.type: Easing.OutQuad }
    NumberAnimation { target: root; property: "dip"; to: 0.0; duration: Style.duration(170); easing.type: Easing.OutCubic }
  }

  Timer {
    id: pulseDecay
    interval: 55
    repeat: true
    running: false
    onTriggered: {
      root.pulse *= 0.72
      if (root.pulse < 0.02) {
        root.pulse = 0
        stop()
      }
    }
  }

  function injectPanel() {
    var target = panelLoader.item
    if (!target) return
    if ("bar" in target) target.bar = root.bar
    if ("settings" in target) target.settings = root.settings
    if ("anchorItem" in target) target.anchorItem = button
    if ("hostWidget" in target) target.hostWidget = root
    if ("service" in target) target.service = root.service
  }

  onBarChanged: injectPanel()
  onServiceChanged: injectPanel()

  implicitWidth: button.implicitWidth
  implicitHeight: button.implicitHeight

  Loader {
    id: panelLoader
    active: true
    source: Qt.resolvedUrl("Panel.qml")
    visible: false
    onLoaded: { root.injectPanel(); Qt.callLater(root.injectPanel) }
    onStatusChanged: if (status === Loader.Error) console.warn("omaclack: Panel.qml failed to load:", sourceComponent ? sourceComponent.errorString() : "")
  }

  BarIconButton {
    id: button
    anchors.fill: parent
    bar: root.bar
    dimmed: !root.soundOn
    active: root.opened
    tooltipText: root.service
      ? (root.soundOn
         ? "Omaclack · "
           + (root.service.currentPackMeta ? root.service.currentPackMeta.name : root.service.activePackId)
           + (root.service.accentPack ? " + hybrid" : "")
           + " · " + root.service.volume + "% · mid-click: next pack"
         : "Omaclack · off")
      : "Omaclack · starting"

    iconComponent: Component {
      Item {
        implicitWidth: Style.bar.iconCanvas
        implicitHeight: Style.bar.iconCanvas

        Text {
          anchors.centerIn: parent
          anchors.verticalCenterOffset: root.dip * 1.6 - 0.5
          scale: 1.0 - root.dip * 0.09
          textFormat: Text.PlainText
          text: root.soundOn ? "󰌓" : "󰌐"
          color: button.active && button.useActiveColor ? button.activeColor : button.foreground
          font.family: button.fontFamily
          font.pixelSize: button.fontSize
          renderType: Text.NativeRendering
        }

        // Reactive accent cadence bar beneath the glyph; invisible when idle.
        Rectangle {
          anchors.horizontalCenter: parent.horizontalCenter
          anchors.bottom: parent.bottom
          width: Math.max(2, parent.width * (0.25 + root.pulse * 0.65))
          height: 2
          radius: 1
          color: Color.accent
          opacity: root.soundOn ? root.pulse * 0.92 : 0
          visible: opacity > 0.01
        }
      }
    }

    onPressed: function(b) {
      if (b === Qt.RightButton) { if (root.service) root.service.toggle() }
      else if (b === Qt.MiddleButton) { if (root.service) root.service.cyclePack(1) }
      else root.togglePanel()
    }
    onWheelMoved: function(delta) {
      if (!root.service) return
      root.service.setVolume(root.service.volume + (delta > 0 ? 5 : -5))
    }
  }
}
