//! Reads per-channel levels, and the audio of one channel, from an input device.

use std::sync::mpsc::Sender;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};

/// How often levels are reported.
pub const BLOCK_SECONDS: f64 = 0.1;

pub enum Msg {
    /// RMS level of every channel over one block, in dBFS, and the unfiltered
    /// samples of the channel asked for
    Levels { source: usize, db: Vec<f64>, samples: Vec<f32> },
    /// The stream failed, usually because the device was unplugged or reconfigured
    Error { source: usize, text: String },
}

/// Anything below this is not an instrument. Switching a microphone or its
/// phantom power on makes the interface drift for ten seconds or more, and that
/// drift leaks into the neighbouring inputs; it is far below the 31 Hz of the
/// lowest string of a five-string bass.
pub const HIGHPASS_HZ: f64 = 30.0;

#[derive(Clone, Copy)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Biquad {
    fn highpass(rate: f64, freq: f64, q: f64) -> Self {
        let w = 2.0 * std::f64::consts::PI * freq / rate;
        let (sin, cos) = w.sin_cos();
        let alpha = sin / (2.0 * q);
        let a0 = 1.0 + alpha;
        let edge = (1.0 + cos) / 2.0 / a0;
        Self { b: [edge, -(1.0 + cos) / a0, edge], a: [-2.0 * cos / a0, (1.0 - alpha) / a0], z: [0.0; 2] }
    }

    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// Fourth-order Butterworth high-pass at `HIGHPASS_HZ`.
#[derive(Clone, Copy)]
pub struct Highpass([Biquad; 2]);

impl Highpass {
    pub fn new(rate: f64) -> Self {
        // The two Q values of a fourth-order Butterworth filter
        Self([Biquad::highpass(rate, HIGHPASS_HZ, 0.541_196_1), Biquad::highpass(rate, HIGHPASS_HZ, 1.306_563)])
    }

    pub fn run(&mut self, x: f64) -> f64 {
        let y = self.0[0].run(x);
        self.0[1].run(y)
    }
}

/// Accumulates interleaved samples and reports one level per channel per
/// block, measured above `HIGHPASS_HZ`.
pub struct Meter {
    source: usize,
    filters: Vec<Highpass>,
    sums: Vec<f64>,
    position: usize,
    frames: usize,
    block: usize,
    /// The channel whose samples are passed on
    keep: Option<usize>,
    kept: Vec<f32>,
    tx: Sender<Msg>,
}

impl Meter {
    /// `rate` is the sample rate, `block` the number of frames per report.
    pub fn new(source: usize, channels: usize, rate: f64, block: usize, tx: Sender<Msg>) -> Self {
        let filters = vec![Highpass::new(rate); channels];
        Self { source, filters, sums: vec![0.0; channels], position: 0, frames: 0, block, keep: None, kept: Vec::new(), tx }
    }

    /// Passes on the samples of one channel along with the levels.
    pub fn keeping(mut self, channel: Option<usize>) -> Self {
        self.keep = channel;
        self
    }

    pub fn push(&mut self, samples: impl Iterator<Item = f64>) {
        for sample in samples {
            if self.keep == Some(self.position) {
                self.kept.push(sample as f32);
            }
            let sample = self.filters[self.position].run(sample);
            self.sums[self.position] += sample * sample;
            self.position += 1;
            if self.position < self.sums.len() {
                continue;
            }
            self.position = 0;
            self.frames += 1;
            if self.frames == self.block {
                let n = self.block as f64;
                let db = self.sums.iter().map(|sum| 20.0 * (sum / n).sqrt().max(1e-9).log10()).collect();
                let samples = std::mem::replace(&mut self.kept, Vec::with_capacity(self.block));
                let _ = self.tx.send(Msg::Levels { source: self.source, db, samples });
                self.sums.fill(0.0);
                self.frames = 0;
            }
        }
    }
}

/// Available input devices as (name, channel count).
pub fn input_devices() -> Result<Vec<(String, u16)>, String> {
    let devices = cpal::default_host().input_devices().map_err(|e| e.to_string())?;
    Ok(devices
        .filter_map(|d| {
            let channels = d.default_input_config().ok()?.channels();
            Some((d.name().ok()?, channels))
        })
        .collect())
}

/// Exact name first; otherwise a case-insensitive substring, so a hand-edited
/// config does not need the full name.
fn find_device(name: &str) -> Result<cpal::Device, String> {
    let devices: Vec<cpal::Device> =
        cpal::default_host().input_devices().map_err(|e| e.to_string())?.collect();
    let needle = name.to_lowercase();
    let exact = devices.iter().position(|d| d.name().is_ok_and(|n| n == name));
    let partial = || devices.iter().position(|d| d.name().is_ok_and(|n| n.to_lowercase().contains(&needle)));
    let index = exact.or_else(partial).ok_or_else(|| format!("input device not found: {name}"))?;
    Ok(devices.into_iter().nth(index).expect("index comes from this list"))
}

fn build<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    mut meter: Meter,
    on_error: impl FnMut(cpal::StreamError) + Send + 'static,
) -> Result<cpal::Stream, cpal::BuildStreamError>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    device.build_input_stream(
        config,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            meter.push(data.iter().map(|&s| <f32 as FromSample<T>>::from_sample_(s) as f64))
        },
        on_error,
        None,
    )
}

/// Starts reporting the levels of all channels of `device` to `tx`, tagged with
/// `source`, and the samples of the channel `keep` (0-based). Keep the returned
/// stream alive; dropping it stops the capture. Also returns the sample rate.
pub fn open_stream(
    device: &str,
    source: usize,
    keep: Option<usize>,
    tx: Sender<Msg>,
) -> Result<(cpal::Stream, u32), String> {
    let device = find_device(device)?;
    let supported = device.default_input_config().map_err(|e| e.to_string())?;
    let channels = supported.channels() as usize;
    let sample_rate = supported.sample_rate().0;
    let rate = sample_rate as f64;
    let block = (rate * BLOCK_SECONDS) as usize;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();

    let error_tx = tx.clone();
    let on_error = move |e: cpal::StreamError| {
        let _ = error_tx.send(Msg::Error { source, text: e.to_string() });
    };
    let meter = Meter::new(source, channels, rate, block, tx).keeping(keep);

    let stream = match format {
        SampleFormat::I8 => build::<i8>(&device, &config, meter, on_error),
        SampleFormat::I16 => build::<i16>(&device, &config, meter, on_error),
        SampleFormat::I32 => build::<i32>(&device, &config, meter, on_error),
        SampleFormat::I64 => build::<i64>(&device, &config, meter, on_error),
        SampleFormat::U8 => build::<u8>(&device, &config, meter, on_error),
        SampleFormat::U16 => build::<u16>(&device, &config, meter, on_error),
        SampleFormat::U32 => build::<u32>(&device, &config, meter, on_error),
        SampleFormat::U64 => build::<u64>(&device, &config, meter, on_error),
        SampleFormat::F32 => build::<f32>(&device, &config, meter, on_error),
        SampleFormat::F64 => build::<f64>(&device, &config, meter, on_error),
        other => return Err(format!("unsupported sample format: {other}")),
    }
    .map_err(|e| e.to_string())?;

    stream.play().map_err(|e| e.to_string())?;
    Ok((stream, sample_rate))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver};

    fn levels(rx: &Receiver<Msg>) -> Vec<Vec<f64>> {
        rx.try_iter()
            .filter_map(|m| match m {
                Msg::Levels { db, .. } => Some(db),
                Msg::Error { .. } => None,
            })
            .collect()
    }

    fn tone(freq: f64, frame: usize) -> f64 {
        (2.0 * std::f64::consts::PI * freq * frame as f64 / 44100.0).sin()
    }

    /// Level of a full-scale sine after the meter has settled, relative to the
    /// -3.01 dB an unfiltered sine reads.
    fn response(freq: f64) -> f64 {
        let (tx, rx) = channel();
        let mut meter = Meter::new(0, 1, 44100.0, 44100, tx);
        meter.push((0..44100 * 4).map(|i| tone(freq, i)));
        levels(&rx).last().unwrap()[0] + 3.01
    }

    #[test]
    fn drift_below_the_instrument_range_is_ignored() {
        // Phantom power settling and switch thumps
        assert!(response(2.0) < -80.0);
        assert!(response(8.0) < -40.0);
        // Lowest string of a five-string bass, of a guitar, and mains hum
        assert!(response(30.9) > -3.5);
        assert!(response(50.0).abs() < 0.6);
        assert!(response(82.4).abs() < 0.1);
        // A step (plugging in, a DC offset) dies away instead of reading as sound
        let (tx, rx) = channel();
        let mut meter = Meter::new(0, 1, 44100.0, 4410, tx);
        meter.push(std::iter::repeat(0.5).take(44100));
        assert!(levels(&rx).last().unwrap()[0] < -100.0);
    }

    #[test]
    fn meter_reports_every_channel_separately() {
        let (tx, rx) = channel();
        let mut meter = Meter::new(0, 2, 44100.0, 4410, tx);
        // 1 kHz on both, left at full scale and right 20 dB lower
        meter.push((0..4410 * 4).map(|i| tone(1000.0, i / 2) * if i % 2 == 0 { 1.0 } else { 0.1 }));
        let got = levels(&rx);
        assert_eq!(got.len(), 2);
        for block in got {
            assert!((block[0] + 3.01).abs() < 0.1, "{block:?}");
            assert!((block[1] + 23.01).abs() < 0.1, "{block:?}");
        }
    }

    #[test]
    fn kept_samples_are_the_unfiltered_ones_of_one_channel() {
        let (tx, rx) = channel();
        let mut meter = Meter::new(0, 2, 44100.0, 3, tx).keeping(Some(1));
        meter.push([9.0, 0.5, 9.0, 0.25, 9.0, -0.5, 9.0, 0.125].into_iter());
        let Ok(Msg::Levels { samples, .. }) = rx.try_recv() else { panic!() };
        assert_eq!(samples, vec![0.5, 0.25, -0.5]);
    }

    #[test]
    fn meter_carries_partial_blocks_across_calls() {
        let (tx, rx) = channel();
        let mut meter = Meter::new(0, 2, 44100.0, 100, tx);
        // 75 frames plus half a frame, then the rest
        meter.push(std::iter::repeat(0.5).take(151));
        assert!(levels(&rx).is_empty());
        meter.push(std::iter::repeat(0.5).take(49));
        assert_eq!(levels(&rx).len(), 1);
    }

    #[test]
    fn silence_is_clamped() {
        let (tx, rx) = channel();
        let mut meter = Meter::new(0, 1, 44100.0, 10, tx);
        meter.push(std::iter::repeat(0.0).take(10));
        assert_eq!(levels(&rx), vec![vec![-180.0]]);
    }

    #[test]
    fn integer_samples_are_scaled_to_full_scale() {
        assert!((<f32 as FromSample<i16>>::from_sample_(i16::MAX) - 1.0).abs() < 0.001);
        assert!(<f32 as FromSample<u8>>::from_sample_(128u8).abs() < 0.01);
    }
}
