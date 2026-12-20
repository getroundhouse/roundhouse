//! Hears the default microphone for a few seconds, and prints the device, its rate and how loud each second was, to
//! check the microphone by hand on a platform, since CI has no microphone.
//!
//! `cargo run -p sound --example hear -- [seconds]`, 5 unless given.

#![expect(clippy::unwrap_used, reason = "a tool run by hand, which stops at the first problem")]

use std::time::Duration;

use sound::{Microphone, microphone_permission};

/// What the dictation model hears at, as the app opens it.
const RATE: u32 = 16_000;

fn main() {
    let seconds: u32 = std::env::args().nth(1).map_or(5, |given| given.parse().unwrap());
    println!("permission: {:?}", microphone_permission());
    let (heard, hearing) = flume::unbounded();
    let (failed, failing) = flume::unbounded();
    let (_stop, closed) = flume::bounded(1);
    let microphone = match Microphone::open(
        RATE,
        sound::MicrophoneOptions::default(),
        &closed,
        move |buffer| {
            let _ = heard.send(buffer);
        },
        move |error| {
            let _ = failed.send(error);
        },
    ) {
        Ok(microphone) => microphone,
        Err(error) => return println!("couldn't open it: {error:?}"),
    };
    let device = microphone.device();
    println!("device: {:?}, {} Hz, {} channels", device.name, device.sample_rate, device.channels);
    for second in 1..=seconds {
        let mut level = Level::default();
        while level.samples < RATE as usize {
            match hearing.recv_timeout(Duration::from_secs(2)) {
                Ok(buffer) => level.add(&buffer),
                Err(_) => break,
            }
        }
        println!("second {second}: {level}");
        if let Ok(error) = failing.try_recv() {
            return println!("failed: {error:?}");
        }
    }
}

#[derive(Default)]
struct Level {
    buffers: usize,
    samples: usize,
    not_zero: usize,
    peak: f32,
    squares: f64,
}

impl Level {
    fn add(&mut self, buffer: &[f32]) {
        self.buffers += 1;
        self.samples += buffer.len();
        for &sample in buffer {
            self.not_zero += usize::from(sample != 0.0);
            self.peak = self.peak.max(sample.abs());
            self.squares += f64::from(sample) * f64::from(sample);
        }
    }
}

impl std::fmt::Display for Level {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        #[expect(clippy::cast_precision_loss, reason = "a second's samples, far under 2^52")]
        let rms = (self.squares / self.samples.max(1) as f64).sqrt();
        write!(
            f,
            "{} buffers, {} samples, {} not zero, peak {:.2e}, rms {rms:.2e}",
            self.buffers, self.samples, self.not_zero, self.peak
        )
    }
}
