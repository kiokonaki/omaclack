//! Real-time audio DSP and organic humanization for omaclackd.
//!
//! Zero-allocation inside the PipeWire realtime callback: fixed circular delay
//! buffer for subtle early-reflection space, 1-pole crossover tilt filter for
//! Thock <-> Crisp tone shaping, and smooth soft-clipping for dense chords.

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
    /// Optional frame limit with smooth fadeout (0 = play whole sample).
    pub max_frames: usize,
    /// 1-pole high-pass per voice for crisp synthetic upstroke / scroll ticks.
    pub highpass: bool,
}

/// Fast deterministic xorshift32 PRNG for subtle per-press pitch/gain variance.
/// Eliminates "machine-gun" ear fatigue over long typing sessions.
pub struct Humanizer {
    state: u32,
}

impl Humanizer {
    pub fn new(seed: u32) -> Self {
        Humanizer { state: if seed == 0 { 0x9e37_79b9 } else { seed } }
    }

    /// Returns a value uniformly distributed in [-1.0, 1.0].
    pub fn next_signed(&mut self) -> f32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.state = x;
        ((x as f32) / (u32::MAX as f32)) * 2.0 - 1.0
    }

    /// Computes (pitch_rate, gain_mult) for a keyboard press.
    /// `flow` is smoothed typing momentum in [0.0, 1.0].
    pub fn press_variation(&mut self, enabled: bool, flow: f32) -> (f32, f32) {
        if !enabled {
            return (1.0, 1.0);
        }
        let pitch_jitter = self.next_signed() * 0.022;
        let flow_lift = (flow.clamp(0.0, 1.0) - 0.5) * 0.018;
        let gain_jitter = self.next_signed() * 0.06;
        ((1.0 + pitch_jitter + flow_lift).clamp(0.92, 1.08), (1.0 + gain_jitter).clamp(0.88, 1.12))
    }

    /// Computes (pitch_rate, gain_mult) for a mouse click when humanize is on.
    pub fn mouse_variation(&mut self, enabled: bool) -> (f32, f32) {
        if !enabled {
            return (1.0, 1.0);
        }
        let p = 1.0 + self.next_signed() * 0.015;
        let g = 1.0 + self.next_signed() * 0.04;
        (p, g)
    }

    /// Computes pitch rate for a synthetic keyboard upstroke (top-out stem hit).
    pub fn upstroke_rate(&mut self, enabled: bool) -> f32 {
        let base = 1.38;
        if !enabled { base } else { base + self.next_signed() * 0.04 }
    }

    /// Computes pitch rate for a mechanical scroll wheel detent tick.
    pub fn scroll_rate(&mut self, enabled: bool) -> f32 {
        let base = 1.62;
        if !enabled { base } else { base + self.next_signed() * 0.035 }
    }
}

/// Stereo master DSP: 1-pole tilt tone filter + early-reflection space + soft clip.
/// All buffers are pre-allocated once when the stream starts; process() never allocates.
pub struct MasterDsp {
    lp_l: f32,
    lp_r: f32,
    damp_l: f32,
    damp_r: f32,
    delay: Vec<f32>, // interleaved stereo circular buffer
    delay_frames: usize,
    write_pos: usize,
    tail_env: f32,
}

// 100 ms stereo delay line at 48 kHz (4800 frames * 2 channels = ~38 KiB).
const DELAY_FRAMES: usize = 4800;
// ~1.6 kHz crossover coefficient at 48 kHz: 1 - exp(-2*pi*1600/48000) ≈ 0.189.
const TONE_ALPHA: f32 = 0.189;
// Reverb damping low-pass (~3.2 kHz).
const DAMP_ALPHA: f32 = 0.34;

// Asymmetric prime-ish early-reflection tap delays in frames (at 48 kHz).
const DESK_L: [usize; 3] = [149, 353, 659];   // 3.1, 7.3, 13.7 ms
const DESK_R: [usize; 3] = [211, 431, 727];   // 4.4, 9.0, 15.1 ms
const STUDIO_L: [usize; 4] = [541, 1129, 1973, 3229]; // 11.3 .. 67.3 ms
const STUDIO_R: [usize; 4] = [661, 1301, 2239, 3547]; // 13.8 .. 73.9 ms

impl MasterDsp {
    pub fn new() -> Self {
        MasterDsp {
            lp_l: 0.0,
            lp_r: 0.0,
            damp_l: 0.0,
            damp_r: 0.0,
            delay: vec![0.0; DELAY_FRAMES * 2],
            delay_frames: DELAY_FRAMES,
            write_pos: 0,
            tail_env: 0.0,
        }
    }

    pub fn has_tail(&self) -> bool {
        self.tail_env > 1e-4
    }

    /// Processes interleaved stereo `buf` in place.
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

            if apply_tone {
                self.lp_l += TONE_ALPHA * (l - self.lp_l);
                self.lp_r += TONE_ALPHA * (r - self.lp_r);
                let hp_l = l - self.lp_l;
                let hp_r = r - self.lp_r;
                l = self.lp_l * lo_gain + hp_l * hi_gain;
                r = self.lp_r * lo_gain + hp_r * hi_gain;
            } else {
                // Keep filter state warm without coloring output so moving the slider never pops.
                self.lp_l += TONE_ALPHA * (l - self.lp_l);
                self.lp_r += TONE_ALPHA * (r - self.lp_r);
            }

            if cfg.space != Space::Dry {
                let (wet_l, wet_r, wet_mix, fb) = match cfg.space {
                    Space::Desk => {
                        let wl = self.tap_sum(&DESK_L, 0) * 0.34;
                        let wr = self.tap_sum(&DESK_R, 1) * 0.34;
                        (wl, wr, 0.20, 0.10)
                    }
                    Space::Studio => {
                        let wl = self.tap_sum(&STUDIO_L, 0) * 0.27;
                        let wr = self.tap_sum(&STUDIO_R, 1) * 0.27;
                        (wl, wr, 0.26, 0.30)
                    }
                    Space::Dry => (0.0, 0.0, 0.0, 0.0),
                };

                // Slight high-frequency damping in the reflections for natural air/wood absorption.
                self.damp_l += DAMP_ALPHA * (wet_l - self.damp_l);
                self.damp_r += DAMP_ALPHA * (wet_r - self.damp_r);

                // Cross-feed slightly between L and R for cohesive stereo room feel.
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

        if cfg.space == Space::Dry {
            self.tail_env = 0.0;
        } else {
            self.tail_env = (self.tail_env * 0.90).max(peak);
        }
    }

    #[inline]
    fn tap_sum(&self, taps: &[usize], ch: usize) -> f32 {
        let mut acc = 0.0f32;
        let len = self.delay_frames;
        for (idx, &d) in taps.iter().enumerate() {
            let pos = (self.write_pos + len - d) % len;
            let weight = 1.0 / (1.0 + idx as f32 * 0.35);
            acc += self.delay[pos * 2 + ch] * weight;
        }
        acc
    }
}

/// Linear up to 0.75, then smooth hyperbolic saturation toward +-1.0.
#[inline]
pub fn soft_clip(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.75 {
        x
    } else {
        let excess = (a - 0.75) / 0.25;
        x.signum() * (0.75 + 0.25 * excess.tanh())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soft_clip_is_transparent_below_knee_and_bounded() {
        assert!((soft_clip(0.5) - 0.5).abs() < 1e-6);
        assert!((soft_clip(-0.74) + 0.74).abs() < 1e-6);
        let hot = soft_clip(3.0);
        assert!(hot > 0.95 && hot <= 1.0);
        assert!((soft_clip(-3.0) + hot).abs() < 1e-6);
    }

    #[test]
    fn humanizer_off_is_identity_and_on_stays_subtle() {
        let mut h = Humanizer::new(42);
        assert_eq!(h.press_variation(false, 0.9), (1.0, 1.0));
        let mut saw_diff = false;
        let first = h.press_variation(true, 0.5);
        for _ in 0..32 {
            let (r, g) = h.press_variation(true, 0.5);
            assert!(r >= 0.92 && r <= 1.08);
            assert!(g >= 0.88 && g <= 1.12);
            if (r - first.0).abs() > 1e-4 { saw_diff = true; }
        }
        assert!(saw_diff);
    }

    #[test]
    fn warm_tone_attenuates_high_frequency_impulse() {
        let mut dry = vec![0.0f32; 64];
        for i in (0..64).step_by(4) { dry[i] = 0.5; dry[i + 1] = 0.5; dry[i + 2] = -0.5; dry[i + 3] = -0.5; }
        let mut warm = dry.clone();
        let mut crisp = dry.clone();
        MasterDsp::new().process(&mut warm, DspConfig { tone: -1.0, space: Space::Dry });
        MasterDsp::new().process(&mut crisp, DspConfig { tone: 1.0, space: Space::Dry });
        let e_warm: f32 = warm.iter().map(|v| v * v).sum();
        let e_crisp: f32 = crisp.iter().map(|v| v * v).sum();
        assert!(e_warm < e_crisp, "warm {} should be darker than crisp {}", e_warm, e_crisp);
    }

    #[test]
    fn desk_space_adds_delayed_reflections() {
        let mut dsp = MasterDsp::new();
        let mut buf = vec![0.0f32; 1024 * 2];
        buf[0] = 0.8; buf[1] = 0.8; // single impulse at frame 0
        dsp.process(&mut buf, DspConfig { tone: 0.0, space: Space::Desk });
        // Expect non-zero reflection energy around DESK_L[0] = 149.
        let tail: f32 = buf[280..420].iter().map(|v| v.abs()).sum();
        assert!(tail > 0.01, "expected desk reflections, got {}", tail);
    }
}
