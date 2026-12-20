//! The daemon: no window, only a tray icon. Starts at login and keeps listening.
#![windows_subsystem = "windows"]

use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use practice_timer::recorder::{self, Shared};
use practice_timer::{lang, store, tray};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

const UPDATE_INTERVAL_SECONDS: f64 = 24.0 * 3600.0;

/// Runs `practice-timer update` a minute after start and then once a day, but
/// not while something is being played: an update restarts this process.
fn update_loop(dir: &Path, shared: &Shared) {
    let mut last = 0.0;
    loop {
        // Short sleeps, so that time spent in standby counts
        thread::sleep(Duration::from_secs(60));
        let ready = shared.lock().is_ok_and(|s| s.configured && !s.open);
        if !ready || store::now() - last < UPDATE_INTERVAL_SECONDS || !store::load_config(dir).auto_update {
            continue;
        }
        last = store::now();
        let _ = Command::new(dir.join(store::CLI_EXE))
            .arg("update")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
}

fn main() {
    let dir = store::data_dir();
    // A second instance would count everything twice
    let Some(_lock) = store::acquire_lock(&dir) else { return };
    lang::init(&store::load_config(&dir).language);

    let shared = Shared::default();
    let stop = Arc::new(AtomicBool::new(false));
    let worker = thread::spawn({
        let (dir, shared, stop) = (dir.clone(), shared.clone(), stop.clone());
        move || recorder::run(&dir, &shared, &stop)
    });
    thread::spawn({
        let (dir, shared) = (dir.clone(), shared.clone());
        move || update_loop(&dir, &shared)
    });
    tray::run(&dir, shared, stop, worker);
}
