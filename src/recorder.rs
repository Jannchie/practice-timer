//! The daemon's core: turns levels into practice records.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

use chrono::Local;

use crate::audio::{self, Msg, BLOCK_SECONDS};
use crate::detect::Detector;
use crate::segment::{Segmenter, MIN_ACTIVE_SECONDS};
use crate::store::{self, Config};
use crate::take::{Take, TakeRecorder};

/// How often the segment in progress is written to the checkpoint file.
const CHECKPOINT_SECONDS: f64 = 5.0;

/// What the tray icon needs to know.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// An input device has been chosen
    pub configured: bool,
    /// The device is delivering audio
    pub device_ok: bool,
    /// When sound was last heard
    pub last_active: f64,
    /// Sound has been heard, though maybe not enough for a valid segment yet
    pub open: bool,
    /// The valid segment in progress
    pub current: Option<(f64, f64)>,
    /// Incremented for every segment written to the log, so the tray knows
    /// when to re-read it
    pub log_version: u64,
    /// The newest audio recording since the start, if any
    pub take: Option<Take>,
    /// Why the audio is not being recorded although it should be
    pub record_error: Option<String>,
}

impl Status {
    /// Whether the icon shows "playing": a valid segment is in progress, or
    /// sound was heard a moment ago.
    pub fn playing(&self, now: f64) -> bool {
        self.device_ok && self.open && (self.current.is_some() || now - self.last_active < 2.0)
    }
}

pub type Shared = Arc<Mutex<Status>>;

pub struct Recorder {
    detector: Detector,
    seg: Segmenter,
    log: PathBuf,
    open: PathBuf,
    last_save: f64,
    log_version: u64,
}

impl Recorder {
    pub fn new(cfg: &Config, dir: &Path) -> Self {
        let (log, open) = (dir.join(store::LOG_FILE), dir.join(store::OPEN_FILE));
        store::recover_open(&open, &log);
        Self {
            detector: Detector::new(cfg.margin_db, cfg.noise_floor_db, cfg.signal_db),
            seg: Segmenter::new(cfg.gap_seconds, cfg.min_seconds, MIN_ACTIVE_SECONDS),
            log,
            open,
            last_save: 0.0,
            log_version: 0,
        }
    }

    pub fn on_level(&mut self, t: f64, dt: f64, db: f64) {
        let sound = self.detector.feed(db);
        if let Some(closed) = self.seg.feed(t, dt, sound) {
            self.finish(Some(closed));
        } else if let Some((start, end)) = self.seg.current() {
            if t - self.last_save >= CHECKPOINT_SECONDS {
                let _ = store::write_open(&self.open, start, end);
                self.last_save = t;
            }
        }
    }

    /// Ends the segment in progress, when audio stops or the daemon exits.
    pub fn flush(&mut self) {
        let closed = self.seg.close();
        self.finish(closed);
    }

    pub fn status(&self, device_ok: bool) -> Status {
        Status {
            configured: true,
            device_ok,
            last_active: self.seg.last_active(),
            open: self.seg.is_open(),
            current: self.seg.current(),
            log_version: self.log_version,
            ..Status::default()
        }
    }

    fn finish(&mut self, closed: Option<(f64, f64)>) {
        if let Some((start, end)) = closed {
            let _ = store::append_segment(&self.log, start, end);
            self.log_version += 1;
        }
        let _ = fs::remove_file(&self.open);
        self.last_save = 0.0;
    }
}

/// Writes to the daemon log, skipping a message identical to the previous one
/// so a missing device does not fill the file.
struct DaemonLog {
    dir: PathBuf,
    last: String,
}

impl DaemonLog {
    fn write(&mut self, text: &str) {
        if text == self.last {
            return;
        }
        self.last = text.to_string();
        append_log(&self.dir, text);
    }
}

/// Adds a line to the log of the program.
pub fn append_log(dir: &Path, text: &str) {
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(dir.join(store::DAEMON_LOG_FILE)) {
        let _ = writeln!(f, "{} {text}", Local::now().format("%Y-%m-%d %H:%M:%S"));
    }
}

fn publish(shared: &Shared, status: Status) {
    if let Ok(mut current) = shared.lock() {
        *current = status;
    }
}

/// Sleeps, returning early once `stop` is set.
fn wait(stop: &AtomicBool, seconds: u64) {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while !stop.load(Ordering::Relaxed) && Instant::now() < deadline {
        sleep(Duration::from_millis(100));
    }
}

/// Runs until `stop` is set. Waits while no device is configured or the device
/// is missing, and resumes on its own. Saves the segment in progress before
/// returning.
pub fn run(dir: &Path, shared: &Shared, stop: &AtomicBool) {
    let mut log = DaemonLog { dir: dir.to_path_buf(), last: String::new() };
    let stopped = || stop.load(Ordering::Relaxed);
    let mut takes = TakeRecorder::new(dir);
    let status = |rec: &Recorder, takes: &TakeRecorder, device_ok| Status {
        take: takes.take.clone(),
        record_error: takes.error.clone(),
        ..rec.status(device_ok)
    };
    let (tx, rx) = channel();

    while !stopped() {
        let cfg = store::load_config(dir);
        let Some(device) = cfg.device.clone() else {
            log.write("not set up yet: run `practice-timer setup`");
            publish(shared, Status::default());
            wait(stop, 2);
            continue;
        };
        let channel_index = cfg.channel_index();
        let mut rec = Recorder::new(&cfg, dir);
        log.write(&format!("started {}: {device}, input {}", env!("CARGO_PKG_VERSION"), cfg.channel));

        while !stopped() {
            let (stream, rate) = match audio::open_stream(&device, 0, Some(channel_index), tx.clone()) {
                Ok(stream) => stream,
                Err(e) => {
                    log.write(&format!("waiting for the device: {e}"));
                    publish(shared, status(&rec, &takes, false));
                    wait(stop, 5);
                    continue;
                }
            };
            log.write("listening");

            let reason = loop {
                if stopped() {
                    break None;
                }
                match rx.recv_timeout(Duration::from_secs(3)) {
                    Ok(Msg::Levels { db, samples, .. }) => match db.get(channel_index) {
                        Some(&level) => {
                            let now = store::now();
                            rec.on_level(now - BLOCK_SECONDS, BLOCK_SECONDS, level);
                            let (open, valid) = (rec.seg.is_open(), rec.seg.current().is_some());
                            takes.feed(now, rate, &samples, open, valid);
                            if let Some(e) = &takes.error {
                                log.write(&format!("cannot record audio: {e}"));
                            }
                            publish(shared, status(&rec, &takes, true));
                        }
                        None => break Some(format!("the device has only {} input(s)", db.len())),
                    },
                    Ok(Msg::Error { text, .. }) => break Some(text),
                    Err(_) => break Some("no audio data for 3 seconds".to_string()),
                }
            };
            rec.flush();
            takes.finish(store::now());
            publish(shared, status(&rec, &takes, false));
            drop(stream);
            while rx.try_recv().is_ok() {}
            if let Some(reason) = reason {
                log.write(&format!("stopped listening: {reason}"));
                wait(stop, 2);
            }
        }
    }
    log.write("exit");
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f64 = 0.1;
    const QUIET: f64 = -80.0;

    /// A note every second: sharp attack, then a 15 dB/s decay.
    fn feed_playing(rec: &mut Recorder, t: &mut f64, seconds: f64) {
        for i in 0..(seconds / DT).round() as usize {
            rec.on_level(*t, DT, -20.0 - (i % 10) as f64 * 1.5);
            *t += DT;
        }
    }

    fn feed_level(rec: &mut Recorder, t: &mut f64, seconds: f64, db: f64) {
        for _ in 0..(seconds / DT).round() as u32 {
            rec.on_level(*t, DT, db);
            *t += DT;
        }
    }

    fn recorder(dir: &Path) -> (Recorder, f64) {
        let mut rec = Recorder::new(&Config::default(), dir);
        let mut t = 1_800_000_000.0;
        feed_level(&mut rec, &mut t, 5.0, QUIET);
        (rec, t)
    }

    #[test]
    fn records_segments_and_checkpoints() {
        let dir = store::temp_dir("recorder");
        let (log, open) = (dir.join(store::LOG_FILE), dir.join(store::OPEN_FILE));
        let (mut rec, mut t) = recorder(&dir);

        // 12 seconds of playing: not finished yet, only the checkpoint exists
        feed_playing(&mut rec, &mut t, 12.0);
        assert!(open.exists());
        assert!(store::read_segments(&log).is_empty());
        assert_eq!(rec.status(true).log_version, 0);

        // 25 quiet seconds exceed the 20 second gap: logged, checkpoint removed
        feed_level(&mut rec, &mut t, 25.0, QUIET);
        assert!(!open.exists());
        assert_eq!(store::read_segments(&log).len(), 1);
        assert_eq!(rec.status(true).log_version, 1);

        // 8 more seconds, then the audio stops: saved by flush
        feed_playing(&mut rec, &mut t, 8.0);
        rec.flush();
        assert!(!open.exists());
        let segs = store::read_segments(&log);
        let seconds: Vec<i64> = segs.iter().map(|(s, e)| (*e - *s).num_seconds()).collect();
        assert_eq!(seconds, vec![12, 8]);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn killed_process_keeps_checkpointed_part() {
        let dir = store::temp_dir("killed");
        {
            let (mut rec, mut t) = recorder(&dir);
            feed_playing(&mut rec, &mut t, 60.0);
            // No flush: the process was killed
        }
        let _restarted = Recorder::new(&Config::default(), &dir);
        let segs = store::read_segments(&dir.join(store::LOG_FILE));
        assert_eq!(segs.len(), 1);
        let kept = (segs[0].1 - segs[0].0).num_seconds();
        assert!((54..=60).contains(&kept), "only the last checkpoint interval may be lost, kept {kept} s");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn noise_records_nothing() {
        let dir = store::temp_dir("noise");
        let (mut rec, mut t) = recorder(&dir);
        feed_level(&mut rec, &mut t, 120.0, -77.0);
        // Hum that suddenly gets louder is still not practice
        feed_level(&mut rec, &mut t, 120.0, -58.0);
        rec.flush();
        assert!(store::read_segments(&dir.join(store::LOG_FILE)).is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn status_tells_playing_from_bump_and_idle() {
        let dir = store::temp_dir("status");
        let (mut rec, mut t) = recorder(&dir);
        assert!(!rec.status(true).playing(t));

        // Sound just started: shown as playing right away
        feed_playing(&mut rec, &mut t, 0.3);
        assert!(rec.status(true).playing(t));
        // It was only a bump: no longer playing 3 seconds later
        feed_level(&mut rec, &mut t, 3.0, QUIET);
        assert!(!rec.status(true).playing(t));

        // 10 seconds of real playing; a short pause still counts as playing
        feed_playing(&mut rec, &mut t, 10.0);
        feed_level(&mut rec, &mut t, 10.0, QUIET);
        assert!(rec.status(true).playing(t));
        // Not while the device is gone
        assert!(!rec.status(false).playing(t));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn unconfigured_status_is_not_playing() {
        assert!(!Status::default().configured);
        assert!(!Status::default().playing(0.0));
    }
}
