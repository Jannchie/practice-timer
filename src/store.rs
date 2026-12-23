//! Reading and writing the config, the practice log and the checkpoint file.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{Local, NaiveDate, NaiveDateTime, TimeDelta, TimeZone, Timelike};
use serde::{Deserialize, Serialize};

pub const CLI_EXE: &str = "practice-timer.exe";
pub const DAEMON_EXE: &str = "practice-timerd.exe";
pub const GUI_EXE: &str = "practice-timer-gui.exe";

pub const CONFIG_FILE: &str = "practice_config.json";
pub const LOG_FILE: &str = "practice_log.csv";
pub const OPEN_FILE: &str = "practice_open.json";
pub const LOCK_FILE: &str = "practice.lock";
pub const DAEMON_LOG_FILE: &str = "practice_daemon.log";

const TIME_FORMAT: &str = "%Y-%m-%dT%H:%M:%S";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    /// Input device name. `None` until the setup wizard has run.
    pub device: Option<String>,
    /// Which input of the device the instrument is on (1-based)
    pub channel: usize,
    /// Noise level measured by the setup wizard; only a starting point, the
    /// detector keeps tracking it
    pub noise_floor_db: Option<f64>,
    /// Typical playing level measured by the setup wizard
    pub signal_db: Option<f64>,
    /// How far above the noise floor counts as sound
    pub margin_db: f64,
    /// How finely the raw log is cut: silence longer than this ends a logged
    /// segment
    pub gap_seconds: f64,
    /// Pauses up to this long still count as practice (reading the tab,
    /// watching a lesson). Applied when totals are computed, not when logging,
    /// so changing it re-evaluates the whole history.
    pub pause_seconds: f64,
    /// Shorter segments are dropped (bumping a string, plugging the cable)
    pub min_seconds: f64,
    /// "auto", "en", "zh" or "ja"
    pub language: String,
    /// Let the daemon install new releases
    pub auto_update: bool,
    /// Upload token for the statistics site; `None` while sharing is off
    pub share_token: Option<String>,
    /// Record the instrument to audio files while it is played
    pub record: bool,
    /// Folder for the recordings; `None` is `Music\Practice` in the user's folder
    pub recording_dir: Option<String>,
    /// Recordings without a mark are deleted after this many days; 0 keeps them
    pub recording_days: u32,
    /// Where rclone copies finished recordings to, such as "b2:bucket/practice"
    pub recording_remote: Option<String>,
}

impl Config {
    /// 0-based, as in the audio data
    pub fn channel_index(&self) -> usize {
        self.channel.max(1) - 1
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            device: None,
            channel: 1,
            noise_floor_db: None,
            signal_db: None,
            margin_db: 12.0,
            gap_seconds: 20.0,
            pause_seconds: 120.0,
            min_seconds: 5.0,
            language: "auto".into(),
            auto_update: true,
            share_token: None,
            record: false,
            recording_dir: None,
            recording_days: 0,
            recording_remote: None,
        }
    }
}

/// Data lives next to the executable.
pub fn data_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn load_config(dir: &Path) -> Config {
    fs::read_to_string(dir.join(CONFIG_FILE))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// A program that ships with Windows. The full path keeps a different `tar` or
/// `curl` on PATH from being picked up.
pub fn system_program(name: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    PathBuf::from(root).join("System32").join(name)
}

pub fn save_config(dir: &Path, cfg: &Config) -> io::Result<()> {
    fs::write(dir.join(CONFIG_FILE), serde_json::to_string_pretty(cfg)?)
}

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

pub fn to_local(t: f64) -> NaiveDateTime {
    Local
        .timestamp_opt(t.round() as i64, 0)
        .earliest()
        .map(|d| d.naive_local())
        .unwrap_or_default()
}

pub fn append_segment(log: &Path, start: f64, end: f64) -> io::Result<()> {
    let is_new = !log.exists();
    let mut f = OpenOptions::new().create(true).append(true).open(log)?;
    if is_new {
        writeln!(f, "start,end,seconds")?;
    }
    writeln!(
        f,
        "{},{},{:.1}",
        to_local(start).format(TIME_FORMAT),
        to_local(end).format(TIME_FORMAT),
        end - start
    )
}

pub fn read_segments(log: &Path) -> Vec<(NaiveDateTime, NaiveDateTime)> {
    let Ok(text) = fs::read_to_string(log) else { return Vec::new() };
    text.lines()
        .filter_map(|line| {
            let mut cols = line.split(',');
            let start = NaiveDateTime::parse_from_str(cols.next()?.trim(), TIME_FORMAT).ok()?;
            let end = NaiveDateTime::parse_from_str(cols.next()?.trim(), TIME_FORMAT).ok()?;
            Some((start, end))
        })
        .collect()
}

pub type Span = (NaiveDateTime, NaiveDateTime);

/// The logged segments plus the one in progress, which is not in the log yet.
pub fn segments_with(dir: &Path, open: Option<(f64, f64)>) -> Vec<Span> {
    let mut segments = read_segments(&dir.join(LOG_FILE));
    segments.extend(open.map(|(start, end)| (to_local(start), to_local(end))));
    segments
}

/// All segments, with the last checkpoint of the one in progress.
pub fn all_segments(dir: &Path) -> Vec<Span> {
    segments_with(dir, read_open(&dir.join(OPEN_FILE)))
}

/// Joins logged segments that are at most `pause` seconds apart, so that short
/// breaks between them count as practice.
pub fn merge_pauses(segments: &[Span], pause: f64) -> Vec<Span> {
    let mut sorted = segments.to_vec();
    sorted.sort();
    let mut merged: Vec<Span> = Vec::with_capacity(sorted.len());
    for (start, end) in sorted {
        match merged.last_mut() {
            Some(last) if (start - last.1).num_milliseconds() as f64 / 1000.0 <= pause => {
                last.1 = last.1.max(end);
            }
            _ => merged.push((start, end)),
        }
    }
    merged
}

/// Returns {day: (seconds, segment count)}. A segment crossing midnight is split
/// by day and counted on the day it started.
pub fn daily_totals(segments: &[(NaiveDateTime, NaiveDateTime)]) -> BTreeMap<NaiveDate, (f64, u32)> {
    let mut days: BTreeMap<NaiveDate, (f64, u32)> = BTreeMap::new();
    let seconds = |a: NaiveDateTime, b: NaiveDateTime| (b - a).num_milliseconds() as f64 / 1000.0;
    for &(start, end) in segments {
        days.entry(start.date()).or_default().1 += 1;
        let mut s = start;
        while s.date() < end.date() {
            let Some(midnight) = s.date().succ_opt().and_then(|d| d.and_hms_opt(0, 0, 0)) else { break };
            days.entry(s.date()).or_default().0 += seconds(s, midnight);
            s = midnight;
        }
        days.entry(s.date()).or_default().0 += seconds(s, end);
    }
    days
}

/// Seconds of practice in each hour of the day, over the whole history.
pub fn hourly_totals(segments: &[Span]) -> [f64; 24] {
    let mut hours = [0.0; 24];
    for &(start, end) in segments {
        let mut s = start;
        while s < end {
            let into_hour = TimeDelta::seconds((s.minute() * 60 + s.second()) as i64);
            let next = (s - into_hour + TimeDelta::hours(1)).min(end);
            hours[s.hour() as usize] += (next - s).num_milliseconds() as f64 / 1000.0;
            s = next;
        }
    }
    hours
}

pub fn fmt(seconds: f64) -> String {
    let s = seconds.round() as u64;
    format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
}

#[derive(Serialize, Deserialize)]
struct OpenSegment {
    start: f64,
    end: f64,
}

/// The segment in progress is checkpointed regularly so a killed process does
/// not lose all of it.
pub fn write_open(path: &Path, start: f64, end: f64) -> io::Result<()> {
    fs::write(path, serde_json::to_string(&OpenSegment { start, end })?)
}

pub fn read_open(path: &Path) -> Option<(f64, f64)> {
    let seg: OpenSegment = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
    Some((seg.start, seg.end))
}

/// After an unclean exit, moves the checkpointed segment into the log.
pub fn recover_open(open: &Path, log: &Path) {
    if let Some((start, end)) = read_open(open) {
        let _ = append_segment(log, start, end);
    }
    let _ = fs::remove_file(open);
}

/// Opens the lock file exclusively. Failure means the daemon is already running.
pub fn acquire_lock(dir: &Path) -> Option<File> {
    OpenOptions::new().write(true).create(true).share_mode(0).open(dir.join(LOCK_FILE)).ok()
}

#[cfg(test)]
pub(crate) fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("practice-timer-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> f64 {
        Local.with_ymd_and_hms(y, m, d, h, min, 0).unwrap().timestamp() as f64
    }

    #[test]
    fn log_roundtrip_and_daily_totals() {
        let dir = temp_dir("roundtrip");
        let log = dir.join(LOG_FILE);
        let a = at(2026, 12, 6, 20, 0);
        let b = at(2026, 12, 6, 23, 50);
        append_segment(&log, a, a + 600.0).unwrap();
        append_segment(&log, b, b + 1200.0).unwrap(); // 10 + 10 minutes across midnight
        let days = daily_totals(&read_segments(&log));
        assert_eq!(days[&NaiveDate::from_ymd_opt(2026, 12, 6).unwrap()], (1200.0, 2));
        assert_eq!(days[&NaiveDate::from_ymd_opt(2026, 12, 7).unwrap()], (600.0, 0));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn short_pauses_are_merged_long_ones_are_not() {
        let t = |h: u32, m: u32, s: u32| NaiveDate::from_ymd_opt(2026, 12, 6).unwrap().and_hms_opt(h, m, s).unwrap();
        let segments = [
            (t(21, 10, 0), t(21, 12, 0)), // out of order on purpose
            (t(20, 0, 0), t(20, 1, 0)),
            (t(20, 1, 30), t(20, 2, 0)), // 30 s after the previous one
            (t(20, 4, 0), t(20, 5, 0)),  // exactly 120 s after
            (t(20, 7, 1), t(20, 8, 0)),  // 121 s after
        ];
        let merged = merge_pauses(&segments, 120.0);
        assert_eq!(
            merged,
            vec![(t(20, 0, 0), t(20, 5, 0)), (t(20, 7, 1), t(20, 8, 0)), (t(21, 10, 0), t(21, 12, 0))]
        );
        // The pauses inside a merged segment count towards the total
        let day = NaiveDate::from_ymd_opt(2026, 12, 6).unwrap();
        assert_eq!(daily_totals(&merged)[&day], (300.0 + 59.0 + 120.0, 3));
        // No tolerance leaves the log as it is, apart from sorting
        assert_eq!(merge_pauses(&segments, 0.0).len(), 5);
        // An overlapping segment never shortens the one it merges into
        let nested = [(t(20, 0, 0), t(20, 10, 0)), (t(20, 2, 0), t(20, 3, 0))];
        assert_eq!(merge_pauses(&nested, 120.0), vec![(t(20, 0, 0), t(20, 10, 0))]);
    }

    #[test]
    fn hourly_totals_split_at_the_hour_and_across_midnight() {
        let t = |d: u32, h: u32, m: u32| NaiveDate::from_ymd_opt(2026, 12, d).unwrap().and_hms_opt(h, m, 0).unwrap();
        let hours = hourly_totals(&[(t(6, 22, 50), t(7, 0, 10)), (t(8, 22, 0), t(8, 22, 5))]);
        assert_eq!((hours[22], hours[23], hours[0]), (900.0, 3600.0, 600.0));
        assert_eq!(hours.iter().sum::<f64>(), 5100.0);
    }

    #[test]
    fn open_segment_is_recovered_into_log() {
        let dir = temp_dir("recover");
        let (open, log) = (dir.join(OPEN_FILE), dir.join(LOG_FILE));
        let a = at(2026, 12, 6, 20, 0);
        write_open(&open, a, a + 90.0).unwrap();
        assert_eq!(read_open(&open), Some((a, a + 90.0)));
        recover_open(&open, &log);
        assert!(!open.exists());
        assert_eq!(read_segments(&log).len(), 1);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn config_defaults_fill_missing_fields() {
        let dir = temp_dir("config");
        // Unknown fields from older versions are ignored, missing ones get defaults
        fs::write(dir.join(CONFIG_FILE), r#"{"device": "Interface", "channel": 2, "threshold_db": -42.5}"#).unwrap();
        let cfg = load_config(&dir);
        assert_eq!(cfg.device.as_deref(), Some("Interface"));
        assert_eq!(cfg.channel, 2);
        assert_eq!(cfg.margin_db, 12.0);
        assert_eq!(cfg.pause_seconds, 120.0);
        assert_eq!(load_config(&dir.join("missing")), Config::default());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn lock_is_exclusive() {
        let dir = temp_dir("lock");
        let first = acquire_lock(&dir);
        assert!(first.is_some());
        assert!(acquire_lock(&dir).is_none());
        drop(first);
        assert!(acquire_lock(&dir).is_some());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn formats_duration() {
        assert_eq!(fmt(3725.0), "1:02:05");
    }
}
