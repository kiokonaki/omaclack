import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Wayland
import Quickshell.Services.Pipewire
import "ServiceHelpers.js" as H

// Omaclack service: owns the omaclackd helper, persisted v3 settings, live DSP
// sculpt controls, favorites/rotation, and app/theme pack bindings.
Item {
  id: root

  property var shell: null
  property var manifest: null

  readonly property string pluginId: "io.github.diogo7dias.omaclack"
  readonly property string pluginDir: Qt.resolvedUrl(".").toString().replace(/^file:\/\//, "")
  readonly property string home: Quickshell.env("HOME")
  readonly property string configHome: Quickshell.env("XDG_CONFIG_HOME") || (home + "/.config")
  readonly property string stateHome: Quickshell.env("XDG_STATE_HOME") || (home + "/.local/state")
  readonly property string runtimeDir: (Quickshell.env("XDG_RUNTIME_DIR") || "/tmp") + "/omaclack"
  readonly property string socketPath: runtimeDir + "/ctl.sock"
  readonly property string configPath: configHome + "/omarchy/omaclack.json"
  readonly property string userPacksDir: configHome + "/omarchy/omaclack/packs"
  readonly property string themeNamePath: stateHome + "/omarchy/current/theme.name"

  // ---- user state (persisted) ----
  property bool enabled: true
  property int volume: 70
  property int mouseVolume: 70
  property string currentPack: "mx-blue"
  property string accentPack: ""
  property bool mouseEnabled: true
  property string mousePack: "logitech"
  property bool scrollEnabled: true
  property string scrollStyle: "ratchet"
  property bool velocity: true
  property bool humanize: true
  property bool upstroke: true
  property int upstrokeGain: 32
  property int tone: -8
  property string space: "desk"
  property var favorites: ["eg-purple", "topre", "nk-cream", "model-m"]
  property string rotateMode: "off"
  property double lastRotatedAt: 0
  property var appPacks: ({})
  property var themePacks: ({})
  property var denylist: []
  property bool muteInMeetings: true
  property bool quietHours: false
  property string quietFrom: "22:00"
  property string quietTo: "07:00"
  property int quietPercent: 40

  // ---- live state ----
  property var packs: []
  property var mousePacks: []
  property bool connected: false
  property bool inputDenied: false
  property string backendName: ""
  property string currentTheme: ""
  property string loadedPack: ""
  property int statsWpm: 0
  property int statsKpm: 0
  property int statsTotal: 0
  property var statsRhythm: []
  property bool startupRotationDone: false

  function metaFor(list, id) { return H.metaFor(list, id) }
  readonly property string activePackId: loadedPack || currentPack
  readonly property var currentPackMeta: H.metaFor(packs, activePackId)
  readonly property var accentPackMeta: accentPack ? H.metaFor(packs, accentPack) : null

  readonly property var activeToplevel: ToplevelManager.activeToplevel
  readonly property string activeApp: activeToplevel && activeToplevel.appId ? String(activeToplevel.appId).toLowerCase() : ""
  readonly property bool suppressed: activeApp !== "" && denylist.indexOf(activeApp) >= 0
  readonly property string activeAppBoundPack: activeApp !== "" && appPacks[activeApp] ? String(appPacks[activeApp]) : ""
  readonly property string currentThemeBoundPack: currentTheme !== "" && themePacks[currentTheme] ? String(themePacks[currentTheme]) : ""

  onActiveAppChanged: applyActiveAppPack()

  function applyActiveAppPack() {
    if (!connected || !configLoaded) return
    var target = activeAppBoundPack || currentPack
    if (target && target !== loadedPack) {
      loadedPack = target
      send({ cmd: "load", pack: target })
    }
  }

  FileView {
    id: themeFile
    path: root.themeNamePath
    watchChanges: true
    printErrors: false
    onLoaded: root.onThemeObserved(text(), false)
    onFileChanged: reload()
  }

  function onThemeObserved(raw, fromHook) {
    var slug = String(raw || "").trim().toLowerCase()
    if (!slug) return
    var changed = slug !== currentTheme
    currentTheme = slug
    if ((changed || fromHook) && configLoaded && themePacks[slug]) {
      var target = String(themePacks[slug])
      if (target && target !== currentPack) {
        currentPack = target
        loadedPack = target
        send({ cmd: "load", pack: target })
        save()
      }
    }
  }

  // Microphone capture stream detection.
  readonly property var captureNodes: {
    var n = Pipewire.nodes.values, out = []
    for (var i = 0; i < n.length; i++) {
      if (n[i] && n[i].isStream && n[i].isSink === false) out.push(n[i])
    }
    return out
  }
  PwObjectTracker { objects: root.captureNodes }
  property bool micInUse: false
  function scanMic() {
    var nodes = root.captureNodes, found = false
    for (var i = 0; i < nodes.length && !found; i++) {
      var n = nodes[i]
      if (n && n.audio && String(n.name || "").indexOf("omaclack") < 0) found = true
    }
    micInUse = found
  }
  Connections {
    target: Pipewire.nodes
    function onObjectInsertedPost() { Qt.callLater(root.scanMic) }
    function onObjectRemovedPost() { Qt.callLater(root.scanMic) }
  }
  Timer { interval: 5000; running: root.muteInMeetings; repeat: true; triggeredOnStart: true; onTriggered: root.scanMic() }
  readonly property bool meetingMuted: muteInMeetings && micInUse

  // Quiet hours.
  property bool inQuietHours: false
  Timer { interval: 30000; running: root.quietHours; repeat: true; triggeredOnStart: true; onTriggered: root.inQuietHours = H.computeQuiet(root.quietHours, root.quietFrom, root.quietTo) }
  onQuietHoursChanged: inQuietHours = H.computeQuiet(quietHours, quietFrom, quietTo)
  onQuietFromChanged: inQuietHours = H.computeQuiet(quietHours, quietFrom, quietTo)
  onQuietToChanged: inQuietHours = H.computeQuiet(quietHours, quietFrom, quietTo)
  readonly property real volumeScale: inQuietHours ? quietPercent / 100 : 1
  onVolumeScaleChanged: pushVolumes()
  onQuietPercentChanged: if (inQuietHours) pushVolumes()

  readonly property bool effectiveMuted: !enabled || suppressed || meetingMuted
  onEffectiveMutedChanged: send({ cmd: "mute", toggle: effectiveMuted })

  Timer {
    interval: 300000
    running: root.configLoaded && (root.rotateMode === "hourly" || root.rotateMode === "daily")
    repeat: true
    onTriggered: root.maybeRotate(false)
  }

  function maybeRotate(isStartup) {
    if (!configLoaded || !connected || packs.length < 2 || rotateMode === "off") return
    var now = Date.now(), due = false
    if (rotateMode === "session") due = isStartup && !startupRotationDone
    else if (rotateMode === "hourly") due = (now - lastRotatedAt) >= 3600000
    else if (rotateMode === "daily") due = H.dayStamp(now) !== H.dayStamp(lastRotatedAt)
    if (isStartup) startupRotationDone = true
    if (!due) return
    var pool = H.rotationPool(packs, favorites)
    var choices = pool.filter(function(id) { return id !== currentPack })
    if (!choices.length) return
    lastRotatedAt = now
    setPack(choices[Math.floor(Math.random() * choices.length)])
  }

  // ---- public API ----
  function setEnabled(v) { enabled = !!v; save() }
  function toggle() { setEnabled(!enabled) }
  function setVolume(v) {
    volume = Math.max(0, Math.min(100, Math.round(Number(v) || 0)))
    send({ cmd: "volume", value: Math.round(volume * volumeScale) })
    save()
  }
  function setMouseVolume(v) {
    mouseVolume = Math.max(0, Math.min(100, Math.round(Number(v) || 0)))
    send({ cmd: "mousevolume", value: Math.round(mouseVolume * volumeScale) })
    save()
  }
  function pushVolumes() {
    send({ cmd: "volume", value: Math.round(volume * volumeScale) })
    send({ cmd: "mousevolume", value: Math.round(mouseVolume * volumeScale) })
  }
  function setPack(name) {
    if (!name) return
    currentPack = String(name)
    loadedPack = currentPack
    send({ cmd: "load", pack: currentPack })
    var m = H.metaFor(packs, currentPack)
    packSwitched(m ? m.name : currentPack)
    save()
  }
  function setAccentPack(name) { accentPack = String(name || ""); send({ cmd: "accentpack", pack: accentPack }); save() }
  function setMousePack(name) { if (!name) return; mousePack = String(name); send({ cmd: "mousepack", pack: mousePack }); save() }
  function setMouseEnabled(v) { mouseEnabled = !!v; send({ cmd: "mouse", value: mouseEnabled }); save() }
  function setScrollEnabled(v) { scrollEnabled = !!v; send({ cmd: "scroll", value: scrollEnabled }); save() }
  function setScrollStyle(st) {
    var s = String(st || "ratchet").toLowerCase()
    if (s !== "watch" && s !== "marimba" && s !== "ratchet") return
    scrollStyle = s; send({ cmd: "scrollstyle", value: scrollStyle }); save()
  }
  readonly property var scrollPreviewDeltas: [1, 1, 1, -1, -1]
  property int scrollPreviewStep: 0
  function fireScrollPreviewStep() {
    var d = root.scrollPreviewDeltas[root.scrollPreviewStep]
    root.send({ cmd: "scrolltick", delta: d })
    root.keyPressed("scroll", 0.55)
    root.scrollPreviewStep++
    if (root.scrollPreviewStep < root.scrollPreviewDeltas.length) scrollPreviewTimer.start()
  }
  Timer { id: scrollPreviewTimer; interval: 85; onTriggered: root.fireScrollPreviewStep() }
  function previewScroll() { scrollPreviewTimer.stop(); scrollPreviewStep = 0; fireScrollPreviewStep() }
  function setVelocity(v) { velocity = !!v; send({ cmd: "velocity", value: velocity }); save() }
  function setHumanize(v) { humanize = !!v; send({ cmd: "humanize", value: humanize }); save() }
  function setUpstroke(v) { upstroke = !!v; send({ cmd: "upstroke", value: upstroke, gain: upstrokeGain }); save() }
  function setUpstrokeGain(v) {
    upstrokeGain = Math.max(0, Math.min(100, Math.round(Number(v) || 0)))
    send({ cmd: "upstroke", value: upstroke, gain: upstrokeGain })
    save()
  }
  function setTone(v) {
    tone = Math.max(-100, Math.min(100, Math.round(Number(v) || 0)))
    send({ cmd: "tone", value: tone })
    save()
  }
  function setSpace(sp) {
    var s = String(sp || "dry").toLowerCase()
    if (s !== "dry" && s !== "desk" && s !== "studio") return
    space = s; send({ cmd: "space", value: space }); save()
  }
  function setRotateMode(mode) {
    var m = String(mode || "off")
    if (m !== "off" && m !== "session" && m !== "hourly" && m !== "daily") return
    rotateMode = m
    if (m !== "off" && !lastRotatedAt) lastRotatedAt = Date.now()
    save()
  }

  function isFavorite(id) { return favorites.indexOf(id) >= 0 }
  function toggleFavorite(id) {
    if (!id) return
    var next = favorites.slice(), idx = next.indexOf(id)
    if (idx >= 0) next.splice(idx, 1); else next.push(id)
    favorites = next; save()
  }
  function cyclePack(step) {
    var pool = H.rotationPool(packs, favorites)
    if (!pool.length) return
    var cur = pool.indexOf(activePackId)
    setPack(pool[((cur < 0 ? 0 : cur) + (step || 1) + pool.length) % pool.length])
    miniAudition()
  }
  function shufflePack() {
    var choices = H.rotationPool(packs, favorites).filter(function(id) { return id !== activePackId })
    if (!choices.length) return
    setPack(choices[Math.floor(Math.random() * choices.length)])
    audition()
  }

  function bindAppPack(appId, packId) {
    var app = String(appId || "").trim().toLowerCase()
    if (!app || !packId) return
    var next = Object.assign({}, appPacks); next[app] = String(packId)
    appPacks = next; applyActiveAppPack(); save()
  }
  function unbindAppPack(appId) {
    var app = String(appId || "").trim().toLowerCase()
    if (!app || !appPacks[app]) return
    var next = Object.assign({}, appPacks); delete next[app]
    appPacks = next; applyActiveAppPack(); save()
  }
  function toggleMuteApp(appId) {
    var app = String(appId || "").trim().toLowerCase()
    if (!app) return
    var next = denylist.slice(), idx = next.indexOf(app)
    if (idx >= 0) next.splice(idx, 1); else next.push(app)
    denylist = next; save()
  }
  function bindThemePack(slug, packId) {
    var th = String(slug || "").trim().toLowerCase()
    if (!th || !packId) return
    var next = Object.assign({}, themePacks); next[th] = String(packId)
    themePacks = next; save()
  }
  function unbindThemePack(slug) {
    var th = String(slug || "").trim().toLowerCase()
    if (!th || !themePacks[th]) return
    var next = Object.assign({}, themePacks); delete next[th]
    themePacks = next; save()
  }

  function setMuteInMeetings(v) { muteInMeetings = !!v; save() }
  function setQuietHours(v) { quietHours = !!v; save() }
  function setQuietRange(from, to) {
    if (H.minutes(from) >= 0) quietFrom = String(from)
    if (H.minutes(to) >= 0) quietTo = String(to)
    save()
  }
  function setQuietPercent(v) { quietPercent = Math.max(0, Math.min(100, Math.round(Number(v) || 0))); save() }
  function setDenylistText(text) {
    denylist = String(text || "").split(",").map(function(s) { return s.trim().toLowerCase() }).filter(function(s) { return s !== "" })
    save()
  }
  function denylistText() { return denylist.join(", ") }

  function preview(key) {
    var k = key === undefined ? 30 : key
    send({ cmd: "play", key: k })
    keyPressed(H.zoneForKey(k), 0.9)
  }
  function previewUpstroke(key) {
    var k = key === undefined ? 30 : key
    send({ cmd: "play", key: k, down: true })
    keyPressed(H.zoneForKey(k), 0.85)
    upstrokePreviewTimer.keyCode = k
    upstrokePreviewTimer.restart()
  }
  Timer { id: upstrokePreviewTimer; property int keyCode: 30; interval: 70; onTriggered: root.send({ cmd: "play", key: keyCode, down: false }) }

  function pollPacks() { send({ cmd: "status" }) }
  function pollStats() { if (connected) send({ cmd: "stats" }) }
  function refreshPacks() {
    send({ cmd: "status" })
    if (activePackId) send({ cmd: "load", pack: activePackId })
    if (accentPack) send({ cmd: "accentpack", pack: accentPack })
    if (mousePack) send({ cmd: "mousepack", pack: mousePack })
  }

  readonly property var fullAuditionKeys: [30, 34, 38, 20, 57, 28]
  readonly property var fullAuditionGaps: [0, 88, 76, 108, 95, 130]
  readonly property var quickAuditionKeys: [30, 34, 57]
  readonly property var quickAuditionGaps: [0, 75, 95]
  property var activeAuditionKeys: fullAuditionKeys
  property var activeAuditionGaps: fullAuditionGaps
  property int auditionStep: 0
  Timer {
    id: auditionTimer
    onTriggered: {
      root.preview(root.activeAuditionKeys[root.auditionStep])
      root.auditionStep++
      if (root.auditionStep < root.activeAuditionKeys.length) { interval = root.activeAuditionGaps[root.auditionStep]; start() }
    }
  }
  function audition() { activeAuditionKeys = fullAuditionKeys; activeAuditionGaps = fullAuditionGaps; auditionStep = 0; auditionTimer.interval = 1; auditionTimer.restart() }
  function miniAudition() { activeAuditionKeys = quickAuditionKeys; activeAuditionGaps = quickAuditionGaps; auditionStep = 0; auditionTimer.interval = 1; auditionTimer.restart() }

  signal keyPressed(string zone, real energy)
  signal packSwitched(string packName)

  // ---- persistence ----
  property bool configLoaded: false
  FileView {
    id: configFile
    path: root.configPath
    printErrors: false
    atomicWrites: true
    onLoaded: { H.applyConfigJson(root, text()); root.configLoaded = true; root.inQuietHours = H.computeQuiet(root.quietHours, root.quietFrom, root.quietTo); root.pushState() }
    onLoadFailed: { root.configLoaded = true; root.save(); root.pushState() }
  }
  Timer { id: saveDebounce; interval: 250; onTriggered: root.flushSave() }
  function save() { if (!configLoaded) return; saveDebounce.restart() }
  function flushSave() { if (!configLoaded) return; saveDebounce.stop(); configFile.setText(H.serializeConfig(root)) }

  // ---- daemon process ----
  Process {
    id: daemon
    command: [root.pluginDir + "bin/omaclackd", "--socket=" + root.socketPath]
    stdinEnabled: true
    running: true
    stdout: SplitParser { splitMarker: "\n"; onRead: function(line) { root.handleLine(line) } }
    onExited: function(code, status) { root.connected = false; restartTimer.interval = code === 2 ? 1500 : 2000; restartTimer.restart() }
  }
  Timer { id: restartTimer; interval: 2000; onTriggered: daemon.running = true }

  function send(obj) { if (!daemon.running) return; try { daemon.write(JSON.stringify(obj) + "\n") } catch (e) { } }

  function pushState() {
    if (!connected || !configLoaded) return
    var initialPack = activeAppBoundPack || currentPack
    loadedPack = initialPack
    send({ cmd: "load", pack: initialPack })
    send({ cmd: "accentpack", pack: accentPack })
    send({ cmd: "mousepack", pack: mousePack })
    pushVolumes()
    send({ cmd: "mouse", value: mouseEnabled })
    send({ cmd: "scroll", value: scrollEnabled })
    send({ cmd: "scrollstyle", value: scrollStyle })
    send({ cmd: "velocity", value: velocity })
    send({ cmd: "humanize", value: humanize })
    send({ cmd: "upstroke", value: upstroke, gain: upstrokeGain })
    send({ cmd: "tone", value: tone })
    send({ cmd: "space", value: space })
    send({ cmd: "mute", toggle: effectiveMuted })
    send({ cmd: "status" })
    maybeRotate(true)
  }

  function handleLine(line) {
    var msg
    try { msg = JSON.parse(line) } catch (e) { return }
    if (!msg) return
    if (msg.evt === "key") { keyPressed(typeof msg.zone === "string" ? msg.zone : "mid", typeof msg.energy === "number" ? msg.energy : 0.75); return }
    if (msg.evt === "theme") { onThemeObserved(msg.slug, true); return }
    if (typeof msg.denied === "boolean") inputDenied = msg.denied
    if (typeof msg.backend === "string") backendName = msg.backend
    if (Array.isArray(msg.packs)) packs = msg.packs
    if (Array.isArray(msg.mouse_packs)) mousePacks = msg.mouse_packs
    if (typeof msg.kpm === "number" && Array.isArray(msg.rhythm)) {
      statsKpm = msg.kpm
      statsWpm = typeof msg.wpm === "number" ? msg.wpm : Math.round(msg.kpm / 5)
      statsTotal = typeof msg.total === "number" ? msg.total : statsTotal
      statsRhythm = msg.rhythm
    }
    if (msg.evt === "hello") { connected = true; pushState() }
    if (msg.ok === false && msg.error && String(msg.error).indexOf("default.opus") >= 0) {
      var err = String(msg.error)
      if (err.indexOf("/mouse/") >= 0) {
        if (mousePacks.length) setMousePack(H.metaFor(mousePacks, "logitech") ? "logitech" : mousePacks[0].id)
      } else if (packs.length) {
        setPack(H.metaFor(packs, "mx-blue") ? "mx-blue" : packs[0].id)
      }
    }
  }

  property bool devMode: false
  FileView { id: devMarker; path: root.pluginDir + ".dev"; printErrors: false; onLoaded: root.devMode = true; onLoadFailed: root.devMode = false }
  IpcHandler {
    target: "omaclack.dev"
    enabled: root.devMode
    function reloadShell(): string { Qt.callLater(function() { Quickshell.reload(false) }); return "ok" }
  }

  Component.onDestruction: { if (saveDebounce.running) root.flushSave(); send({ cmd: "quit" }); daemon.running = false }
}
