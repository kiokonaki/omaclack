//! Pleasant pre-synthesized 48 kHz stereo PCM scroll-wheel detent styles.
//! Baked once at startup; zero extra files on disk and zero RT allocation.

use crate::decode::RATE;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollStyle {
    Watch,   // Leica aperture / watch-crown silky detent
    Marimba, // Warm wooden micro-marimba pentatonic pip
    Ratchet, // Anodized precision mouse-wheel soft ratchet
}

impl ScrollStyle {
    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "watch" | "crown" | "lens" => Some(ScrollStyle::Watch),
            "marimba" | "wood" | "drop" => Some(ScrollStyle::Marimba),
            "ratchet" | "crisp" | "wheel" => Some(ScrollStyle::Ratchet),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ScrollStyle::Watch => "watch",
            ScrollStyle::Marimba => "marimba",
            ScrollStyle::Ratchet => "ratchet",
        }
    }
}

pub struct ScrollBank {
    watch: Arc<Vec<f32>>,
    marimba: Arc<Vec<f32>>,
    ratchet: Arc<Vec<f32>>,
}

impl ScrollBank {
    pub fn new() -> Self {
        ScrollBank {
            watch: Arc::new(synth_watch()),
            marimba: Arc::new(synth_marimba()),
            ratchet: Arc::new(synth_ratchet()),
        }
    }

    pub fn sample(&self, style: ScrollStyle) -> Arc<Vec<f32>> {
        match style {
            ScrollStyle::Watch => self.watch.clone(),
            ScrollStyle::Marimba => self.marimba.clone(),
            ScrollStyle::Ratchet => self.ratchet.clone(),
        }
    }
}

fn synth_watch() -> Vec<f32> {
    let sr = RATE as f32;
    let frames = (RATE as usize * 32) / 1000;
    let mut out = vec![0.0f32; frames * 2];
    let mut rng = 0x1357_9bdfu32;
    let mut lp_n = 0.0f32;
    let attack = (0.0007 * sr) as usize;
    for i in 0..frames {
        let t = i as f32 / sr;
        let atk = if i < attack { 0.5 - 0.5 * (PI * i as f32 / attack as f32).cos() } else { 1.0 };
        rng ^= rng << 13; rng ^= rng >> 17; rng ^= rng << 5;
        let n_raw = (rng as f32 / u32::MAX as f32) * 2.0 - 1.0;
        lp_n += 0.25 * (n_raw - lp_n);
        let tick = lp_n * (-t / 0.0018).exp() * 0.22;
        let body = (TAU * 540.0 * t).sin() * (-t / 0.0075).exp() * 0.46;
        let over = (TAU * 1390.0 * t + 0.4).sin() * (-t / 0.0042).exp() * 0.30;
        let air = (TAU * 2680.0 * t).sin() * (-t / 0.0022).exp() * 0.14;
        let fade = if i > frames - 96 { (frames - i) as f32 / 96.0 } else { 1.0 };
        let s_l = (body + over + air + tick) * atk * fade * 0.78;
        let s_r = ((TAU * 542.0 * t + 0.18).sin() * (-t / 0.0075).exp() * 0.46
            + (TAU * 1384.0 * t + 0.55).sin() * (-t / 0.0042).exp() * 0.30
            + air + tick) * atk * fade * 0.78;
        out[i * 2] = s_l;
        out[i * 2 + 1] = s_r;
    }
    out
}

fn synth_marimba() -> Vec<f32> {
    let sr = RATE as f32;
    let frames = (RATE as usize * 52) / 1000;
    let mut out = vec![0.0f32; frames * 2];
    let attack = (0.0012 * sr) as usize;
    for i in 0..frames {
        let t = i as f32 / sr;
        let atk = if i < attack { 0.5 - 0.5 * (PI * i as f32 / attack as f32).cos() } else { 1.0 };
        let fade = if i > frames - 144 { (frames - i) as f32 / 144.0 } else { 1.0 };
        let f0 = 460.0 * (1.0 + 0.045 * (-t / 0.0035).exp());
        let fund_l = (TAU * f0 * t).sin() * (-t / 0.0135).exp() * 0.60;
        let fund_r = (TAU * (f0 + 1.8) * t + 0.12).sin() * (-t / 0.0135).exp() * 0.60;
        let mallet = (TAU * 1840.0 * t).sin() * (-t / 0.0032).exp() * 0.24;
        let knock = (TAU * 920.0 * t).sin() * (-t / 0.0050).exp() * 0.14;
        out[i * 2] = (fund_l + mallet + knock) * atk * fade * 0.76;
        out[i * 2 + 1] = (fund_r + mallet + knock) * atk * fade * 0.76;
    }
    out
}

/// Real mouse-wheel detent: a noise tap rings a few damped plastic modes
/// (wheel rim, encoder leaf spring) plus a faint low housing thock. Resonated
/// noise, not sine tones, so it reads as a physical tick instead of a beep.
fn synth_ratchet() -> Vec<f32> {
    let sr = RATE as f32;
    let frames = (RATE as usize * 18) / 1000;
    // (frequency Hz, decay seconds, weight): thock, leaf spring, rim, sparkle.
    const MODES: [(f32, f32, f32); 4] =
        [(210.0, 0.0032, 0.30), (1650.0, 0.0016, 0.55), (2850.0, 0.0011, 0.34), (4600.0, 0.0006, 0.14)];
    let chan = |seed: u32, detune: f32| {
        let mut rng = seed;
        let excite: Vec<f32> = (0..frames).map(|i| {
            rng ^= rng << 13; rng ^= rng >> 17; rng ^= rng << 5;
            let n = (rng as f32 / u32::MAX as f32) * 2.0 - 1.0;
            let t = i as f32 / sr;
            n * (-t / 0.00035).exp() + if i == 0 { 1.0 } else { 0.0 }
        }).collect();
        let mut mix = vec![0.0f32; frames];
        for &(f, tau, w) in MODES.iter() {
            let r = (-1.0 / (tau * sr)).exp();
            let c = 2.0 * r * (TAU * f * detune / sr).cos();
            let (mut y1, mut y2) = (0.0f32, 0.0f32);
            let ring: Vec<f32> = excite.iter().map(|&x| {
                let y = x + c * y1 - r * r * y2;
                y2 = y1; y1 = y; y
            }).collect();
            let peak = ring.iter().fold(0.0f32, |m, v| m.max(v.abs())).max(1e-9);
            for (m, v) in mix.iter_mut().zip(ring) { *m += v / peak * w; }
        }
        let peak = mix.iter().fold(0.0f32, |m, v| m.max(v.abs())).max(1e-9);
        for (i, m) in mix.iter_mut().enumerate() {
            let fade = if i > frames - 64 { (frames - i) as f32 / 64.0 } else { 1.0 };
            *m = *m / peak * 0.5 * fade;
        }
        mix
    };
    let (l, r) = (chan(0x2468_ace1, 1.0), chan(0x9e37_79b9, 1.012));
    l.into_iter().zip(r).flat_map(|(a, b)| [a, b]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_detent_is_short_quiet_and_finite() {
        let s = synth_ratchet();
        assert_eq!(s.len(), (RATE as usize * 18) / 1000 * 2);
        let peak = s.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(s.iter().all(|v| v.is_finite()) && peak <= 0.5 + 1e-6 && peak > 0.3, "peak {}", peak);
        let tail: f32 = s[s.len() - 200..].iter().map(|v| v.abs()).sum::<f32>() / 200.0;
        assert!(tail < 0.01, "tail {}", tail);
    }
}
