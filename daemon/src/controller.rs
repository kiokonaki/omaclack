//! Controller state, sound dispatch, DSP config, and IPC command handling.

use crate::{dsp, packs, player, stats, KEY_MAX_KEYBOARD};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

const RELEASE_GAIN: f32 = 0.7;
const SCROLL_DEBOUNCE_MS: f64 = 28.0;
const UPSTROKE_MAX_FRAMES: usize = 1440; // ~30 ms damped stem top-out
const SCROLL_MAX_FRAMES: usize = 768;    // fallback for SpawnPlayer

/// All daemon state: packs, playback backend, DSP config, settings and stats.
pub struct Controller {
    pub player: Box<dyn player::Player>,
    pack_roots: Vec<PathBuf>,
    mouse_roots: Vec<PathBuf>,
    pack: Option<packs::Pack>,
    accent_pack: Option<packs::Pack>,
    mouse_pack: Option<packs::Pack>,
    stats: stats::Stats,
    enabled: bool,
    mouse_enabled: bool,
    scroll_enabled: bool,
    scroll_style: dsp::ScrollStyle,
    scroll_bank: dsp::ScrollBank,
    velocity: bool,
    humanize: bool,
    upstroke: bool,
    upstroke_gain: f32,
    dsp_cfg: dsp::DspConfig,
    humanizer: dsp::Humanizer,
    pub flow_ema: f32,
    scroll_ema: f32,
    volume: f32,
    mouse_volume: f32,
    last_press: Option<Instant>,
    last_mouse_press: Option<(u16, Instant)>,
    last_scroll_ms: f64,
    devices: HashMap<String, u64>,
    epoch: Instant,
}

impl Controller {
    pub fn new(player: Box<dyn player::Player>, sounds: PathBuf, user: PathBuf) -> Self {
        let pack_roots = vec![sounds.clone(), user.clone()];
        let mouse_roots = vec![sounds.join("mouse"), user.join("mouse")];
        let seed = std::process::id().wrapping_mul(0x9e37_79b9) ^ 0x517c_c1b7;
        let mut c = Controller {
            player, pack_roots, mouse_roots, pack: None, accent_pack: None, mouse_pack: None,
            stats: stats::Stats::new(),
            enabled: true, mouse_enabled: true, scroll_enabled: false,
            scroll_style: dsp::ScrollStyle::Ratchet,
            scroll_bank: dsp::ScrollBank::new(),
            velocity: true, humanize: true, upstroke: false, upstroke_gain: 0.30,
            dsp_cfg: dsp::DspConfig::default(),
            humanizer: dsp::Humanizer::new(seed),
            flow_ema: 0.0, scroll_ema: 0.0,
            volume: 0.7, mouse_volume: 0.7,
            last_press: None, last_mouse_press: None, last_scroll_ms: -1000.0,
            devices: HashMap::new(), epoch: Instant::now(),
        };
        let first = packs::first_or_none(&packs::list_packs(&c.pack_roots), "mx-blue");
        if let Some(f) = first { let _ = c.load_pack(&f); }
        let first = packs::first_or_none(&packs::list_packs(&c.mouse_roots), "logitech");
        if let Some(f) = first { let _ = c.load_mouse_pack(&f); }
        c
    }

    fn sync_cache(&mut self) {
        let mut active: Vec<&packs::Pack> = Vec::with_capacity(3);
        if let Some(p) = self.pack.as_ref() { active.push(p); }
        if let Some(p) = self.accent_pack.as_ref() { active.push(p); }
        if let Some(p) = self.mouse_pack.as_ref() { active.push(p); }
        self.player.retain_packs(&active);
    }

    fn load_pack(&mut self, name: &str) -> Result<String, String> {
        let p = packs::Pack::load(name, &self.pack_roots)?;
        self.pack = Some(p);
        self.sync_cache();
        Ok(name.to_string())
    }

    fn load_accent_pack(&mut self, name: &str) -> Result<Option<String>, String> {
        if name.is_empty() {
            self.accent_pack = None;
            self.sync_cache();
            return Ok(None);
        }
        let p = packs::Pack::load(name, &self.pack_roots)?;
        self.accent_pack = Some(p);
        self.sync_cache();
        Ok(Some(name.to_string()))
    }

    fn load_mouse_pack(&mut self, name: &str) -> Result<String, String> {
        let p = packs::Pack::load(name, &self.mouse_roots)?;
        self.mouse_pack = Some(p);
        self.sync_cache();
        Ok(name.to_string())
    }

    pub fn now_s(&self) -> f64 { self.epoch.elapsed().as_secs_f64() }

    pub fn status(&self) -> Value {
        let mut devs: Vec<(&String, &u64)> = self.devices.iter().collect();
        devs.sort_by(|a, b| b.1.cmp(a.1));
        json!({
            "ok": true,
            "pack": self.pack.as_ref().map(|p| p.name.clone()),
            "accent_pack": self.accent_pack.as_ref().map(|p| p.name.clone()),
            "packs": packs::list_packs(&self.pack_roots).iter().map(|p| packs::pack_meta(p, &self.pack_roots)).collect::<Vec<_>>(),
            "mouse_pack": self.mouse_pack.as_ref().map(|p| p.name.clone()),
            "mouse_packs": packs::list_packs(&self.mouse_roots).iter().map(|p| packs::pack_meta(p, &self.mouse_roots)).collect::<Vec<_>>(),
            "volume": (self.volume * 100.0).round() as i64,
            "mouse_volume": (self.mouse_volume * 100.0).round() as i64,
            "muted": self.player.muted(),
            "enabled": self.enabled,
            "mouse": self.mouse_enabled,
            "scroll": self.scroll_enabled,
            "scroll_style": self.scroll_style.as_str(),
            "velocity": self.velocity,
            "humanize": self.humanize,
            "upstroke": self.upstroke,
            "upstroke_gain": (self.upstroke_gain * 100.0).round() as i64,
            "tone": (self.dsp_cfg.tone * 100.0).round() as i64,
            "space": self.dsp_cfg.space.as_str(),
            "devices": devs.iter().map(|d| d.0.clone()).collect::<Vec<_>>(),
            "user_dir": self.pack_roots[1].to_string_lossy(),
            "backend": self.player.name(),
            "stream": self.player.stream_ok(),
        })
    }

    fn velocity_gain(&self, now: Instant) -> f32 {
        velocity_gain(self.velocity, self.last_press.map(|t| now.duration_since(t).as_secs_f32()))
    }

    fn update_flow(&mut self, now: Instant) {
        let instant_flow = match self.last_press {
            None => 0.35,
            Some(t) => ((0.45 - now.duration_since(t).as_secs_f32()) / 0.37).clamp(0.0, 1.0),
        };
        self.flow_ema = self.flow_ema * 0.72 + instant_flow * 0.28;
    }

    pub fn play(&mut self, code: u16, t0: Instant, down: bool, device: Option<&str>) -> Option<f64> {
        if !self.enabled { return None; }
        let is_mouse = code >= KEY_MAX_KEYBOARD;
        if is_mouse && !self.mouse_enabled { return None; }
        let mut volume = if is_mouse { self.mouse_volume } else { self.volume };

        let (path, params) = if is_mouse {
            let is_double = down && matches!(self.last_mouse_press,
                Some((c, prev)) if c == code && t0.duration_since(prev).as_millis() < 260);
            if down { self.last_mouse_press = Some((code, t0)); }
            if !down { volume *= RELEASE_GAIN; }
            let (btn_pan, btn_pitch, btn_bright) = mouse_button_profile(code);
            let feel = self.humanizer.mouse_click(self.humanize, code, is_double, down);
            let pack = self.mouse_pack.as_ref().or(self.pack.as_ref())?;
            let path = pack.sample_for(code, down)?.clone();
            (path, dsp::PlayParams {
                gain: volume * feel.gain_mult,
                pan: (btn_pan + feel.pan_jitter).clamp(-0.4, 0.4),
                rate: (btn_pitch * feel.rate).clamp(0.80, 1.25),
                brightness: (btn_bright + feel.brightness).clamp(-0.55, 0.55),
                start_offset: feel.start_offset,
                max_frames: 0,
                highpass: false,
            })
        } else {
            let use_accent = packs::is_stabilized(code) && self.accent_pack.is_some();
            if down {
                volume *= self.velocity_gain(t0);
                self.update_flow(t0);
                self.last_press = Some(t0);
                let now_s = self.now_s();
                self.stats.press(code, now_s);
                if let Some(d) = device { if !d.is_empty() { *self.devices.entry(d.to_string()).or_insert(0) += 1; } }
                let feel = self.humanizer.key_press(self.humanize, code, self.flow_ema);
                let pack = if use_accent { self.accent_pack.as_ref()? } else { self.pack.as_ref()? };
                let path = pack.sample_for(code, true)?.clone();
                let pan = (pack.pan_for(code) + feel.pan_jitter).clamp(-0.5, 0.5);
                (path, dsp::PlayParams {
                    gain: volume * feel.gain_mult,
                    pan,
                    rate: feel.rate,
                    brightness: feel.brightness,
                    start_offset: feel.start_offset,
                    max_frames: 0,
                    highpass: false,
                })
            } else {
                if !self.upstroke { return None; }
                let (has_up, path, pan) = {
                    let pack = if use_accent { self.accent_pack.as_ref()? } else { self.pack.as_ref()? };
                    let pan = pack.pan_for(code);
                    if let Some(up_path) = pack.sample_for(code, false) {
                        (true, up_path.clone(), pan)
                    } else {
                        (false, pack.sample_for(code, true)?.clone(), pan)
                    }
                };
                if has_up {
                    let feel = self.humanizer.key_press(self.humanize, code, self.flow_ema);
                    (path, dsp::PlayParams {
                        gain: volume * self.upstroke_gain * feel.gain_mult,
                        pan,
                        rate: feel.rate,
                        brightness: feel.brightness,
                        start_offset: feel.start_offset,
                        max_frames: 0,
                        highpass: false,
                    })
                } else {
                    let (rate, bright) = self.humanizer.upstroke_feel(self.humanize);
                    (path, dsp::PlayParams {
                        gain: volume * self.upstroke_gain * 0.72,
                        pan,
                        rate,
                        brightness: bright,
                        start_offset: 0.0,
                        max_frames: UPSTROKE_MAX_FRAMES,
                        highpass: true,
                    })
                }
            }
        };
        self.player.play_params(&path, params);
        Some((Instant::now().duration_since(t0).as_secs_f64() * 1000.0 * 100.0).round() / 100.0)
    }

    /// Plays one pleasant synthesized scroll-wheel detent with direction-aware pitch
    /// and flywheel momentum glide. Set `force` for UI previews.
    pub fn play_scroll(&mut self, delta: i32, t0: Instant, now_ms: f64, force: bool) -> Option<f64> {
        if !self.enabled || !self.mouse_enabled { return None; }
        if !force && !self.scroll_enabled { return None; }
        let dt_ms = now_ms - self.last_scroll_ms;
        if !force && dt_ms < SCROLL_DEBOUNCE_MS { return None; }
        self.last_scroll_ms = now_ms;
        let paused = dt_ms > 650.0;
        let inst_speed = if paused { 0.0 } else { ((140.0 - dt_ms as f32) / 110.0).clamp(0.0, 1.0) };
        self.scroll_ema = if paused { 0.0 } else { self.scroll_ema * 0.65 + inst_speed * 0.35 };
        let (rate, brightness) = self.humanizer.scroll_feel(self.scroll_style, delta, self.scroll_ema, paused, self.humanize);
        // Background texture, well under clicks: about -12 dB below the old level.
        let gain = (self.mouse_volume * (0.30 - 0.06 * self.scroll_ema)).clamp(0.0, 1.0);
        let pan = if delta > 0 { 0.06 } else { -0.06 };
        let params = dsp::PlayParams {
            gain, pan, rate, brightness, start_offset: 0.0, max_frames: 0, highpass: false,
        };
        if !self.player.play_pcm(self.scroll_bank.sample(self.scroll_style), params) {
            let pack = self.mouse_pack.as_ref().or(self.pack.as_ref())?;
            let path = pack.sample_for(274, true).or_else(|| pack.sample_for(272, true))?.clone();
            self.player.play_params(&path, dsp::PlayParams {
                gain: self.mouse_volume * 0.45, pan, rate, brightness: 0.2,
                start_offset: 0.0, max_frames: SCROLL_MAX_FRAMES, highpass: true,
            });
        }
        Some((Instant::now().duration_since(t0).as_secs_f64() * 1000.0 * 100.0).round() / 100.0)
    }

    pub fn handle(&mut self, msg: &Value) -> Value {
        let cmd = msg.get("cmd").and_then(|c| c.as_str()).unwrap_or("");
        let pct = |v: Option<&Value>, d: i64| v.and_then(|x| x.as_f64()).map(|x| x as i64).unwrap_or(d).clamp(0, 100);
        let flag = |v: Option<&Value>, d: bool| v.and_then(|x| x.as_bool()).unwrap_or(d);
        match cmd {
            "play" => {
                let key = msg.get("key").and_then(|k| k.as_u64()).unwrap_or(0) as u16;
                let down = msg.get("down").and_then(|d| d.as_bool()).unwrap_or(true);
                let lat = self.play(key, Instant::now(), down, None);
                json!({"ok": lat.is_some(), "latency_ms": lat})
            }
            "scrolltick" => {
                let delta = msg.get("delta").and_then(|d| d.as_i64()).unwrap_or(1) as i32;
                let now_ms = self.now_s() * 1000.0;
                let lat = self.play_scroll(delta, Instant::now(), now_ms, true);
                json!({"ok": lat.is_some(), "latency_ms": lat})
            }
            "load" => match self.load_pack(msg.get("pack").and_then(|p| p.as_str()).unwrap_or("")) {
                Ok(p) => json!({"ok": true, "pack": p}),
                Err(e) => json!({"ok": false, "error": e}),
            },
            "accentpack" => match self.load_accent_pack(msg.get("pack").and_then(|p| p.as_str()).unwrap_or("")) {
                Ok(p) => json!({"ok": true, "accent_pack": p}),
                Err(e) => json!({"ok": false, "error": e}),
            },
            "mousepack" => match self.load_mouse_pack(msg.get("pack").and_then(|p| p.as_str()).unwrap_or("")) {
                Ok(p) => json!({"ok": true, "mouse_pack": p}),
                Err(e) => json!({"ok": false, "error": e}),
            },
            "volume" => { let v = pct(msg.get("value"), 70); self.volume = v as f32 / 100.0; json!({"ok": true, "volume": v}) }
            "mousevolume" => { let v = pct(msg.get("value"), 70); self.mouse_volume = v as f32 / 100.0; json!({"ok": true, "mouse_volume": v}) }
            "mute" => { let m = flag(msg.get("toggle"), true); self.player.set_muted(m); json!({"ok": true, "muted": m}) }
            "enable" => { self.enabled = flag(msg.get("value"), true); json!({"ok": true, "enabled": self.enabled}) }
            "mouse" => { self.mouse_enabled = flag(msg.get("value"), true); json!({"ok": true, "mouse": self.mouse_enabled}) }
            "scroll" => { self.scroll_enabled = flag(msg.get("value"), false); json!({"ok": true, "scroll": self.scroll_enabled}) }
            "scrollstyle" => match dsp::ScrollStyle::from_str(msg.get("value").and_then(|s| s.as_str()).unwrap_or("")) {
                Some(st) => { self.scroll_style = st; json!({"ok": true, "scroll_style": st.as_str()}) }
                None => json!({"ok": false, "error": "invalid scroll style"}),
            },
            "velocity" => { self.velocity = flag(msg.get("value"), true); json!({"ok": true, "velocity": self.velocity}) }
            "humanize" => { self.humanize = flag(msg.get("value"), true); json!({"ok": true, "humanize": self.humanize}) }
            "upstroke" => {
                if let Some(v) = msg.get("value").and_then(|x| x.as_bool()) { self.upstroke = v; }
                if let Some(g) = msg.get("gain").and_then(|x| x.as_f64()) {
                    self.upstroke_gain = (g.clamp(0.0, 100.0) as f32) / 100.0;
                }
                json!({"ok": true, "upstroke": self.upstroke, "upstroke_gain": (self.upstroke_gain * 100.0).round() as i64})
            }
            "tone" => {
                let t = msg.get("value").and_then(|x| x.as_f64()).map(|x| x.round() as i64).unwrap_or(0).clamp(-100, 100);
                self.dsp_cfg.tone = t as f32 / 100.0;
                self.player.set_dsp(self.dsp_cfg);
                json!({"ok": true, "tone": t})
            }
            "space" => match dsp::Space::from_str(msg.get("value").and_then(|s| s.as_str()).unwrap_or("")) {
                Some(sp) => {
                    self.dsp_cfg.space = sp;
                    self.player.set_dsp(self.dsp_cfg);
                    json!({"ok": true, "space": sp.as_str()})
                }
                None => json!({"ok": false, "error": "invalid space"}),
            },
            "stats" => {
                let mut r = self.stats.report(self.now_s());
                let mut devs: Vec<(&String, &u64)> = self.devices.iter().collect();
                devs.sort_by(|a, b| b.1.cmp(a.1));
                r["devices"] = json!(devs.iter().map(|d| d.0.clone()).collect::<Vec<_>>());
                r
            }
            "status" => self.status(),
            "theme" => {
                self.play(28, Instant::now(), true, None);
                json!({"ok": true, "evt": "theme", "slug": msg.get("slug").and_then(|s| s.as_str()).unwrap_or("")})
            }
            "ping" => json!({"ok": true, "pong": msg.get("t").cloned().unwrap_or(Value::Null)}),
            "quit" => json!({"ok": true, "quit": true}),
            _ => json!({"ok": false, "error": "unknown cmd"}),
        }
    }
}

/// Subtle physical stereo pan, pitch, and brightness per mouse button.
fn mouse_button_profile(code: u16) -> (f32, f32, f32) {
    match code {
        272 => (-0.14, 1.00, 0.00),  // BTN_LEFT
        273 => (0.14, 0.95, -0.08),  // BTN_RIGHT: slightly deeper housing resonance
        274 => (0.00, 0.89, -0.18),  // BTN_MIDDLE: heavier wheel-click switch
        275 => (-0.22, 1.07, 0.14),  // BTN_SIDE thumb button
        276 => (-0.24, 1.13, 0.18),  // BTN_EXTRA thumb button
        _ => (0.0, 1.0, 0.0),
    }
}

pub fn velocity_gain(enabled: bool, dt_s: Option<f32>) -> f32 {
    if !enabled { return 1.0; }
    match dt_s {
        None => 1.0,
        Some(dt) => 0.8 + 0.2 * ((0.5 - dt) / 0.4).clamp(0.0, 1.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakePlayer(std::rc::Rc<std::cell::RefCell<Vec<(PathBuf, dsp::PlayParams)>>>, std::rc::Rc<std::cell::RefCell<Vec<dsp::PlayParams>>>);
    impl player::Player for FakePlayer {
        fn name(&self) -> &'static str { "fake" }
        fn play_params(&mut self, path: &std::path::Path, params: dsp::PlayParams) {
            self.0.borrow_mut().push((path.to_path_buf(), params));
        }
        fn play_pcm(&mut self, _data: std::sync::Arc<Vec<f32>>, params: dsp::PlayParams) -> bool {
            self.1.borrow_mut().push(params);
            true
        }
        fn set_muted(&mut self, _m: bool) {}
        fn muted(&self) -> bool { false }
        fn stream_ok(&self) -> bool { true }
    }

    #[test]
    fn keys_and_mouse_and_scroll_work() {
        let played = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let pcm = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let sounds = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("sounds");
        let mut c = Controller::new(Box::new(FakePlayer(played.clone(), pcm.clone())), sounds, std::env::temp_dir().join("omaclack-no-user-packs"));
        c.velocity = false;
        c.humanize = false;
        let t = Instant::now();
        assert!(c.play(30, t, true, None).is_some());
        assert!(c.play(30, t, false, None).is_none());
        assert!(c.play(272, t, true, None).is_some());
        assert!(c.play(272, t, false, None).is_some());
        assert!(played.borrow()[2].0.ends_with("up/left.opus"));
        assert!((played.borrow()[2].1.gain - 0.7 * RELEASE_GAIN).abs() < 1e-5);
        assert!(played.borrow()[1].1.pan < 0.0);

        assert!(c.handle(&json!({"cmd": "accentpack", "pack": "model-m"}))["ok"].as_bool().unwrap());
        assert!(c.handle(&json!({"cmd": "upstroke", "value": true, "gain": 40}))["upstroke"].as_bool().unwrap());
        assert!(c.handle(&json!({"cmd": "scroll", "value": true}))["scroll"].as_bool().unwrap());
        assert_eq!(c.handle(&json!({"cmd": "scrollstyle", "value": "marimba"}))["scroll_style"], "marimba");
        assert!(c.play(57, t, true, None).is_some());
        assert!(c.play(30, t, false, None).is_some());
        assert!(c.play_scroll(1, t, 100.0, false).is_some());
        assert!(c.play_scroll(1, t, 110.0, false).is_none());
        assert!(c.play_scroll(-1, t, 150.0, false).is_some());
        let p = played.borrow();
        assert!(p[3].0.to_string_lossy().contains("/model-m/"));
        assert!(p[4].1.highpass && p[4].1.max_frames == UPSTROKE_MAX_FRAMES);
        assert_eq!(pcm.borrow().len(), 2);
        assert!(pcm.borrow()[0].pan > 0.0 && pcm.borrow()[1].pan < 0.0);
    }

    #[test]
    fn velocity_full_when_fast_relaxed_when_slow() {
        assert_eq!(velocity_gain(false, Some(0.05)), 1.0);
        assert_eq!(velocity_gain(true, None), 1.0);
        assert!((velocity_gain(true, Some(0.05)) - 1.0).abs() < 1e-5);
        assert!((velocity_gain(true, Some(0.95)) - 0.8).abs() < 1e-5);
        let mid = velocity_gain(true, Some(0.30));
        assert!(mid > 0.8 && mid < 1.0);
    }
}
