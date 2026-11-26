//! Real-time audio DSP and organic anti-repeat humanization.

pub use crate::scroll::{ScrollBank, ScrollStyle};

/// Acoustic room/desk reflection preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Space {
    Dry,
    Desk,
    Studio,
}

impl Space {
    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "dry" | "off" | "none" => Some(Space::Dry),
            "desk" | "mat" => Some(Space::Desk),
            "studio" | "room" => Some(Space::Studio),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Space::Dry => "dry",
            Space::Desk => "desk",
            Space::Studio => "studio",
        }
    }
}

/// Shared DSP parameters pushed from Controller into the RT mixer.
#[derive(Clone, Copy, Debug)]
pub struct DspConfig {
    /// -1.0 (warm thock) .. 0.0 (neutral) .. +1.0 (crisp bright)
    pub tone: f32,
    pub space: Space,
}

impl Default for DspConfig {
    fn default() -> Self {
        DspConfig { tone: 0.0, space: Space::Dry }
    }
}

/// Per-voice playback modifiers computed on the main thread before enqueueing.
#[derive(Clone, Copy, Debug)]
pub struct PlayParams {
    pub gain: f32,
    pub pan: f32,
    /// Resampling ratio (1.0 = original pitch, >1.0 = brighter/higher).
    pub rate: f32,
    /// Per-voice timbre tilt (-0.6 woodier/softer .. 0.0 neutral .. +0.6 crisper).
    pub brightness: f32,
    /// Fractional starting frame offset for subtle transient phase variety.
    pub start_offset: f32,
    /// Optional frame limit with smooth fadeout (0 = play whole sample).
    pub max_frames: usize,
    /// 1-pole high-pass per voice for crisp synthetic upstroke ticks.
    pub highpass: bool,
}

/// Per-hit humanized acoustic tuple: (rate, gain_mult, brightness, start_offset, pan_jitter).
#[derive(Clone, Copy, Debug)]
pub struct HitFeel {
    pub rate: f32,
    pub gain_mult: f32,
    pub brightness: f32,
    pub start_offset: f32,
    pub pan_jitter: f32,
}

/// Deterministic xorshift32 PRNG with anti-repeat repulsion: consecutive hits of
/// the same key always step away in pitch and brightness so repeated keys never
/// machine-gun.
pub struct Humanizer {
    state: u32,
    last_code: u16,
    same_streak: u8,
    last_pitch_sign: f32,
    last_bright_sign: f32,
    scroll_step: i32,
}

const PENTATONIC: [f32; 7] = [0.891, 1.0, 1.122, 1.260, 1.498, 1.682, 1.888];

impl Humanizer {
    pub fn new(seed: u32) -> Self {
        Humanizer {
            state: if seed == 0 { 0x9e37_79b9 } else { seed },
            last_code: u16::MAX,
            same_streak: 0,
            last_pitch_sign: 1.0,
            last_bright_sign: -1.0,
            scroll_step: 2,
        }
    }

    pub fn next_unit(&mut self) -> f32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.state = x;
        (x as f32) / (u32::MAX as f32)
    }

    pub fn next_signed(&mut self) -> f32 {
        self.next_unit() * 2.0 - 1.0
    }

    /// Computes organic pitch, gain, brightness, phase, and pan nuance for a key press.
    /// Repeating the same keycode flips pitch/timbre polarity and widens swing so
    /// every repeated strike sounds distinctly alive.
    pub fn key_press(&mut self, enabled: bool, code: u16, flow: f32) -> HitFeel {
        if !enabled {
            return HitFeel { rate: 1.0, gain_mult: 1.0, brightness: 0.0, start_offset: 0.0, pan_jitter: 0.0 };
        }
        let repeat = code == self.last_code;
        if repeat {
            self.same_streak = self.same_streak.saturating_add(1).min(6);
        } else {
            self.last_code = code;
            self.same_streak = 0;
        }
        let streak_boost = (self.same_streak as f32) * 0.008;
        let pitch_span = 0.048 + streak_boost; // ±4.8% normal, up to ±9.6% on sustained repeats
        let pitch_raw = if repeat {
            let sign = -self.last_pitch_sign;
            self.last_pitch_sign = sign;
            sign * (0.45 + 0.55 * self.next_unit()) * pitch_span
        } else {
            let v = self.next_signed() * pitch_span;
            self.last_pitch_sign = if v >= 0.0 { 1.0 } else { -1.0 };
            v
        };
        let bright_span = if repeat { 0.46 } else { 0.30 };
        let bright_raw = if repeat {
            let sign = -self.last_bright_sign;
            self.last_bright_sign = sign;
            sign * (0.40 + 0.60 * self.next_unit()) * bright_span
        } else {
            let v = self.next_signed() * bright_span;
            self.last_bright_sign = if v >= 0.0 { 1.0 } else { -1.0 };
            v
        };
        let flow_lift = (flow.clamp(0.0, 1.0) - 0.5) * 0.024;
        let gain_span = if repeat { 0.13 } else { 0.095 };
        let gain_mult = (1.0 + self.next_signed() * gain_span).clamp(0.84, 1.15);
        let start_offset = self.next_unit() * if repeat { 24.0 } else { 14.0 };
        let pan_jitter = self.next_signed() * if repeat { 0.07 } else { 0.04 };
        HitFeel {
            rate: (1.0 + pitch_raw + flow_lift).clamp(0.88, 1.14),
            gain_mult,
            brightness: bright_raw.clamp(-0.55, 0.55),
            start_offset,
            pan_jitter,
        }
    }

    /// Computes organic feel for mouse clicks with anti-repeat & double-click lift.
    pub fn mouse_click(&mut self, enabled: bool, code: u16, is_double: bool, down: bool) -> HitFeel {
        if !enabled {
            return HitFeel {
                rate: if is_double { 1.04 } else { 1.0 },
                gain_mult: 1.0,
                brightness: if down { 0.0 } else { 0.14 },
                start_offset: 0.0,
                pan_jitter: 0.0,
            };
        }
        let repeat = code == self.last_code;
        if down { self.last_code = code; }
        let sign = if repeat { -self.last_pitch_sign } else if self.next_signed() >= 0.0 { 1.0 } else { -1.0 };
        self.last_pitch_sign = sign;
        let p_mag = (0.35 + 0.65 * self.next_unit()) * 0.046;
        let double_lift = if is_double && down { 0.045 } else { 0.0 };
        let rel_lift = if !down { 0.035 } else { 0.0 };
        let bright = self.next_signed() * 0.28 + (if !down { 0.16 } else { 0.0 }) + (if is_double { 0.12 } else { 0.0 });
        HitFeel {
            rate: (1.0 + sign * p_mag + double_lift + rel_lift).clamp(0.88, 1.18),
            gain_mult: (1.0 + self.next_signed() * 0.09).clamp(0.88, 1.12),
            brightness: bright.clamp(-0.45, 0.50),
            start_offset: self.next_unit() * 10.0,
            pan_jitter: self.next_signed() * 0.03,
        }
    }

    /// Computes pitch and brightness for synthetic keyboard upstroke.
    pub fn upstroke_feel(&mut self, enabled: bool) -> (f32, f32) {
        if !enabled { return (1.38, 0.20); }
        let sign = -self.last_pitch_sign;
        let rate = 1.38 + sign * (0.03 + 0.045 * self.next_unit());
        let bright = 0.22 + self.next_signed() * 0.20;
        (rate.clamp(1.24, 1.54), bright)
    }

    /// Computes pleasant direction-aware pitch & brightness for a scroll wheel notch.
    pub fn scroll_feel(&mut self, style: ScrollStyle, delta: i32, speed: f32, paused: bool, humanize: bool) -> (f32, f32) {
        let dir = if delta > 0 { 1 } else { -1 };
        let jitter = if humanize { self.next_signed() * 0.022 } else { 0.0 };
        match style {
            ScrollStyle::Marimba => {
                if paused {
                    self.scroll_step = if dir > 0 { 1 } else { 5 };
                } else {
                    self.scroll_step = (self.scroll_step + dir).clamp(0, (PENTATONIC.len() - 1) as i32);
                }
                let base = PENTATONIC[self.scroll_step as usize];
                let rate = (base * (1.0 + speed * 0.08 + jitter * 0.4)).clamp(0.75, 2.2);
                (rate, -0.05 + speed * 0.20)
            }
            ScrollStyle::Watch => {
                let dir_shift = if dir > 0 { 0.085 } else { -0.075 };
                let momentum = speed * 0.14;
                ((1.0 + dir_shift + momentum + jitter).clamp(0.84, 1.32), dir_shift * 1.4 + speed * 0.18)
            }
            ScrollStyle::Ratchet => {
                let dir_shift = if dir > 0 { 0.06 } else { -0.055 };
                let momentum = speed * 0.11;
                ((1.0 + dir_shift + momentum + jitter * 1.3).clamp(0.85, 1.28), 0.05 + speed * 0.15)
            }
        }
    }
}

/// Stereo master DSP: 1-pole tilt tone filter + early-reflection space + soft clip.
pub struct MasterDsp {
    lp_l: f32,
    lp_r: f32,
    damp_l: f32,
    damp_r: f32,
    delay: Vec<f32>,
    delay_frames: usize,
    write_pos: usize,
    tail_env: f32,
}

const DELAY_FRAMES: usize = 4800;
const TONE_ALPHA: f32 = 0.189;
const DAMP_ALPHA: f32 = 0.34;
const DESK_L: [usize; 3] = [149, 353, 659];
const DESK_R: [usize; 3] = [211, 431, 727];
const STUDIO_L: [usize; 4] = [541, 1129, 1973, 3229];
const STUDIO_R: [usize; 4] = [661, 1301, 2239, 3547];

impl MasterDsp {
    pub fn new() -> Self {
        MasterDsp {
            lp_l: 0.0, lp_r: 0.0, damp_l: 0.0, damp_r: 0.0,
            delay: vec![0.0; DELAY_FRAMES * 2],
            delay_frames: DELAY_FRAMES,
            write_pos: 0,
            tail_env: 0.0,
        }
    }

    pub fn has_tail(&self) -> bool { self.tail_env > 1e-4 }

    pub fn process(&mut self, buf: &mut [f32], cfg: DspConfig) {
        let tone = cfg.tone.clamp(-1.0, 1.0);
        let apply_tone = tone.abs() > 0.005;
        let (lo_gain, hi_gain) = if tone < 0.0 {
            let t = -tone;
            (1.0 + 0.22 * t, 1.0 - 0.78 * t)
        } else {
            (1.0 - 0.14 * tone, 1.0 + 0.42 * tone)
        };

        let mut peak = 0.0f32;
        let mut i = 0;
        while i + 1 < buf.len() {
            let mut l = buf[i];
            let mut r = buf[i + 1];

            self.lp_l += TONE_ALPHA * (l - self.lp_l);
            self.lp_r += TONE_ALPHA * (r - self.lp_r);
            if apply_tone {
                l = self.lp_l * lo_gain + (l - self.lp_l) * hi_gain;
                r = self.lp_r * lo_gain + (r - self.lp_r) * hi_gain;
            }

            if cfg.space != Space::Dry {
                let (wet_l, wet_r, wet_mix, fb) = match cfg.space {
                    Space::Desk => (self.tap_sum(&DESK_L, 0) * 0.34, self.tap_sum(&DESK_R, 1) * 0.34, 0.20, 0.10),
                    Space::Studio => (self.tap_sum(&STUDIO_L, 0) * 0.27, self.tap_sum(&STUDIO_R, 1) * 0.27, 0.26, 0.30),
                    Space::Dry => (0.0, 0.0, 0.0, 0.0),
                };
                self.damp_l += DAMP_ALPHA * (wet_l - self.damp_l);
                self.damp_r += DAMP_ALPHA * (wet_r - self.damp_r);
                let in_l = l + (self.damp_l * 0.78 + self.damp_r * 0.22) * fb;
                let in_r = r + (self.damp_r * 0.78 + self.damp_l * 0.22) * fb;
                let wp = self.write_pos * 2;
                self.delay[wp] = in_l;
                self.delay[wp + 1] = in_r;
                self.write_pos = (self.write_pos + 1) % self.delay_frames;
                l += self.damp_l * wet_mix;
                r += self.damp_r * wet_mix;
                peak = peak.max(self.damp_l.abs()).max(self.damp_r.abs());
            }

            buf[i] = soft_clip(l);
            buf[i + 1] = soft_clip(r);
            i += 2;
        }
        self.tail_env = if cfg.space == Space::Dry { 0.0 } else { (self.tail_env * 0.90).max(peak) };
    }

    #[inline]
    fn tap_sum(&self, taps: &[usize], ch: usize) -> f32 {
        let mut acc = 0.0f32;
        let len = self.delay_frames;
        for (idx, &d) in taps.iter().enumerate() {
            let pos = (self.write_pos + len - d) % len;
            acc += self.delay[pos * 2 + ch] / (1.0 + idx as f32 * 0.35);
        }
        acc
    }
}

#[inline]
pub fn soft_clip(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.75 { x } else { x.signum() * (0.75 + 0.25 * ((a - 0.75) / 0.25).tanh()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soft_clip_is_transparent_below_knee_and_bounded() {
        assert!((soft_clip(0.5) - 0.5).abs() < 1e-6);
        assert!(soft_clip(3.0) > 0.95 && soft_clip(3.0) <= 1.0);
    }

    #[test]
    fn repeated_same_key_always_repels_pitch_and_brightness() {
        let mut h = Humanizer::new(42);
        let a = h.key_press(true, 30, 0.5);
        let b = h.key_press(true, 30, 0.5);
        let c = h.key_press(true, 30, 0.5);
        assert!((a.rate - b.rate).abs() > 0.03, "expected audible pitch step: {} vs {}", a.rate, b.rate);
        assert!((b.rate - c.rate).abs() > 0.03, "expected audible pitch step: {} vs {}", b.rate, c.rate);
        assert!(a.brightness * b.brightness <= 0.0, "brightness should flip polarity on repeat");
    }

    #[test]
    fn scroll_bank_and_direction_feel_work() {
        let bank = ScrollBank::new();
        for style in [ScrollStyle::Watch, ScrollStyle::Marimba, ScrollStyle::Ratchet] {
            let pcm = bank.sample(style);
            assert!(pcm.len() > 1000 && pcm.len() % 2 == 0);
            let peak = pcm.iter().map(|v| v.abs()).fold(0.0f32, f32::max);
            assert!(peak > 0.2 && peak <= 1.0, "{:?} peak {}", style, peak);
        }
        let mut h = Humanizer::new(7);
        let (up, _) = h.scroll_feel(ScrollStyle::Watch, 1, 0.0, true, false);
        let (dn, _) = h.scroll_feel(ScrollStyle::Watch, -1, 0.0, true, false);
        assert!(up > dn, "scroll up {} should be brighter than down {}", up, dn);
    }

    #[test]
    fn warm_tone_attenuates_high_frequency_impulse() {
        let mut dry = vec![0.0f32; 64];
        for i in (0..64).step_by(4) { dry[i] = 0.5; dry[i + 1] = 0.5; dry[i + 2] = -0.5; dry[i + 3] = -0.5; }
        let (mut warm, mut crisp) = (dry.clone(), dry.clone());
        MasterDsp::new().process(&mut warm, DspConfig { tone: -1.0, space: Space::Dry });
        MasterDsp::new().process(&mut crisp, DspConfig { tone: 1.0, space: Space::Dry });
        let e_warm: f32 = warm.iter().map(|v| v * v).sum();
        let e_crisp: f32 = crisp.iter().map(|v| v * v).sum();
        assert!(e_warm < e_crisp);
    }

    #[test]
    fn desk_space_adds_delayed_reflections() {
        let mut dsp = MasterDsp::new();
        let mut buf = vec![0.0f32; 1024 * 2];
        buf[0] = 0.8; buf[1] = 0.8;
        dsp.process(&mut buf, DspConfig { tone: 0.0, space: Space::Desk });
        let tail: f32 = buf[280..420].iter().map(|v| v.abs()).sum();
        assert!(tail > 0.01);
    }
}
