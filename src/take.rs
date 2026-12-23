//! Records the instrument as it arrives from the interface, before any effect,
//! to one FLAC file per stretch of playing.

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use chrono::{NaiveDate, NaiveDateTime, TimeDelta};
use flacenc::bitsink::ByteSink;
use flacenc::component::{BitRepr, Stream, StreamInfo};
use flacenc::error::{Verified, Verify};
use flacenc::source::{Fill, FrameBuf};
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

use crate::store::{self, Config};
use crate::tray::wide;

/// Kept from before the first note, so that its attack is not cut off.
const PREROLL_SECONDS: f64 = 3.0;
/// How often the settings and the free space are looked at.
const CHECK_SECONDS: f64 = 2.0;
/// Recording stops rather than fill the disk.
const MIN_FREE_BYTES: u64 = 2 << 30;

const NAME_FORMAT: &str = "%Y-%m-%d_%H-%M-%S";
const MARKS_FILE: &str = "marks.csv";

const BITS: usize = 24;
const BLOCK: usize = 4096;
/// The format has no shorter blocks than 16 samples, except the last one; the
/// encoder wants more
const MIN_BLOCK: usize = 64;

/// A mono 24-bit FLAC file, written as the audio arrives. It can be played at
/// any moment: a process that is killed only loses the last block.
pub struct FlacWriter {
    file: File,
    info: StreamInfo,
    config: Verified<flacenc::config::Encoder>,
    pending: Vec<i32>,
    frames: usize,
}

fn other(e: impl std::fmt::Debug) -> io::Error {
    io::Error::other(format!("{e:?}"))
}

impl FlacWriter {
    pub fn create(path: &Path, rate: usize) -> io::Result<Self> {
        let mut info = StreamInfo::new(rate, 1, BITS).map_err(other)?;
        info.set_block_sizes(BLOCK, BLOCK).map_err(other)?;
        // Not known, like the length until the end
        info.set_frame_sizes(0, 0).map_err(other)?;
        let config = flacenc::config::Encoder::default().into_verified().map_err(|(_, e)| other(e))?;
        let file = OpenOptions::new().write(true).create_new(true).open(path)?;
        let mut writer = Self { file, info, config, pending: Vec::new(), frames: 0 };
        writer.write_header()?;
        Ok(writer)
    }

    fn write_header(&mut self) -> io::Result<()> {
        let mut sink = ByteSink::new();
        Stream::with_stream_info(self.info.clone()).write(&mut sink).map_err(other)?;
        self.file.write_all(sink.as_slice())
    }

    pub fn push(&mut self, samples: impl Iterator<Item = f32>) -> io::Result<()> {
        // 24-bit samples survive the way through f32 unchanged
        let scale = (1 << (BITS - 1)) as f32;
        self.pending.extend(samples.map(|s| ((s * scale).round() as i32).clamp(-(1 << 23), (1 << 23) - 1)));
        let mut done = 0;
        while self.pending.len() - done >= BLOCK {
            self.encode(done, BLOCK)?;
            done += BLOCK;
        }
        self.pending.drain(..done);
        Ok(())
    }

    fn encode(&mut self, from: usize, size: usize) -> io::Result<()> {
        let mut buf = FrameBuf::with_size(1, size).map_err(other)?;
        buf.fill_interleaved(&self.pending[from..from + size]).map_err(other)?;
        let frame = flacenc::encode_fixed_size_frame(&self.config, &buf, self.frames, &self.info).map_err(other)?;
        let mut sink = ByteSink::new();
        frame.write(&mut sink).map_err(other)?;
        self.file.write_all(sink.as_slice())?;
        self.frames += 1;
        self.info.set_total_samples(self.info.total_samples() + size);
        Ok(())
    }

    pub fn finish(mut self) -> io::Result<()> {
        if !self.pending.is_empty() {
            let size = self.pending.len().max(MIN_BLOCK);
            self.pending.resize(size, 0);
            self.encode(0, size)?;
        }
        self.file.seek(SeekFrom::Start(0))?;
        self.write_header()
    }
}

/// One recording, for the tray: the newest one, finished or not.
#[derive(Clone, Debug, PartialEq)]
pub struct Take {
    pub path: PathBuf,
    pub start: f64,
    /// `None` while it is being recorded
    pub end: Option<f64>,
}

/// Follows the segments of the practice log and records each of them.
pub struct TakeRecorder {
    /// Where the config is
    data_dir: PathBuf,
    /// The recordings folder; `None` while recording is off
    folder: Option<PathBuf>,
    check_at: f64,
    /// What was heard before it was known to be playing
    buffer: VecDeque<f32>,
    writer: Option<FlacWriter>,
    /// After a failure, until the next check
    blocked: bool,
    pub error: Option<String>,
    pub take: Option<Take>,
}

impl TakeRecorder {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            data_dir: data_dir.to_path_buf(),
            folder: None,
            check_at: 0.0,
            buffer: VecDeque::new(),
            writer: None,
            blocked: false,
            error: None,
            take: None,
        }
    }

    /// Takes one block that ended at `now`. `open` and `valid` are the state of
    /// the segment: sound was heard, and it was enough to count as practice.
    pub fn feed(&mut self, now: f64, rate: u32, samples: &[f32], open: bool, valid: bool) {
        if (self.check_at - now).abs() > CHECK_SECONDS || now >= self.check_at {
            self.check_at = now + CHECK_SECONDS;
            self.check(now);
        }
        if self.folder.is_none() {
            return;
        }
        if self.writer.is_some() && !valid {
            self.finish(now);
        }
        if let Some(writer) = &mut self.writer {
            if let Err(e) = writer.push(samples.iter().copied()) {
                self.fail(now, e.to_string());
            }
            return;
        }
        self.buffer.extend(samples);
        if valid && !self.blocked {
            if let Err(e) = self.start(now, rate as usize) {
                self.fail(now, e.to_string());
            }
        } else if !open || self.blocked {
            let keep = (PREROLL_SECONDS * rate as f64) as usize;
            self.buffer.drain(..self.buffer.len().saturating_sub(keep));
        }
    }

    /// Completes the file in progress: the segment ended, or the audio stopped.
    pub fn finish(&mut self, now: f64) {
        self.buffer.clear();
        let Some(writer) = self.writer.take() else { return };
        if let Some(take) = &mut self.take {
            take.end = Some(now);
        }
        if let Err(e) = writer.finish() {
            self.error = Some(e.to_string());
        }
    }

    fn check(&mut self, now: f64) {
        let cfg = store::load_config(&self.data_dir);
        let wanted = cfg.record.then(|| folder(&cfg));
        if wanted != self.folder {
            // Turned off, or moved: the rest goes to a new file
            self.finish(now);
            self.folder = wanted;
            self.error = None;
        }
        self.blocked = false;
        if let (Some(_), Some(folder)) = (&self.writer, &self.folder) {
            if let Err(e) = check_space(folder) {
                self.fail(now, e.to_string());
            }
        }
    }

    fn start(&mut self, now: f64, rate: usize) -> io::Result<()> {
        let Some(folder) = &self.folder else { return Ok(()) };
        fs::create_dir_all(folder)?;
        check_space(folder)?;
        let start = now - self.buffer.len() as f64 / rate as f64;
        let path = folder.join(file_name(&self.data_dir, start, "flac"));
        let mut writer = FlacWriter::create(&path, rate)?;
        writer.push(self.buffer.drain(..))?;
        self.writer = Some(writer);
        self.take = Some(Take { path, start, end: None });
        self.error = None;
        Ok(())
    }

    fn fail(&mut self, now: f64, error: String) {
        self.finish(now);
        self.error = Some(error);
        self.blocked = true;
    }
}

/// Where recordings and videos go.
pub fn folder(cfg: &Config) -> PathBuf {
    match &cfg.recording_dir {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("Music").join("Practice"),
    }
}

/// The time and the hours practiced so far: `2026-12-23_16-18-45_226h.flac`.
pub fn file_name(data_dir: &Path, start: f64, extension: &str) -> String {
    let segments = store::all_segments(data_dir);
    let sessions = store::merge_pauses(&segments, store::load_config(data_dir).pause_seconds);
    let total: f64 = store::daily_totals(&sessions).values().map(|day| day.0).sum();
    format!("{}_{}h.{extension}", store::to_local(start).format(NAME_FORMAT), (total / 3600.0) as u64)
}

/// When a recording of the instrument started, if it still has its name.
fn time_in(name: &str) -> Option<NaiveDateTime> {
    let (time, hours) = name.strip_suffix("h.flac")?.rsplit_once('_')?;
    hours.parse::<u64>().ok()?;
    NaiveDateTime::parse_from_str(time, NAME_FORMAT).ok()
}

/// The dry signal that belongs to a video. Not a name that `time_in` knows, so
/// it stays as long as the video.
pub fn dry_path(video: &Path) -> PathBuf {
    let stem = video.file_stem().unwrap_or_default().to_string_lossy();
    video.with_file_name(format!("{stem}_video.flac"))
}

/// Whether a file in the recordings folder is one of ours, renamed or not.
pub fn is_recording(name: &str) -> bool {
    name == MARKS_FILE || [".flac", ".mov", ".mp4", ".webm"].iter().any(|e| name.ends_with(e))
}

/// Fails when the disk of `folder` is almost full.
pub fn check_space(folder: &Path) -> io::Result<()> {
    check_space_for(folder, 0)
}

/// The same after another `needed` bytes were written.
pub fn check_space_for(folder: &Path, needed: u64) -> io::Result<()> {
    match free_bytes(folder) {
        Some(free) if free < MIN_FREE_BYTES + needed => Err(io::Error::other("less than 2 GB left on the disk")),
        _ => Ok(()),
    }
}

/// Space left for this user on the disk of `folder`.
pub fn free_bytes(folder: &Path) -> Option<u64> {
    let mut free = 0;
    let path = wide(&folder.to_string_lossy());
    let ok = unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut free, null_mut(), null_mut()) };
    (ok != 0).then_some(free)
}

/// Notes the current moment of a recording in `marks.csv` next to it. For one
/// that has ended this is its end.
pub fn mark(take: &Take, now: f64) -> io::Result<()> {
    let folder = take.path.parent().unwrap_or(Path::new("."));
    let marks = folder.join(MARKS_FILE);
    let is_new = !marks.exists();
    let mut f = OpenOptions::new().create(true).append(true).open(marks)?;
    if is_new {
        writeln!(f, "file,position")?;
    }
    let name = take.path.file_name().unwrap_or_default().to_string_lossy();
    writeln!(f, "{name},{}", store::fmt((take.end.unwrap_or(now) - take.start).max(0.0)))
}

/// Deletes recordings older than `days`, except those with a mark. Only files
/// that still have the name they were given are touched, so renaming one or
/// moving it to a subfolder keeps it, too.
pub fn clean(folder: &Path, days: u32, today: NaiveDate) -> io::Result<usize> {
    let marks = match fs::read_to_string(folder.join(MARKS_FILE)) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        // Deleting could hit a marked one
        Err(e) => return Err(e),
    };
    let marked: Vec<&str> = marks.lines().filter_map(|line| line.split(',').next()).collect();
    let mut deleted = 0;
    for entry in fs::read_dir(folder)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(time) = time_in(&name) else { continue };
        if today - time.date() > TimeDelta::days(days.into()) && !marked.contains(&name.as_str()) {
            fs::remove_file(entry.path())?;
            deleted += 1;
        }
    }
    Ok(deleted)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48000;
    const BLOCK_LEN: usize = 4800;

    /// Integer samples, as an interface delivers them
    fn sample(i: usize) -> i32 {
        let t = i as f64 / RATE as f64;
        let tone = (t * 110.0 * std::f64::consts::TAU).sin() * 0.5 + (t * 997.0 * std::f64::consts::TAU).sin() * 0.2;
        (tone * 8_388_607.0) as i32 + (i * 7919 % 13) as i32
    }

    fn as_float(s: i32) -> f32 {
        s as f32 / 8_388_608.0
    }

    fn decode(path: &Path) -> (u32, Option<u64>, Vec<i32>) {
        let mut reader = claxon::FlacReader::open(path).unwrap();
        let info = reader.streaminfo();
        assert_eq!((info.channels, info.bits_per_sample), (1, 24));
        (info.sample_rate, info.samples, reader.samples().map(|s| s.unwrap()).collect())
    }

    fn turn_on(dir: &Path) -> PathBuf {
        let folder = dir.join("takes");
        let cfg = Config { record: true, recording_dir: Some(folder.to_string_lossy().into()), ..Config::default() };
        store::save_config(dir, &cfg).unwrap();
        folder
    }

    fn files(folder: &Path) -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).collect();
        files.sort();
        files
    }

    /// Feeds numbered samples, so that what ends up in a file can be compared
    struct Feed {
        t: f64,
        i: usize,
    }

    impl Feed {
        fn run(&mut self, rec: &mut TakeRecorder, seconds: f64, open: bool, valid: bool) {
            for _ in 0..(seconds * 10.0).round() as usize {
                let block: Vec<f32> = (self.i..self.i + BLOCK_LEN).map(|i| as_float(sample(i))).collect();
                self.i += BLOCK_LEN;
                self.t += 0.1;
                rec.feed(self.t, RATE, &block, open, valid);
            }
        }
    }

    #[test]
    fn a_stretch_becomes_one_lossless_file_with_what_came_before() {
        let dir = store::temp_dir("take");
        let folder = turn_on(&dir);
        let mut rec = TakeRecorder::new(&dir);
        let mut feed = Feed { t: 1_800_000_000.0, i: 0 };
        feed.run(&mut rec, 10.0, false, false);
        feed.run(&mut rec, 5.0, true, false);
        assert!(files(&folder).is_empty());
        feed.run(&mut rec, 20.0, true, true);
        assert_eq!(rec.error, None);
        assert_eq!(rec.take.as_ref().unwrap().end, None);
        feed.run(&mut rec, 1.0, false, false);

        let files = files(&folder);
        assert_eq!(files.len(), 1);
        let (rate, length, samples) = decode(&files[0]);
        // From 3 seconds before the sound to the end of the segment
        let expected: Vec<i32> = (7 * RATE as usize..35 * RATE as usize).map(sample).collect();
        assert_eq!((rate, length), (RATE, Some(expected.len() as u64)));
        assert!(samples == expected, "the samples are not the ones that came in");
        let take = rec.take.unwrap();
        assert!((take.start - 1_800_000_007.0).abs() < 0.01);
        assert!(take.end.is_some());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn names_carry_the_hours_practiced_so_far() {
        let dir = store::temp_dir("take-name");
        let now = 1_800_000_000.0;
        let log = dir.join(store::LOG_FILE);
        store::append_segment(&log, now - 90_000.0, now - 90_000.0 + 7000.0).unwrap();
        store::append_segment(&log, now - 5000.0, now - 1000.0).unwrap();
        let name = file_name(&dir, now, "flac");
        assert!(name.ends_with("_3h.flac"), "{name}");
        assert_eq!(time_in(&name), Some(store::to_local(now)));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_killed_process_leaves_a_playable_file() {
        let dir = store::temp_dir("take-killed");
        let folder = turn_on(&dir);
        let mut rec = TakeRecorder::new(&dir);
        Feed { t: 1_800_000_000.0, i: 0 }.run(&mut rec, 10.0, true, true);
        drop(rec);
        let (_, length, samples) = decode(&files(&folder)[0]);
        assert_eq!(length, None);
        assert!(samples.len() > 10 * RATE as usize - BLOCK);
        assert!(samples.iter().enumerate().all(|(i, s)| *s == sample(i)));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn nothing_is_written_for_a_bump_or_while_off() {
        let dir = store::temp_dir("take-off");
        let mut rec = TakeRecorder::new(&dir);
        let mut feed = Feed { t: 1_800_000_000.0, i: 0 };
        feed.run(&mut rec, 10.0, true, true);
        assert_eq!((rec.take.clone(), rec.buffer.len()), (None, 0));

        // Turned on, then off again, while playing
        let folder = turn_on(&dir);
        feed.run(&mut rec, 5.0, true, true);
        assert_eq!(files(&folder).len(), 1);
        store::save_config(&dir, &Config::default()).unwrap();
        feed.run(&mut rec, 5.0, true, true);
        assert!(rec.take.as_ref().unwrap().end.is_some());

        turn_on(&dir);
        feed.run(&mut rec, 5.0, true, false);
        feed.run(&mut rec, 5.0, false, false);
        assert_eq!(files(&folder).len(), 1);
        assert_eq!(rec.buffer.len(), 3 * RATE as usize);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn an_unusable_folder_is_reported_and_tried_again() {
        let dir = store::temp_dir("take-error");
        let folder = turn_on(&dir);
        fs::write(&folder, "a file where the folder should be").unwrap();
        let mut rec = TakeRecorder::new(&dir);
        let mut feed = Feed { t: 1_800_000_000.0, i: 0 };
        feed.run(&mut rec, 10.0, true, true);
        assert!(rec.error.is_some() && rec.take.is_none());
        assert!(rec.buffer.len() <= 3 * RATE as usize);
        fs::remove_file(&folder).unwrap();
        feed.run(&mut rec, 5.0, true, true);
        assert!(rec.error.is_none() && rec.take.is_some());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn cleaning_spares_marked_renamed_and_recent_files() {
        let dir = store::temp_dir("take-clean");
        let old = dir.join("2026-10-01_20-00-00_201h.flac");
        let marked = dir.join("2026-10-02_20-00-00_202h.flac");
        for path in [&old, &marked, &dir.join("solo idea.flac"), &dir.join("2026-12-01_20-00-00_220h.flac"), &dir.join("2026-10-03_20-00-00_203h_video.flac")] {
            fs::write(path, "").unwrap();
        }
        mark(&Take { path: marked.clone(), start: 100.0, end: None }, 165.0).unwrap();
        assert_eq!(fs::read_to_string(dir.join(MARKS_FILE)).unwrap(), "file,position\n2026-10-02_20-00-00_202h.flac,0:01:05\n");
        let today = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap();
        assert_eq!(clean(&dir, 60, today).unwrap(), 1);
        assert!(!old.exists() && marked.exists());
        assert_eq!(files(&dir).len(), 5);
        let _ = fs::remove_dir_all(dir);
    }
}
