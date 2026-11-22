use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    Device, DeviceDescription, DeviceType, FromSample, InterfaceType, SampleFormat, SizedSample,
    Stream, StreamConfig,
};
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

pub struct Endpoint {
    pub id: String,
    pub name: String,
    device: Device,
}

pub struct Devices {
    pub inputs: Vec<Endpoint>,
    pub outputs: Vec<Endpoint>,
    pub default_input: Option<String>,
}

impl Devices {
    pub fn scan() -> Result<Self, String> {
        let host = cpal::default_host();
        let default_input = host
            .default_input_device()
            .and_then(|device| device.id().ok())
            .map(|id| id.to_string());
        let inputs = host
            .input_devices()
            .map_err(|error| format!("Microphone list: {error}"))?;
        let outputs = host
            .output_devices()
            .map_err(|error| format!("Output list: {error}"))?;
        Ok(Self {
            inputs: describe(inputs),
            outputs: describe(outputs),
            default_input,
        })
    }
}

fn describe(devices: impl Iterator<Item = Device>) -> Vec<Endpoint> {
    let mut endpoints: Vec<_> = devices
        .filter_map(|device| {
            Some(Endpoint {
                id: device.id().ok()?.to_string(),
                name: endpoint_label(&device.description().ok()?),
                device,
            })
        })
        .collect();
    endpoints.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    endpoints
}

fn endpoint_label(description: &DeviceDescription) -> String {
    let label = match (description.device_type(), description.interface_type()) {
        (DeviceType::Speaker, _) => "Speakers".to_owned(),
        (DeviceType::Unknown, InterfaceType::Line) => "Line In/Out".to_owned(),
        (DeviceType::Unknown, InterfaceType::Spdif) => "Digital Audio".to_owned(),
        (DeviceType::Unknown, _) => return description.name().to_owned(),
        (device_type, _) => device_type.to_string(),
    };
    let driver = description
        .driver()
        .map(str::trim)
        .filter(|name| !name.is_empty());
    match driver {
        Some(driver) if !driver.eq_ignore_ascii_case(&label) => format!("{label} ({driver})"),
        _ => description.name().to_owned(),
    }
}

#[derive(Default)]
struct Controls {
    gain: AtomicU32,
    peak: AtomicU32,
    failure: Mutex<Option<String>>,
}

pub struct Monitor {
    _output: Stream,
    _input: Option<Stream>,
    controls: Arc<Controls>,
}

macro_rules! open_stream {
    ($format:expr, $builder:ident($($arg:expr),+)) => {
        match $format {
            SampleFormat::U8 => $builder::<u8>($($arg),+),
            SampleFormat::I16 => $builder::<i16>($($arg),+),
            SampleFormat::I24 => $builder::<cpal::I24>($($arg),+),
            SampleFormat::I32 => $builder::<i32>($($arg),+),
            SampleFormat::I64 => $builder::<i64>($($arg),+),
            SampleFormat::F32 => $builder::<f32>($($arg),+),
            SampleFormat::F64 => $builder::<f64>($($arg),+),
            format => return Err(format!("Unsupported device format: {format}")),
        }
    };
}

impl Monitor {
    pub fn start(
        input: &Endpoint,
        output: &Endpoint,
        volume: usize,
        muted: bool,
    ) -> Result<Self, String> {
        let input_config = input
            .device
            .default_input_config()
            .map_err(|error| format!("Microphone: {error}"))?;
        let output_config = output
            .device
            .default_output_config()
            .map_err(|error| format!("Output: {error}"))?;
        let source_rate = input_config.sample_rate() as usize;
        let output_rate = output_config.sample_rate() as usize;
        let (producer, consumer) = RingBuffer::new(source_rate / 5);
        let controls = Arc::new(Controls::default());

        let input_stream = open_stream!(
            input_config.sample_format(),
            capture(
                &input.device,
                input_config.config(),
                producer,
                controls.clone()
            )
        )
        .map_err(|error| format!("Microphone: {error}"))?;
        let output_stream = open_stream!(
            output_config.sample_format(),
            playback(
                &output.device,
                output_config.config(),
                Signal::Microphone(Resampler::new(consumer, source_rate, output_rate)),
                controls.clone()
            )
        )
        .map_err(|error| format!("Output: {error}"))?;

        input_stream
            .play()
            .map_err(|error| format!("Microphone: {error}"))?;
        let monitor = Self {
            _input: Some(input_stream),
            _output: output_stream,
            controls,
        };
        monitor.set_volume(volume, muted);
        monitor
            ._output
            .play()
            .map_err(|error| format!("Output: {error}"))?;
        Ok(monitor)
    }

    pub fn start_output_test(output: &Endpoint) -> Result<Self, String> {
        let config = output
            .device
            .default_output_config()
            .map_err(|error| format!("Output: {error}"))?;
        let controls = Arc::new(Controls::default());
        controls.gain.store(1.0_f32.to_bits(), Relaxed);
        let stream = open_stream!(
            config.sample_format(),
            playback(
                &output.device,
                config.config(),
                Signal::TestTone {
                    frame: 0,
                    rate: config.sample_rate()
                },
                controls.clone()
            )
        )
        .map_err(|error| format!("Output: {error}"))?;
        stream.play().map_err(|error| format!("Output: {error}"))?;
        Ok(Self {
            _input: None,
            _output: stream,
            controls,
        })
    }

    pub fn set_volume(&self, volume: usize, muted: bool) {
        let position = volume as f32 / 100.0;
        let gain = if muted { 0.0 } else { position };
        self.controls.gain.store(gain.to_bits(), Relaxed);
    }

    pub fn take_peak(&self) -> f32 {
        f32::from_bits(self.controls.peak.swap(0, Relaxed))
    }

    pub fn take_failure(&self) -> Option<String> {
        self.controls.failure.lock().ok()?.take()
    }
}

fn capture<T: SizedSample>(
    device: &Device,
    config: StreamConfig,
    mut producer: Producer<f32>,
    controls: Arc<Controls>,
) -> Result<Stream, cpal::Error>
where
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels);
    let error_state = controls.clone();
    device.build_input_stream(
        config,
        move |data: &[T], _| {
            let mut peak = 0.0_f32;
            for frame in data.chunks_exact(channels) {
                let sum = frame
                    .iter()
                    .map(|&sample| sample.to_sample::<f32>())
                    .sum::<f32>();
                let mono = (sum / channels as f32).clamp(-1.0, 1.0);
                let mono = if mono.is_finite() { mono } else { 0.0 };
                peak = peak.max(mono.abs());
                let _ = producer.push(mono);
            }
            controls.peak.fetch_max(peak.to_bits(), Relaxed);
        },
        move |error| report_failure(&error_state, "Microphone", error),
        None,
    )
}

fn playback<T: SizedSample + FromSample<f32>>(
    device: &Device,
    config: StreamConfig,
    mut signal: Signal,
    controls: Arc<Controls>,
) -> Result<Stream, cpal::Error> {
    let channels = usize::from(config.channels);
    let error_state = controls.clone();
    let mut gain = 0.0_f32;
    let fade_step = 1.0 / (config.sample_rate as f32 * 0.005);
    device.build_output_stream(
        config,
        move |data: &mut [T], _| {
            let target_gain = f32::from_bits(controls.gain.load(Relaxed));
            let step = signal.prepare(data.len() / channels);
            for frame in data.chunks_exact_mut(channels) {
                gain += (target_gain - gain).clamp(-fade_step, fade_step);
                let sample = T::from_sample(signal.next(step) * gain);
                let stereo_channels = frame.len().min(2);
                let (stereo, other) = frame.split_at_mut(stereo_channels);
                stereo.fill(sample);
                other.fill(T::EQUILIBRIUM);
            }
        },
        move |error| report_failure(&error_state, "Output", error),
        None,
    )
}

fn report_failure(controls: &Controls, device: &str, error: cpal::Error) {
    use cpal::ErrorKind::{DeviceChanged, RealtimeDenied, Xrun};

    if matches!(error.kind(), DeviceChanged | RealtimeDenied | Xrun) {
        return;
    }
    if let Ok(mut failure) = controls.failure.lock() {
        failure.get_or_insert_with(|| format!("{device}: {error}"));
    }
}

enum Signal {
    Microphone(Resampler),
    TestTone { frame: u32, rate: u32 },
}

impl Signal {
    fn prepare(&mut self, frames: usize) -> f64 {
        match self {
            Self::Microphone(resampler) => resampler.prepare(frames),
            Self::TestTone { .. } => 0.0,
        }
    }

    fn next(&mut self, step: f64) -> f32 {
        match self {
            Self::Microphone(resampler) => resampler.next(step),
            Self::TestTone { frame, rate } => {
                let seconds = *frame as f32 / *rate as f32;
                if seconds >= 0.32 {
                    return 0.0;
                }
                *frame += 1;
                let envelope = (seconds / 0.015).min((0.32 - seconds) / 0.025).min(1.0);
                envelope * 0.10 * (seconds * 520.0 * std::f32::consts::TAU).sin()
            }
        }
    }
}

struct Resampler {
    input: Consumer<f32>,
    nominal_step: f64,
    cushion: usize,
    phase: f64,
    left: f32,
    right: f32,
    primed: bool,
}

impl Resampler {
    fn new(input: Consumer<f32>, source_rate: usize, output_rate: usize) -> Self {
        Self {
            input,
            nominal_step: source_rate as f64 / output_rate as f64,
            cushion: source_rate * 15 / 1000,
            phase: 0.0,
            left: 0.0,
            right: 0.0,
            primed: false,
        }
    }

    fn prepare(&mut self, output_frames: usize) -> f64 {
        let block = (output_frames as f64 * self.nominal_step * 1.004).ceil() as usize + 2;
        let target = block.max(self.cushion);
        let available = self.input.slots();

        // Catch up after a stalled callback so the user does not hear an old backlog.
        if available > target + block + self.cushion {
            for _ in 0..(available - target) {
                let _ = self.input.pop();
            }
            self.primed = false;
        }
        if !self.primed && self.input.slots() >= target {
            self.left = self.input.pop().unwrap_or_default();
            self.right = self.input.pop().unwrap_or_default();
            self.phase = 0.0;
            self.primed = true;
        }

        // Capture and playback can have independent hardware clocks.
        let error = (self.input.slots() as f64 - target as f64) / target as f64;
        self.nominal_step * (1.0 + (error * 0.004).clamp(-0.004, 0.004))
    }

    fn next(&mut self, step: f64) -> f32 {
        if !self.primed {
            return 0.0;
        }
        let sample = self.left + (self.right - self.left) * self.phase as f32;
        self.phase += step;
        while self.phase >= 1.0 {
            self.phase -= 1.0;
            let Ok(next) = self.input.pop() else {
                self.primed = false;
                break;
            };
            self.left = self.right;
            self.right = next;
        }
        sample
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolates_when_sample_rates_differ() {
        let (mut producer, consumer) = RingBuffer::new(1000);
        let mut resampler = Resampler::new(consumer, 32_000, 48_000);
        for index in 0..482 {
            producer.push(index as f32 / 1000.0).unwrap();
        }
        let step = resampler.prepare(32);
        for index in 0..32 {
            let expected = index as f32 / 1500.0;
            assert!((resampler.next(step) - expected).abs() < 0.00005);
        }
    }

    #[test]
    fn recovers_from_an_underrun_without_replaying_the_backlog() {
        let (mut producer, consumer) = RingBuffer::new(200);
        let mut resampler = Resampler::new(consumer, 1000, 1000);
        let step = resampler.prepare(10);
        assert_eq!(resampler.next(step), 0.0);
        for _ in 0..100 {
            producer.push(0.25).unwrap();
        }
        for _ in 0..50 {
            producer.push(0.5).unwrap();
        }
        let step = resampler.prepare(10);
        assert_eq!(resampler.next(step), 0.5);
        for _ in 0..50 {
            resampler.next(step);
        }
        assert_eq!(resampler.next(step), 0.0);
    }
}
