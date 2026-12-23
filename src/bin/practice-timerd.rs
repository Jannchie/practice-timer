//! The daemon: no window, only a tray icon. Starts at login and keeps listening.
#![windows_subsystem = "windows"]

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use practice_timer::recorder::{self, Shared};
use practice_timer::{backup, lang, share, store, take, tray};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

const UPDATE_INTERVAL_SECONDS: f64 = 24.0 * 3600.0;
/// Wait before trying an upload again, for example while offline
const SYNC_RETRY_SECONDS: f64 = 300.0;
const CLEAN_INTERVAL_SECONDS: f64 = 3600.0;

/// Uploads recordings within seconds after they end, if a remote is set, and
/// deletes those that are past their time, if there is a limit. With a remote
/// only once everything is there. Has a thread of its own, since a video can
/// take long.
fn recordings_loop(dir: &Path) {
    let log = |text: String| recorder::append_log(dir, &text);
    let mut uploaded: Option<(PathBuf, String, backup::Files)> = None;
    let (mut retry_at, mut last_clean) = (0.0, 0.0);
    loop {
        thread::sleep(Duration::from_secs(5));
        let cfg = store::load_config(dir);
        let folder = take::folder(&cfg);
        if let Some(remote) = &cfg.recording_remote {
            let known = uploaded.as_ref().filter(|(f, ..)| *f == folder).map(|(.., files)| files);
            let Ok(files) = backup::finished_files(&folder, known) else { continue };
            let current = (folder.clone(), remote.clone(), files);
            if uploaded.as_ref() != Some(&current) {
                if store::now() < retry_at {
                    continue;
                }
                let result = if current.2.is_empty() { Ok(()) } else { backup::upload(&folder, remote, &current.2) };
                backup::set_error(result.clone().err());
                if let Err(e) = result {
                    retry_at = store::now() + SYNC_RETRY_SECONDS;
                    log(format!("recording upload failed: {e}"));
                    continue;
                }
                uploaded = Some(current);
            }
        } else {
            uploaded = None;
            backup::set_error(None);
        }

        if cfg.recording_days > 0 && store::now() - last_clean >= CLEAN_INTERVAL_SECONDS {
            last_clean = store::now();
            match take::clean(&folder, cfg.recording_days, chrono::Local::now().date_naive()) {
                Ok(0) => {}
                Ok(n) => log(format!("deleted {n} recording(s) older than {} days", cfg.recording_days)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => log(format!("could not clean up recordings: {e}")),
            }
        }
    }
}

/// Once a minute: uploads the totals when they differ from the last upload
/// (a new segment, or a changed pause setting), if sharing is on. Runs
/// `practice-timer update` a minute after start and then once a day, but not
/// while something is being played: an update restarts this process.
fn background_loop(dir: &Path, shared: &Shared) {
    let log = |text: String| recorder::append_log(dir, &text);
    let (mut last_update, mut last_failed_upload) = (0.0, 0.0);
    let mut uploaded = None;
    loop {
        // Short sleeps, so that time spent in standby counts
        thread::sleep(Duration::from_secs(60));
        let Ok(status) = shared.lock().map(|s| s.clone()) else { continue };
        let cfg = store::load_config(dir);

        if cfg.share_token.is_some() && store::now() - last_failed_upload >= SYNC_RETRY_SECONDS {
            let body = share::current(dir, &cfg);
            if uploaded.as_ref() != Some(&body) {
                match share::upload(dir, &body) {
                    Ok(()) => uploaded = Some(body),
                    Err(e) => {
                        last_failed_upload = store::now();
                        log(format!("upload failed: {e}"));
                    }
                }
            }
        }

        let ready = status.configured && !status.open;
        if !ready || store::now() - last_update < UPDATE_INTERVAL_SECONDS || !cfg.auto_update {
            continue;
        }
        last_update = store::now();
        // stdout is not captured: the installer keeps printing after it has
        // stopped this process, and would fail on a closed pipe
        let result = Command::new(dir.join(store::CLI_EXE))
            .arg("update")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        let failure = match result {
            Ok(output) if output.status.success() => continue,
            Ok(output) => String::from_utf8_lossy(&output.stderr).trim().to_string(),
            Err(e) => e.to_string(),
        };
        log(format!("update failed: {failure}"));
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
        move || background_loop(&dir, &shared)
    });
    thread::spawn({
        let dir = dir.clone();
        move || recordings_loop(&dir)
    });
    tray::run(&dir, shared, stop, worker);
}
