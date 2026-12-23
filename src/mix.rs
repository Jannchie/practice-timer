//! Puts the dry signal of the instrument into a video: records it for as long
//! as the video runs, lines it up with the sound of the video and has ffmpeg
//! write both into one file.
//!
//! The left channel of the video is the microphone. The right one, if there is
//! one, is the guide: the same input as the dry signal, but as the browser heard
//! it, on the clock of the video. It matches even when the instrument is played
//! over headphones and the microphone hears next to nothing.

use std::io;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

use crate::audio::{self, Msg, BLOCK_SECONDS};
use crate::backup::last_line;
use crate::take::FlacWriter;

/// Without audio for this long the interface is taken to be gone
const SILENCE_LIMIT: Duration = Duration::from_secs(3);

/// What was recorded, on the clock of this computer.
pub struct Dry {
    /// When the first sample was played
    pub start: Instant,
    /// Until the last one
    pub elapsed: f64,
    pub samples: u64,
    pub rate: u32,
}

/// A recording of the instrument in a thread of its own, which also owns the
/// audio stream.
pub struct DryRecorder {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<Result<Dry, String>>,
}

impl DryRecorder {
    /// Returns once audio arrives, so that a video started now is covered.
    pub fn start(device: String, channel_index: usize, path: &Path) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let (ready, started) = channel();
        let thread = thread::spawn({
            let (path, stop) = (path.to_path_buf(), stop.clone());
            move || record(&device, channel_index, &path, &stop, &ready)
        });
        // The sender is dropped when the thread fails before the first block
        match started.recv() {
            Ok(()) => Ok(Self { stop, thread }),
            Err(_) => Err(thread.join().ok().and_then(Result::err).unwrap_or_else(|| "no audio".into())),
        }
    }

    pub fn finish(self) -> Result<Dry, String> {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.join().unwrap_or_else(|_| Err("the recording failed".into()))
    }
}

fn record(
    device: &str,
    channel_index: usize,
    path: &Path,
    stop: &AtomicBool,
    ready: &Sender<()>,
) -> Result<Dry, String> {
    let (tx, rx) = channel();
    let (_stream, rate) = audio::open_stream(device, 0, Some(channel_index), tx)?;
    // An interface that disappears ends the recording, not the video
    let next = || match rx.recv_timeout(SILENCE_LIMIT) {
        Ok(Msg::Levels { samples, .. }) => Some((Instant::now(), samples)),
        _ => None,
    };
    let (mut last, mut block) = next().ok_or("no audio from the interface")?;
    let start = last - Duration::from_secs_f64(BLOCK_SECONDS);
    let mut writer = FlacWriter::create(path, rate as usize).map_err(|e| e.to_string())?;
    let _ = ready.send(());
    let mut samples = 0;
    loop {
        samples += block.len() as u64;
        writer.push(block.into_iter()).map_err(|e| e.to_string())?;
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let Some(following) = next() else { break };
        (last, block) = following;
    }
    writer.finish().map_err(|e| e.to_string())?;
    Ok(Dry { start, elapsed: (last - start).as_secs_f64(), samples, rate })
}

fn ffmpeg(args: &[&str]) -> Result<Vec<u8>, String> {
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"])
        .args(args)
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => "ffmpeg is not installed".to_string(),
            _ => format!("ffmpeg: {e}"),
        })?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    Err(format!("ffmpeg: {}", last_line(&output)))
}

/// What the page put into the sound of the video.
#[derive(Clone, Copy)]
pub struct Sound {
    pub mic: bool,
    pub guide: bool,
}

/// Writes `output` with the picture of `video`, the dry signal as the first
/// sound track and the microphone, if there was one, as the second. `began` and
/// `length` tell when the video started and for how many seconds it ran.
/// Returns how the two were lined up, for the log.
pub fn merge(
    video: &Path,
    flac: &Path,
    dry: &Dry,
    began: Instant,
    length: f64,
    sound: Sound,
    output: &Path,
) -> Result<String, String> {
    // How much of the dry signal lies before the video
    let estimate = (began - dry.start).as_secs_f64();
    let played = onsets(flac, 0)?;
    // The guide cannot be mistaken; a faint microphone only within what is likely
    let (lead, method) = [(sound.guide, 1, 1.5, "guide"), (sound.mic, 0, 0.3, "microphone")]
        .into_iter()
        .filter(|(used, ..)| *used)
        .find_map(|(_, channel, reach, name)| {
            let heard = onsets(video, channel).ok()?;
            Some((align(&played, &heard, estimate, reach)?, name))
        })
        .unwrap_or((estimate, "time only"));

    let mut filters = Vec::new();
    if let Some(rate) = true_rate(dry) {
        // The clock of the interface against the one the pictures follow
        filters.push(format!("asetrate={rate},aresample={}", dry.rate));
    }
    if lead >= 0.0 {
        filters.push(format!("atrim=start={lead:.4}:duration={length:.3},asetpts=PTS-STARTPTS"));
    } else {
        filters.push(format!("adelay={:.0},atrim=duration={length:.3}", -lead * 1000.0));
    }
    let (video, flac, output) = (video.to_string_lossy(), flac.to_string_lossy(), output.to_string_lossy());
    let filters = filters.join(",");
    let mut args = vec!["-i", &*video, "-i", &*flac, "-map", "0:v", "-map", "1:a"];
    if sound.mic {
        args.extend(["-map", "0:a"]);
    }
    args.extend(["-c:v", "copy", "-c:a:0", "pcm_s24le", "-filter:a:0", &filters]);
    args.extend(["-metadata:s:a:0", "handler_name=Dry", "-disposition:a:0", "default"]);
    if sound.mic {
        args.extend(["-c:a:1", "aac", "-b:a:1", "192k", "-filter:a:1", "pan=mono|c0=c0"]);
        args.extend(["-metadata:s:a:1", "handler_name=Microphone", "-disposition:a:1", "0"]);
    }
    args.push(&output);
    ffmpeg(&args)?;
    Ok(format!("aligned by {method}: {lead:.3} s (expected {estimate:.3} s)"))
}

/// The rate at which the interface really ran, if the difference adds up to
/// something one could notice.
fn true_rate(dry: &Dry) -> Option<u32> {
    const NOTICEABLE_SECONDS: f64 = 0.03;
    /// More than any clock is off: samples are missing
    const PLAUSIBLE: f64 = 0.001;
    let drift = dry.samples as f64 / dry.rate as f64 - dry.elapsed;
    if drift.abs() < NOTICEABLE_SECONDS || drift.abs() > dry.elapsed * PLAUSIBLE {
        return None;
    }
    Some((dry.samples as f64 / dry.elapsed).round() as u32)
}

const ENVELOPE_RATE: usize = 8000;
/// 2 ms
const HOP: usize = 16;
const HOP_SECONDS: f64 = HOP as f64 / ENVELOPE_RATE as f64;

/// How much louder it gets in each 2 ms of the first ten minutes: the attacks
/// of the notes, which survive effects and a room.
fn onsets(path: &Path, channel: usize) -> Result<Vec<f32>, String> {
    let rate = ENVELOPE_RATE.to_string();
    // Below 600 Hz a microphone mostly hears the computer
    let filter = format!("aresample=async=1:first_pts=0,pan=mono|c0=c{channel},highpass=f=600");
    let bytes = ffmpeg(&[
        "-t", "600", "-i", &path.to_string_lossy(),
        "-map", "0:a:0", "-af", &filter, "-ar", &rate, "-f", "f32le", "-",
    ])?;
    let samples: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    Ok(rises(&samples))
}

fn rises(samples: &[f32]) -> Vec<f32> {
    /// Steps over which the rise is taken
    const SPAN: usize = 5;
    let power: Vec<f32> = samples.chunks_exact(HOP).map(|c| c.iter().map(|s| s * s).sum::<f32>() / HOP as f32).collect();
    if power.len() <= SPAN {
        return Vec::new();
    }
    // Relative to the average, so that noise between notes does not count
    let floor = power.iter().sum::<f32>() / power.len() as f32 * 0.03 + 1e-12;
    let level: Vec<f32> = power.iter().map(|p| (p + floor).ln()).collect();
    level.windows(SPAN + 1).map(|w| (w[SPAN] - w[0]).max(0.0)).collect()
}

/// Seconds of `dry` before the start of `heard`, within `reach` of `estimate`.
/// `None` when the two do not clearly match, for example because the microphone
/// hears little of an instrument that is played over headphones.
fn align(dry: &[f32], heard: &[f32], estimate: f64, reach: f64) -> Option<f64> {
    const MIN_CORRELATION: f64 = 0.2;
    /// The best match has to stand out from those further than this away
    const PEAK_SECONDS: f64 = 0.05;
    const MIN_LEAD_OVER_OTHERS: f64 = 1.2;

    let center = (estimate / HOP_SECONDS).round() as i64;
    let reach = (reach / HOP_SECONDS) as i64;
    let scores: Vec<(i64, f64)> =
        (center - reach..=center + reach).map(|lag| (lag, correlation(dry, heard, lag))).collect();
    let &(lag, best) = scores.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
    let apart = (PEAK_SECONDS / HOP_SECONDS) as i64;
    let others = scores.iter().filter(|(l, _)| (l - lag).abs() > apart).map(|s| s.1).fold(0.0, f64::max);
    (best >= MIN_CORRELATION && best >= others * MIN_LEAD_OVER_OTHERS).then_some(lag as f64 * HOP_SECONDS)
}

/// Of `heard` with `dry` from `lag` steps on; 1 is identical.
fn correlation(dry: &[f32], heard: &[f32], lag: i64) -> f64 {
    let (dry, heard) = if lag >= 0 {
        (dry.get(lag as usize..).unwrap_or_default(), heard)
    } else {
        (dry, heard.get(-lag as usize..).unwrap_or_default())
    };
    let n = dry.len().min(heard.len());
    if n == 0 {
        return 0.0;
    }
    let (mut x, mut y, mut xx, mut yy, mut xy) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (&a, &b) in dry.iter().zip(heard) {
        let (a, b) = (a as f64, b as f64);
        x += a;
        y += b;
        xx += a * a;
        yy += b * b;
        xy += a * b;
    }
    let n = n as f64;
    let spread = ((xx - x * x / n) * (yy - y * y / n)).sqrt();
    if spread > 0.0 { (xy - x * y / n) / spread } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(seed: &mut u32) -> f32 {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (*seed >> 8) as f32 / (1 << 23) as f32 - 1.0
    }

    /// Plucked notes at uneven times; `gain` 0 leaves only the room.
    fn playing(seconds: usize, delay: f64, gain: f32, hiss: f32, tone: f32) -> Vec<f32> {
        let (mut seed, mut hiss_seed) = (7, tone as u32);
        let mut out = vec![0.0; seconds * ENVELOPE_RATE];
        let mut at = 0.3;
        while at < seconds as f64 {
            let from = ((at + delay) * ENVELOPE_RATE as f64) as usize;
            for (i, s) in out.iter_mut().skip(from).take(3000).enumerate() {
                let t = i as f32 / ENVELOPE_RATE as f32;
                *s += gain * (-t * 6.0).exp() * (t * tone * 6.283).sin();
            }
            at += 0.35 + noise(&mut seed) as f64 * 0.12;
        }
        out.iter_mut().for_each(|s| *s += hiss * noise(&mut hiss_seed));
        out
    }

    #[test]
    fn finds_the_offset_through_a_noisy_room() {
        let dry = rises(&playing(30, 1.23, 0.5, 0.0001, 220.0));
        let mic = rises(&playing(30, 0.0, 0.1, 0.01, 900.0));
        let lead = align(&dry, &mic, 1.0, 0.4).unwrap();
        assert!((lead - 1.23).abs() < 0.005, "{lead}");
        // The other way around: the dry signal starts late
        let lead = align(&mic, &dry, -1.0, 0.4).unwrap();
        assert!((lead + 1.23).abs() < 0.005, "{lead}");
    }

    #[test]
    fn does_not_guess_when_the_microphone_heard_nothing() {
        let dry = rises(&playing(30, 1.23, 0.5, 0.0001, 220.0));
        let mic = rises(&playing(30, 0.0, 0.0, 0.01, 900.0));
        assert_eq!(align(&dry, &mic, 1.0, 0.4), None);
        assert_eq!(align(&dry, &[], 1.0, 0.4), None);
    }

    #[test]
    fn only_a_plausible_drift_is_corrected() {
        let dry = |elapsed, samples| Dry { start: Instant::now(), elapsed, samples, rate: 48000 };
        assert_eq!(true_rate(&dry(60.0, 60 * 48000 + 480)), None);
        assert_eq!(true_rate(&dry(3600.0, 3600 * 48005)), Some(48005));
        assert_eq!(true_rate(&dry(3600.0, 3500 * 48000)), None);
    }
}
