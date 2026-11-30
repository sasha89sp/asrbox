#![cfg(windows)]

use std::collections::VecDeque;
use std::io::{self, BufRead, Write};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use asrbox_core::{decode_supervisor_cmd, encode_worker_msg, ModuleId, SupervisorCmd, WorkerMsg};
use asrbox_platform_api::ToolsPlatform;
use asrbox_platform_windows::{wake_host_window, WindowsDockHost};

use crate::tools::resolve_app_paths;
use crate::worker_overlay::run_overlay_worker;
use crate::APP_VERSION;

pub fn run_worker(module: ModuleId, parent_pid: u32, safe_mode: bool) -> Result<(), String> {
    match module {
        ModuleId::Dock => {
            asrbox_ui_slint::run_dock_host(resolve_app_paths(), APP_VERSION, parent_pid, safe_mode)
        }
        ModuleId::Widgets => asrbox_ui_slint::run_widgets_host(
            resolve_app_paths(),
            APP_VERSION,
            parent_pid,
            safe_mode,
        ),
        ModuleId::Overlay => run_overlay_worker_host(parent_pid),
    }
}

fn run_overlay_worker_host(parent_pid: u32) -> Result<(), String> {
    let mut host = WindowsDockHost::new_worker()?;
    let hwnd_raw = host.host_hwnd_raw();
    let cmd_queue = spawn_stdin_reader(hwnd_raw);
    host.set_supervisor_timer(true);
    emit_msg(&WorkerMsg::Ready {
        module: ModuleId::Overlay.as_str().to_owned(),
        pid: std::process::id(),
    });
    run_overlay_worker(&mut host, cmd_queue, parent_pid)
}

fn spawn_stdin_reader(hwnd_raw: usize) -> Arc<Mutex<VecDeque<SupervisorCmd>>> {
    let q = Arc::new(Mutex::new(VecDeque::new()));
    let q_bg = Arc::clone(&q);
    thread::spawn(move || {
        let stdin = io::stdin();
        for line in stdin.lock().lines().map_while(Result::ok) {
            if let Some(cmd) = decode_supervisor_cmd(&line) {
                if let Ok(mut guard) = q_bg.lock() {
                    guard.push_back(cmd);
                }
                wake_host_window(hwnd_raw);
            }
        }
        if let Ok(mut guard) = q_bg.lock() {
            guard.push_back(SupervisorCmd::Shutdown);
        }
        wake_host_window(hwnd_raw);
    });
    q
}

pub(crate) struct WorkerStats {
    module: &'static str,
    pub(crate) events: u64,
    frames: u64,
    max_us: u64,
    last_emit: Instant,
}

impl WorkerStats {
    pub(crate) fn new(module: &'static str) -> Self {
        Self {
            module,
            events: 0,
            frames: 0,
            max_us: 0,
            last_emit: Instant::now(),
        }
    }

    pub(crate) fn record_frame(&mut self, t0: Instant) {
        self.frames += 1;
        let us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(0);
        if us > self.max_us {
            self.max_us = us;
        }
    }

    pub(crate) fn maybe_emit(&mut self, host: &mut WindowsDockHost) {
        if self.last_emit.elapsed().as_secs() < 2 {
            return;
        }
        self.last_emit = Instant::now();
        let m = host.query_process_metrics();
        emit_msg(&WorkerMsg::Metrics {
            module: self.module.to_owned(),
            ram_kb: m.ram_kb,
            cpu_tenths: m.cpu_tenths_pct,
            gdi: m.gdi_handles,
            user: m.user_handles,
            events: self.events,
            frames: self.frames,
            max_us: self.max_us,
        });
    }
}

pub(crate) fn drain_cmds(q: &Arc<Mutex<VecDeque<SupervisorCmd>>>) -> Vec<SupervisorCmd> {
    q.lock()
        .map(|mut g| g.drain(..).collect())
        .unwrap_or_default()
}

pub(crate) fn emit_log(level: &str, module: &str, message: String) {
    emit_msg(&WorkerMsg::Log {
        level: level.to_owned(),
        module: module.to_owned(),
        message,
    });
}

pub(crate) fn emit_msg(msg: &WorkerMsg) {
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "{}", encode_worker_msg(msg));
    let _ = out.flush();
}
