//! Decides whether a level is "someone playing" or background noise, and picks
//! the input channel the instrument is plugged into.

use std::collections::VecDeque;

/// Noise never counts as sound below this level, however quiet the input is.
pub const MIN_SOUND_DB: f64 = -65.0;
/// Without a measured signal level, a steady level above this is assumed to be
/// playing rather than noise.
pub const DEFAULT_CEILING_DB: f64 = -40.0;
/// A channel must get this much louder while playing to be a setup candidate.
pub const MIN_GAIN_DB: f64 = 15.0;

/// Blocks looked at when deciding whether a level is steady (3 s).
const WINDOW: usize = 30;
const STEADY_SPREAD_DB: f64 = 4.0;
const FALL_DB_PER_BLOCK: f64 = 0.5;
const RISE_RATE: f64 = 0.005;

/// Tracks the noise floor so the threshold follows pickup, gain and hum changes.
///
/// The floor falls quickly, creeps up slowly while the level stays near it, and
/// jumps up when a louder level turns out to be steady: hum is steady, playing
/// is not. Loud steady levels are never treated as noise, so dense strumming
/// keeps counting.
pub struct Detector {
    margin: f64,
    ceiling: f64,
    floor: Option<f64>,
    window: VecDeque<f64>,
}

impl Detector {
    /// `initial_floor` and `signal` come from the setup wizard when available.
    pub fn new(margin: f64, initial_floor: Option<f64>, signal: Option<f64>) -> Self {
        let ceiling = match (initial_floor, signal) {
            (Some(floor), Some(signal)) if signal > floor => floor + (signal - floor) / 2.0,
            _ => DEFAULT_CEILING_DB,
        };
        Self { margin, ceiling, floor: initial_floor, window: VecDeque::with_capacity(WINDOW) }
    }

    /// Feeds one block level; returns whether it counts as sound.
    pub fn feed(&mut self, db: f64) -> bool {
        let db = db.max(-120.0);
        if self.window.len() == WINDOW {
            self.window.pop_front();
        }
        self.window.push_back(db);

        let floor = match self.floor {
            None => db.min(self.ceiling),
            Some(floor) if db < floor => (floor - FALL_DB_PER_BLOCK).max(db),
            Some(floor) if db < floor + self.margin => floor + RISE_RATE * (db - floor),
            Some(floor) => self.steady_noise_level().unwrap_or(floor),
        };
        self.floor = Some(floor);
        db > self.threshold()
    }

    pub fn floor(&self) -> Option<f64> {
        self.floor
    }

    pub fn threshold(&self) -> f64 {
        (self.floor.unwrap_or(self.ceiling) + self.margin).max(MIN_SOUND_DB)
    }

    fn steady_noise_level(&self) -> Option<f64> {
        if self.window.len() < WINDOW {
            return None;
        }
        let levels: Vec<f64> = self.window.iter().copied().collect();
        let spread = percentile(&levels, 90.0)? - percentile(&levels, 10.0)?;
        let median = percentile(&levels, 50.0)?;
        (spread < STEADY_SPREAD_DB && median < self.ceiling).then_some(median)
    }
}

pub fn percentile(values: &[f64], p: f64) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let index = ((sorted.len() - 1) as f64 * p / 100.0).round() as usize;
    Some(sorted[index])
}

/// What the setup wizard measured on one input channel.
#[derive(Clone, Debug, PartialEq)]
pub struct ChannelStats {
    pub device: String,
    /// 1-based
    pub channel: usize,
    /// Level while the user stayed quiet
    pub quiet_db: f64,
    /// Peak-ish level while the user played
    pub play_db: f64,
    /// Typical level of the blocks that clearly contained playing
    pub signal_db: f64,
}

impl ChannelStats {
    pub fn measure(device: &str, channel: usize, quiet: &[f64], play: &[f64], margin: f64) -> Option<Self> {
        let quiet_db = percentile(quiet, 90.0)?;
        let play_db = percentile(play, 90.0)?;
        let loud: Vec<f64> = play.iter().copied().filter(|db| *db > quiet_db + margin).collect();
        let signal_db = percentile(&loud, 50.0).unwrap_or(play_db);
        Some(Self { device: device.to_string(), channel, quiet_db, play_db, signal_db })
    }

    pub fn gain(&self) -> f64 {
        self.play_db - self.quiet_db
    }
}

/// Channels that reacted to the playing, strongest reaction first.
pub fn candidates(mut stats: Vec<ChannelStats>) -> Vec<ChannelStats> {
    stats.retain(|s| s.gain() >= MIN_GAIN_DB && s.play_db > MIN_SOUND_DB);
    stats.sort_by(|a, b| b.gain().total_cmp(&a.gain()));
    stats
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic wobble in [-1, 1] so tests need no random numbers.
    fn wobble(i: usize) -> f64 {
        ((i * 7919) % 200) as f64 / 100.0 - 1.0
    }

    fn feed(det: &mut Detector, seconds: f64, level: impl Fn(usize) -> f64) -> f64 {
        let blocks = (seconds * 10.0) as usize;
        let active = (0..blocks).filter(|&i| det.feed(level(i))).count();
        active as f64 / 10.0
    }

    /// A note every second: sharp attack, then a 15 dB/s decay.
    fn plucked(i: usize) -> f64 {
        -20.0 - (i % 10) as f64 * 1.5
    }

    #[test]
    fn idle_noise_is_never_sound() {
        let mut det = Detector::new(12.0, None, None);
        assert_eq!(feed(&mut det, 60.0, |i| -77.0 + 3.0 * wobble(i)), 0.0);
    }

    #[test]
    fn plucked_notes_are_sound() {
        let mut det = Detector::new(12.0, None, None);
        feed(&mut det, 5.0, |i| -77.0 + wobble(i));
        assert!(feed(&mut det, 60.0, plucked) > 59.0);
    }

    #[test]
    fn dense_strumming_keeps_counting() {
        let mut det = Detector::new(12.0, None, None);
        feed(&mut det, 5.0, |i| -77.0 + wobble(i));
        // Steady, but far too loud to be noise
        assert!(feed(&mut det, 120.0, |i| -25.0 + 1.5 * wobble(i)) > 119.0);
    }

    #[test]
    fn louder_hum_stops_counting_within_seconds() {
        let mut det = Detector::new(12.0, None, None);
        feed(&mut det, 10.0, |i| -77.0 + wobble(i));
        // Switching to a single coil: hum jumps by almost 20 dB and stays there
        let counted = feed(&mut det, 60.0, |i| -58.0 + wobble(i));
        assert!(counted < 4.0, "hum counted as sound for {counted} s");
        // ...and playing is still detected on top of it
        assert!(feed(&mut det, 30.0, plucked) > 29.0);
    }

    #[test]
    fn floor_follows_noise_back_down() {
        let mut det = Detector::new(12.0, None, None);
        feed(&mut det, 30.0, |i| -58.0 + wobble(i));
        feed(&mut det, 10.0, |i| -80.0 + wobble(i));
        assert!(det.floor().unwrap() < -78.0);
    }

    #[test]
    fn dropout_does_not_make_noise_count() {
        let mut det = Detector::new(12.0, None, None);
        feed(&mut det, 10.0, |i| -77.0 + wobble(i));
        det.feed(-180.0);
        assert_eq!(feed(&mut det, 10.0, |i| -77.0 + wobble(i)), 0.0);
    }

    #[test]
    fn quiet_setup_still_counts_steady_playing() {
        // Low input gain: playing sits around -50 dB, below the default ceiling
        let mut det = Detector::new(12.0, Some(-85.0), Some(-50.0));
        assert!(feed(&mut det, 60.0, |i| -50.0 + 1.5 * wobble(i)) > 59.0);
        // Without the measured signal level the same input would be taken for hum
        let mut naive = Detector::new(12.0, Some(-85.0), None);
        assert!(feed(&mut naive, 60.0, |i| -50.0 + 1.5 * wobble(i)) < 5.0);
    }

    #[test]
    fn very_quiet_input_needs_a_real_signal() {
        let mut det = Detector::new(12.0, None, None);
        feed(&mut det, 5.0, |_| -97.0);
        // 20 dB above the floor, but still far too quiet to be an instrument
        assert_eq!(feed(&mut det, 5.0, |i| -77.0 + 6.0 * wobble(i)), 0.0);
    }

    fn stats(device: &str, channel: usize, quiet: f64, play: f64) -> ChannelStats {
        let quiet_levels: Vec<f64> = (0..30).map(|i| quiet + wobble(i)).collect();
        let play_levels: Vec<f64> = (0..60).map(|i| if i % 3 == 0 { play } else { play - 10.0 }).collect();
        ChannelStats::measure(device, channel, &quiet_levels, &play_levels, 12.0).unwrap()
    }

    #[test]
    fn picks_the_channel_that_reacted() {
        let found = candidates(vec![
            stats("Interface", 1, -97.0, -96.0), // empty mic input
            stats("Interface", 2, -77.0, -22.0), // the guitar
            stats("Webcam", 1, -60.0, -52.0),    // room mic hears a little
        ]);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].device.as_str(), found[0].channel), ("Interface", 2));
        assert!(found[0].signal_db > -35.0 && found[0].signal_db <= -22.0);
    }

    #[test]
    fn ranks_several_candidates_by_reaction() {
        let found = candidates(vec![
            stats("Loopback", 1, -70.0, -40.0),
            stats("Interface", 2, -77.0, -22.0),
        ]);
        assert_eq!(found.iter().map(|s| s.device.as_str()).collect::<Vec<_>>(), ["Interface", "Loopback"]);
    }

    #[test]
    fn nothing_found_when_nobody_played() {
        assert!(candidates(vec![stats("Interface", 2, -77.0, -76.0)]).is_empty());
    }

    #[test]
    fn percentile_bounds() {
        assert_eq!(percentile(&[], 50.0), None);
        assert_eq!(percentile(&[3.0, 1.0, 2.0], 0.0), Some(1.0));
        assert_eq!(percentile(&[3.0, 1.0, 2.0], 50.0), Some(2.0));
        assert_eq!(percentile(&[3.0, 1.0, 2.0], 100.0), Some(3.0));
    }
}
