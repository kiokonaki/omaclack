//! Audio sample decoding via libsndfile into 48 kHz interleaved stereo f32.

use std::path::Path;
use std::sync::Arc;

pub const RATE: u32 = 48000;

// Mirrors libsndfile's SF_INFO layout; must stay field-for-field compatible.
#[repr(C)]
struct SfInfo { frames: i64, samplerate: i32, channels: i32, format: i32, sections: i32, seekable: i32 }

// Only called on files under the packs directories (shipped or imported).
#[link(name = "sndfile")]
extern "C" {
    fn sf_open(path: *const libc::c_char, mode: libc::c_int, info: *mut SfInfo) -> *mut libc::c_void;
    fn sf_readf_float(f: *mut libc::c_void, ptr: *mut f32, frames: i64) -> i64;
    fn sf_close(f: *mut libc::c_void) -> libc::c_int;
}

/// Decode to interleaved stereo f32 at RATE. Mono is duplicated; other rates
/// are linearly resampled (shipped packs are already 48 kHz).
pub fn decode(path: &Path) -> Option<Arc<Vec<f32>>> {
    let c = std::ffi::CString::new(path.to_string_lossy().as_bytes()).ok()?;
    let mut info = SfInfo { frames: 0, samplerate: 0, channels: 0, format: 0, sections: 0, seekable: 0 };
    let f = unsafe { sf_open(c.as_ptr(), 0x10, &mut info) };
    if f.is_null() || info.channels <= 0 || info.frames <= 0 { return None; }
    let ch = info.channels as usize;
    let mut buf = vec![0f32; info.frames as usize * ch];
    let got = unsafe { sf_readf_float(f, buf.as_mut_ptr(), info.frames) } as usize;
    unsafe { sf_close(f) };
    buf.truncate(got * ch);
    let mut stereo: Vec<f32> = Vec::with_capacity(got * 2);
    for i in 0..got {
        let l = buf[i * ch];
        let r = if ch > 1 { buf[i * ch + 1] } else { l };
        stereo.push(l); stereo.push(r);
    }
    if info.samplerate as u32 != RATE && info.samplerate > 0 {
        let ratio = info.samplerate as f64 / RATE as f64;
        let out_frames = (got as f64 / ratio) as usize;
        let mut out = Vec::with_capacity(out_frames * 2);
        for i in 0..out_frames {
            let src = i as f64 * ratio;
            let i0 = src.floor() as usize;
            let i1 = (i0 + 1).min(got - 1);
            let t = (src - i0 as f64) as f32;
            for c in 0..2 { out.push(stereo[i0 * 2 + c] * (1.0 - t) + stereo[i1 * 2 + c] * t); }
        }
        stereo = out;
    }
    Some(Arc::new(stereo))
}
