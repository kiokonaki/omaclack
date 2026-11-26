//! omaclackd: keyboard and mouse sound daemon for the Omaclack Omarchy plugin.
//!
//! Reads /dev/input/event* directly and plays per-key Opus samples with live
//! DSP (humanize, tone, early-reflection space, upstroke, scroll detents).
//! No logging, no network, nothing written to disk.

mod controller;
mod decode;
mod dsp;
mod evdev;
mod ipc;
mod packs;
mod player;
mod scroll;
mod stats;

use controller::Controller;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Write;
use std::os::fd::{AsRawFd, RawFd};
use std::path::PathBuf;
use std::time::Instant;

pub const KEY_MAX_KEYBOARD: u16 = 0x100;
pub const BTN_MOUSE_MIN: u16 = 0x110;
pub const BTN_MOUSE_MAX: u16 = 0x117;
const DEBOUNCE_MS: f64 = 30.0;
pub const RESCAN_S_PUB: f64 = 3.0;

pub fn runtime_dir() -> PathBuf {
    let base = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    PathBuf::from(base).join("omaclack")
}

fn sounds_dir() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
    let exe = std::fs::canonicalize(&exe).unwrap_or(exe);
    exe.parent().and_then(|p| p.parent()).map(|p| p.join("sounds")).unwrap_or_else(|| PathBuf::from("sounds"))
}

fn user_dir() -> PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME").ok().filter(|s| !s.is_empty()).map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/".into())).join(".config"));
    base.join("omarchy").join("omaclack").join("packs")
}

struct KeyFilter {
    last: HashMap<u16, f64>,
}

impl KeyFilter {
    fn on_press(&mut self, code: u16, now_ms: f64) -> bool {
        if let Some(t) = self.last.get(&code) {
            if now_ms - t < DEBOUNCE_MS { return false; }
        }
        self.last.insert(code, now_ms);
        true
    }
}

fn main() {
    let mut sock_path = runtime_dir().join("ctl.sock");
    let mut backend = "inprocess".to_string();
    for a in std::env::args().skip(1) {
        if let Some(p) = a.strip_prefix("--socket=") { sock_path = PathBuf::from(p); }
        if let Some(b) = a.strip_prefix("--backend=") { backend = b.to_string(); }
    }
    let mut server = match ipc::CtlServer::start(&sock_path) {
        Ok(s) => s,
        Err(ipc::StartError::Locked) => std::process::exit(2),
        Err(ipc::StartError::Io(e)) => { eprintln!("omaclackd: {}", e); std::process::exit(1) }
    };
    let player: Box<dyn player::Player> = match backend.as_str() {
        "spawn" => Box::new(player::SpawnPlayer::new()),
        _ => match player::InProcessPlayer::new() {
            Ok(p) => Box::new(p),
            Err(_) => Box::new(player::SpawnPlayer::new()),
        },
    };
    let mut ctl = Controller::new(player, sounds_dir(), user_dir());
    let mut keys = KeyFilter { last: HashMap::new() };
    let mut inputs = evdev::InputReader::new();
    inputs.scan();

    unsafe {
        libc::signal(libc::SIGTERM, handle_signal as *const () as usize);
        libc::signal(libc::SIGINT, handle_signal as *const () as usize);
        libc::signal(libc::SIGHUP, handle_signal as *const () as usize);
        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
    }

    let mut pipe = if ipc::stdin_is_pipe() { Some(ipc::LineChannel::new(0, unsafe { libc::dup(1) })) } else { None };
    if let Some(p) = pipe.as_mut() {
        let mut hello = ctl.status();
        hello["evt"] = json!("hello");
        hello["denied"] = json!(inputs.denied);
        p.send(&hello);
    }
    let _ = std::io::stdout().flush();

    let mut running = true;
    while running && !stop_requested() {
        inputs.scan();
        let mut pfds: Vec<libc::pollfd> = Vec::new();
        let mut roles: Vec<Role> = Vec::new();
        for fd in inputs.fds() { pfds.push(pollfd(fd)); roles.push(Role::Input(fd)); }
        pfds.push(pollfd(server.listener.as_raw_fd())); roles.push(Role::Listener);
        if let Some(c) = server.client_fd() { pfds.push(pollfd(c)); roles.push(Role::Client); }
        if let Some(p) = pipe.as_ref() { pfds.push(pollfd(p.rfd)); roles.push(Role::Pipe); }
        let n = unsafe { libc::poll(pfds.as_mut_ptr(), pfds.len() as libc::nfds_t, ctl.player.poll_timeout_ms()) };
        if n < 0 { continue; }
        ctl.player.tick();
        let now = Instant::now();
        let now_ms = ctl.now_s() * 1000.0;
        for (i, pfd) in pfds.iter().enumerate() {
            if pfd.revents == 0 { continue; }
            match roles[i] {
                Role::Listener => {
                    if server.accept() {
                        let mut hello = ctl.status();
                        hello["evt"] = json!("hello");
                        hello["denied"] = json!(inputs.denied);
                        server.send(&hello);
                    }
                }
                Role::Client => {
                    for m in server.read_messages() {
                        let mut resp = ctl.handle(&m);
                        resp["id"] = m.get("id").cloned().unwrap_or(Value::Null);
                        if m.get("cmd").and_then(|c| c.as_str()) == Some("status") {
                            resp["denied"] = json!(inputs.denied);
                        }
                        let theme = resp.get("evt").and_then(|e| e.as_str()) == Some("theme");
                        let quit = resp.get("quit").and_then(|q| q.as_bool()).unwrap_or(false);
                        server.send(&resp);
                        if theme { emit(&mut server, &mut pipe, &json!({"evt": "theme", "slug": resp["slug"]})); }
                        if quit { running = false; }
                    }
                }
                Role::Pipe => {
                    let msgs = pipe.as_mut().unwrap().read_messages();
                    if pipe.as_ref().unwrap().eof { running = false; }
                    let mut themes: Vec<Value> = Vec::new();
                    for m in msgs {
                        let mut resp = ctl.handle(&m);
                        resp["id"] = m.get("id").cloned().unwrap_or(Value::Null);
                        if m.get("cmd").and_then(|c| c.as_str()) == Some("status") {
                            resp["denied"] = json!(inputs.denied);
                        }
                        let theme = resp.get("evt").and_then(|e| e.as_str()) == Some("theme");
                        let quit = resp.get("quit").and_then(|q| q.as_bool()).unwrap_or(false);
                        pipe.as_mut().unwrap().send(&resp);
                        if theme { themes.push(resp["slug"].clone()); }
                        if quit { running = false; }
                    }
                    for slug in themes {
                        emit(&mut server, &mut pipe, &json!({"evt": "theme", "slug": slug}));
                    }
                }
                Role::Input(fd) => {
                    let name = inputs.name(fd);
                    for ev in inputs.read_events(fd) {
                        match ev {
                            evdev::InputEvent::Key { code, down } => {
                                if down && !keys.on_press(code, now_ms) { continue; }
                                let lat = ctl.play(code, now, down, if down { Some(name.as_str()) } else { None });
                                if let (Some(l), true) = (lat, down) {
                                    let energy = (0.55 + ctl.flow_ema * 0.45).clamp(0.4, 1.0);
                                    emit_pipe(&mut pipe, &json!({
                                        "evt": "key",
                                        "latency_ms": l,
                                        "zone": packs::key_zone(code),
                                        "energy": (energy * 100.0).round() / 100.0,
                                    }));
                                }
                            }
                            evdev::InputEvent::Scroll { delta } => {
                                if let Some(l) = ctl.play_scroll(delta, now, now_ms, false) {
                                    emit_pipe(&mut pipe, &json!({
                                        "evt": "key",
                                        "latency_ms": l,
                                        "zone": "scroll",
                                        "energy": 0.48,
                                    }));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    ctl.player.shutdown();
    server.close();
}

enum Role { Input(RawFd), Listener, Client, Pipe }

fn pollfd(fd: RawFd) -> libc::pollfd { libc::pollfd { fd, events: libc::POLLIN, revents: 0 } }
fn emit_pipe(pipe: &mut Option<ipc::LineChannel>, v: &Value) { if let Some(p) = pipe.as_mut() { p.send(v); } }
fn emit(server: &mut ipc::CtlServer, pipe: &mut Option<ipc::LineChannel>, v: &Value) { server.send(v); emit_pipe(pipe, v); }

static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
extern "C" fn handle_signal(_: libc::c_int) { STOP.store(true, std::sync::atomic::Ordering::SeqCst); }
fn stop_requested() -> bool { STOP.load(std::sync::atomic::Ordering::SeqCst) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debounce_same_key_only() {
        let mut k = KeyFilter { last: HashMap::new() };
        assert!(k.on_press(30, 0.0));
        assert!(!k.on_press(30, 10.0));
        assert!(k.on_press(31, 11.0));
        assert!(k.on_press(30, 31.0));
    }
}
