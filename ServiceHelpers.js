.pragma library

function metaFor(list, id) {
  for (var i = 0; i < list.length; i++) if (list[i].id === id) return list[i]
  return null
}

function minutes(t) {
  var m = /^(\d{1,2}):(\d{2})$/.exec(String(t || ""))
  return m ? Math.min(23, Number(m[1])) * 60 + Math.min(59, Number(m[2])) : -1
}

function computeQuiet(enabled, quietFrom, quietTo) {
  if (!enabled) return false
  var a = minutes(quietFrom), b = minutes(quietTo)
  if (a < 0 || b < 0 || a === b) return false
  var d = new Date(), now = d.getHours() * 60 + d.getMinutes()
  return a < b ? (now >= a && now < b) : (now >= a || now < b)
}

function dayStamp(ms) {
  if (!ms) return ""
  var d = new Date(ms)
  return d.getFullYear() + "-" + (d.getMonth() + 1) + "-" + d.getDate()
}

function rotationPool(packs, favorites) {
  var favs = []
  for (var i = 0; i < favorites.length; i++) {
    if (metaFor(packs, favorites[i])) favs.push(favorites[i])
  }
  if (favs.length >= 2) return favs
  var all = []
  for (var j = 0; j < packs.length; j++) all.push(packs[j].id)
  return all
}

function zoneForKey(key) {
  if (key >= 256) return "mouse"
  if (key === 57) return "space"
  if (key === 28 || key === 96) return "enter"
  if (key === 30 || key === 16 || key === 17 || key === 31 || key === 44) return "left"
  if (key === 38 || key === 25 || key === 24 || key === 37 || key === 50) return "right"
  return "mid"
}

function serializeConfig(s) {
  return JSON.stringify({
    version: 3, enabled: s.enabled, volume: s.volume, pack: s.currentPack, accentPack: s.accentPack,
    mouse: s.mouseEnabled, mousePack: s.mousePack, mouseVolume: s.mouseVolume,
    scrollEnabled: s.scrollEnabled, scrollStyle: s.scrollStyle,
    velocity: s.velocity, humanize: s.humanize, upstroke: s.upstroke, upstrokeGain: s.upstrokeGain,
    tone: s.tone, space: s.space, favorites: s.favorites, rotateMode: s.rotateMode, lastRotatedAt: s.lastRotatedAt,
    appPacks: s.appPacks, themePacks: s.themePacks, muteInMeetings: s.muteInMeetings,
    quietHours: s.quietHours, quietFrom: s.quietFrom, quietTo: s.quietTo, quietPercent: s.quietPercent,
    denylist: s.denylist
  }, null, 2) + "\n"
}

function applyConfigJson(s, text) {
  try {
    var c = JSON.parse(text)
    if (typeof c.enabled === "boolean") s.enabled = c.enabled
    if (typeof c.volume === "number") s.volume = Math.max(0, Math.min(100, Math.round(c.volume)))
    if (typeof c.mouseVolume === "number") s.mouseVolume = Math.max(0, Math.min(100, Math.round(c.mouseVolume)))
    if (typeof c.pack === "string" && c.pack) s.currentPack = c.pack
    if (typeof c.accentPack === "string") s.accentPack = c.accentPack
    if (typeof c.mouse === "boolean") s.mouseEnabled = c.mouse
    if (typeof c.mousePack === "string" && c.mousePack) s.mousePack = c.mousePack
    if (typeof c.scrollEnabled === "boolean") s.scrollEnabled = c.scrollEnabled
    if (typeof c.scrollStyle === "string" && (c.scrollStyle === "watch" || c.scrollStyle === "marimba" || c.scrollStyle === "ratchet")) s.scrollStyle = c.scrollStyle
    if (typeof c.velocity === "boolean") s.velocity = c.velocity
    if (typeof c.humanize === "boolean") s.humanize = c.humanize
    if (typeof c.upstroke === "boolean") s.upstroke = c.upstroke
    if (typeof c.upstrokeGain === "number") s.upstrokeGain = Math.max(0, Math.min(100, Math.round(c.upstrokeGain)))
    if (typeof c.tone === "number") s.tone = Math.max(-100, Math.min(100, Math.round(c.tone)))
    if (typeof c.space === "string" && (c.space === "dry" || c.space === "desk" || c.space === "studio")) s.space = c.space
    if (Array.isArray(c.favorites)) s.favorites = c.favorites.map(function(x) { return String(x) })
    if (typeof c.rotateMode === "string") s.rotateMode = c.rotateMode
    if (typeof c.lastRotatedAt === "number") s.lastRotatedAt = c.lastRotatedAt
    if (c.appPacks && typeof c.appPacks === "object" && !Array.isArray(c.appPacks)) s.appPacks = c.appPacks
    if (c.themePacks && typeof c.themePacks === "object" && !Array.isArray(c.themePacks)) s.themePacks = c.themePacks
    if (typeof c.muteInMeetings === "boolean") s.muteInMeetings = c.muteInMeetings
    if (typeof c.quietHours === "boolean") s.quietHours = c.quietHours
    if (typeof c.quietFrom === "string") s.quietFrom = c.quietFrom
    if (typeof c.quietTo === "string") s.quietTo = c.quietTo
    if (typeof c.quietPercent === "number") s.quietPercent = Math.max(0, Math.min(100, Math.round(c.quietPercent)))
    if (Array.isArray(c.denylist)) s.denylist = c.denylist.map(function(x) { return String(x).toLowerCase() })
  } catch (e) { /* keep defaults on corrupt config */ }
}
