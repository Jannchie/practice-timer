//! Merges per-block sound/no-sound decisions into practice segments.

/// A segment needs at least this much actual sound, otherwise it was a bump.
pub const MIN_ACTIVE_SECONDS: f64 = 1.0;

pub struct Segmenter {
    gap: f64,
    min_len: f64,
    min_active: f64,
    start: Option<f64>,
    /// When sound was last heard
    last: f64,
    active: f64,
}

impl Segmenter {
    pub fn new(gap: f64, min_len: f64, min_active: f64) -> Self {
        Self { gap, min_len, min_active, start: None, last: 0.0, active: 0.0 }
    }

    /// Feeds one block. Returns (start, end) when a valid segment ends on it.
    pub fn feed(&mut self, t: f64, dt: f64, is_active: bool) -> Option<(f64, f64)> {
        if is_active {
            if self.start.is_none() {
                self.start = Some(t);
                self.active = 0.0;
            }
            self.last = t + dt;
            self.active += dt;
            return None;
        }
        if self.start.is_some() && t - self.last >= self.gap {
            return self.close();
        }
        None
    }

    /// Whether sound has been heard, even if the segment is not valid yet.
    pub fn is_open(&self) -> bool {
        self.start.is_some()
    }

    pub fn last_active(&self) -> f64 {
        self.last
    }

    /// The segment in progress, or `None` while it is not valid yet.
    pub fn current(&self) -> Option<(f64, f64)> {
        let start = self.start?;
        if self.last - start < self.min_len || self.active < self.min_active {
            return None;
        }
        Some((start, self.last))
    }

    pub fn close(&mut self) -> Option<(f64, f64)> {
        let seg = self.current();
        self.start = None;
        self.active = 0.0;
        seg
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f64 = 0.1;

    fn seg() -> Segmenter {
        Segmenter::new(20.0, 5.0, 1.0)
    }

    /// pattern: [(seconds, sound)]; returns every segment that ended.
    fn run(seg: &mut Segmenter, t0: f64, pattern: &[(f64, bool)]) -> Vec<(f64, f64)> {
        let mut out = Vec::new();
        let mut i = 0u32;
        for &(seconds, active) in pattern {
            for _ in 0..(seconds / DT).round() as u32 {
                out.extend(seg.feed(t0 + i as f64 * DT, DT, active));
                i += 1;
            }
        }
        out
    }

    fn total(segs: &[(f64, f64)]) -> f64 {
        segs.iter().map(|(s, e)| e - s).sum()
    }

    #[test]
    fn continuous_playing_is_one_segment() {
        let out = run(&mut seg(), 1000.0, &[(60.0, true), (25.0, false)]);
        assert_eq!(out.len(), 1);
        assert!((total(&out) - 60.0).abs() < 0.05);
    }

    #[test]
    fn short_pause_stays_in_same_segment() {
        let out = run(&mut seg(), 1000.0, &[(30.0, true), (15.0, false), (30.0, true), (25.0, false)]);
        assert_eq!(out.len(), 1);
        assert!((total(&out) - 75.0).abs() < 0.05);
    }

    #[test]
    fn long_pause_splits_and_is_not_counted() {
        let out = run(&mut seg(), 1000.0, &[(30.0, true), (40.0, false), (30.0, true), (25.0, false)]);
        assert_eq!(out.len(), 2);
        assert!((total(&out) - 60.0).abs() < 0.05);
    }

    #[test]
    fn single_bump_is_dropped() {
        let out = run(&mut seg(), 1000.0, &[(0.3, true), (30.0, false)]);
        assert!(out.is_empty());
    }

    #[test]
    fn two_bumps_far_apart_are_dropped() {
        // Spans 5 seconds, but contains less than a second of actual sound
        let out = run(&mut seg(), 1000.0, &[(0.2, true), (10.0, false), (0.2, true), (30.0, false)]);
        assert!(out.is_empty());
    }

    #[test]
    fn current_and_close() {
        let mut s = seg();
        run(&mut s, 1000.0, &[(2.0, true)]);
        assert!(s.current().is_none());
        run(&mut s, 1002.0, &[(8.0, true)]);
        let (a, b) = s.current().unwrap();
        assert!((b - a - 10.0).abs() < 0.05);
        let (a, b) = s.close().unwrap();
        assert!((b - a - 10.0).abs() < 0.05);
        assert!(s.current().is_none());
    }
}
