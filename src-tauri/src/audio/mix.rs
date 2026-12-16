//! Independent output mixes for Gemini Listen and Speak. The original and
//! translated voice meet on the output clock, downstream of recognition.
use std::collections::VecDeque;
use std::sync::{
    atomic::{AtomicU32, Ordering},
    Mutex,
};

#[derive(Clone, Copy, serde::Deserialize)]
pub(crate) struct Mix {
    pub original: f32,
    pub duck: bool,
    pub normalize: bool,
}

impl Mix {
    // One atomic update per slider change, read once per output buffer.
    fn pack(self) -> u32 {
        (self.original.clamp(0., 1.) * 100.).round() as u32 | ((self.duck as u32) << 8) | ((self.normalize as u32) << 9)
    }
}

pub(crate) struct Monitor {
    rate: u32,
    mix: AtomicU32,
    pub(super) frames: Mutex<VecDeque<[f32; 2]>>,
}

impl Monitor {
    pub fn new(rate: u32, mix: Mix) -> Self {
        Self {
            rate,
            mix: AtomicU32::new(mix.pack()),
            frames: Mutex::new(VecDeque::with_capacity((rate / 10) as usize)),
        }
    }

    pub fn set(&self, mix: Mix) {
        let bits = mix.pack();
        self.mix.store(bits, Ordering::Relaxed);
        if bits & 255 == 0 {
            self.frames.lock().unwrap_or_else(|e| e.into_inner()).clear();
        }
    }

    pub(super) fn settings(&self) -> Mix {
        let bits = self.mix.load(Ordering::Relaxed);
        Mix {
            original: (bits & 255) as f32 / 100.,
            duck: bits & 256 != 0,
            normalize: bits & 512 != 0,
        }
    }

    /// Runs on the tap delivery thread. Carry the phase between chunks even
    /// when the output and the tap use different clocks (e.g. 44.1 and 48 kHz).
    pub fn feed(&self, stereo: &[f32], input_rate: u32, phase: &mut u64) {
        self.resample::<2>(stereo, input_rate, phase);
    }

    /// Copy mono to both virtual mic channels without touching the Gemini input.
    pub fn feed_mic(&self, mono: &[f32], input_rate: u32, phase: &mut u64) {
        self.resample::<1>(mono, input_rate, phase);
    }

    fn resample<const CHANNELS: usize>(&self, samples: &[f32], input_rate: u32, phase: &mut u64) {
        let mut queue = self.frames.lock().unwrap_or_else(|e| e.into_inner());
        let cap = (self.rate / 10).max(1) as usize;
        let rate = self.rate as u64;
        if self.settings().original == 0. {
            *phase = 0;
            return;
        }
        let count = samples.len() / CHANNELS;
        if count == 0 || input_rate == 0 || rate == 0 {
            return;
        }
        while *phase < count as u64 * rate {
            let i = (*phase / rate) as usize;
            let fraction = (*phase % rate) as f32 / rate as f32;
            let j = (i + 1).min(count - 1);
            let sample = |channel: usize| {
                let channel = channel % CHANNELS;
                let a = samples[CHANNELS * i + channel];
                a + (samples[CHANNELS * j + channel] - a) * fraction
            };
            if queue.len() >= cap {
                queue.pop_front();
            }
            queue.push_back([sample(0), sample(1)]);
            *phase += input_rate as u64;
        }
        *phase -= count as u64 * rate;
    }
}

/// Follows the voice that actually leaves the device, not packet arrival or
/// input speech. A hold keeps the original steady between words.
pub(super) struct Envelope {
    power: f32,
    gain: f32,
    original: f32,
    hold: u32,
    rate: f32,
}

impl Envelope {
    pub fn new(rate: u32) -> Self {
        Self {
            power: 0.,
            gain: 1.,
            original: 0.,
            hold: 0,
            rate: rate as f32,
        }
    }

    pub fn render(&mut self, input: [f32; 2], voice: f32, volume: f32, mix: Mix) -> [f32; 2] {
        // Track 40 ms RMS. Limit quiet speech lift to 12 dB and avoid
        // amplifying background noise during silence.
        self.power += (voice * voice - self.power) / (0.04 * self.rate);
        let rms = self.power.max(0.).sqrt();
        let desired = if mix.normalize && rms > 0.008 {
            (0.13 / rms).clamp(0.5, 4.)
        } else {
            1.
        };
        let response = if desired < self.gain { 0.012 } else { 0.16 };
        self.gain += (desired - self.gain) / (response * self.rate);
        let translated = voice * volume * if mix.normalize { self.gain } else { 1. };
        if translated.abs() > 0.008 {
            self.hold = (0.22 * self.rate) as u32;
        } else {
            self.hold = self.hold.saturating_sub(1);
        }
        let ducking = mix.duck && volume > 0. && self.hold > 0;
        let target = if ducking { mix.original.min(0.05) } else { mix.original };
        let ramp = if target < self.original { 0.012 } else { 0.09 };
        self.original += (target - self.original) / (ramp * self.rate);
        if mix.original == 0. {
            self.original = 0.;
        }
        input.map(|sample| {
            let sum = sample * self.original + translated;
            // Soft knee at high peaks only. Never wrap on integer outputs.
            if sum.abs() <= 0.9 {
                sum
            } else {
                let excess = sum.abs() - 0.9;
                sum.signum() * (0.9 + 0.1 * excess / (0.1 + excess))
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MIX: Mix = Mix {
        original: 0.2,
        duck: true,
        normalize: false,
    };

    #[test]
    fn ducks_only_on_audible_voice_then_recovers() {
        let mut env = Envelope::new(48000);
        let mut play = |voice, volume, mix| {
            let mut result = [0.; 2];
            for _ in 0..48000 {
                result = env.render([1., -1.], voice, volume, mix);
            }
            result
        };
        let near = |a: f32, b: f32| assert!((a - b).abs() < 0.001, "{a} vs {b}");
        near(play(0., 1., MIX)[0], 0.2);
        let both = play(0.1, 1., MIX);
        near(both[0], 0.15);
        near(both[1], 0.05);
        near(play(0., 1., MIX)[0], 0.2);
        near(play(0.1, 0., MIX)[0], 0.2);
        near(play(0.1, 1., Mix { duck: false, ..MIX })[0], 0.3);
        near(play(0.1, 1., Mix { original: 0., ..MIX })[0], 0.1);
    }

    #[test]
    fn normalizes_quiet_voice_and_limits_peaks() {
        let mut env = Envelope::new(48000);
        let mix = Mix { normalize: true, ..MIX };
        for _ in 0..48000 {
            env.render([0.; 2], 0.04, 1., mix);
        }
        assert!((env.render([0.; 2], 0.04, 1., mix)[0] - 0.13).abs() < 0.01);
        assert!(env.render([1.; 2], 1., 2., mix)[0] <= 1.);
        assert_eq!(env.render([0.; 2], 1., 0., mix), [0.; 2]);
    }

    #[test]
    fn mic_mute_discards_pending_audio_and_preserves_recognition_input() {
        let settings = Mix { original: 0.15, ..MIX };
        let monitor = Monitor::new(48000, settings);
        let mut phase = 0;
        let input = vec![0.4; 800];
        monitor.feed_mic(&input, 16000, &mut phase);
        {
            let queue = monitor.frames.lock().unwrap();
            assert_eq!(queue.len(), 2400);
            assert!(queue.iter().all(|frame| *frame == [0.4; 2]));
        }
        monitor.set(Mix {
            original: 0.,
            ..settings
        });
        monitor.feed_mic(&input, 16000, &mut phase);
        monitor.set(settings);
        assert!(monitor.frames.lock().unwrap().is_empty());
        assert_eq!(input, vec![0.4; 800]);
        monitor.feed_mic(&[0.2; 800], 16000, &mut phase);
        assert_eq!(monitor.frames.lock().unwrap()[0], [0.2; 2]);
    }

    #[test]
    fn stereo_monitor_has_bounded_latency_and_preserves_phase() {
        let monitor = Monitor::new(48000, MIX);
        let mut phase = 0;
        for _ in 0..441 {
            monitor.feed(&[0.25, -0.5], 44100, &mut phase);
        }
        assert_eq!(phase, 0);
        assert_eq!(monitor.frames.lock().unwrap().len(), 480);
        for _ in 0..20 {
            monitor.feed(&[0.25, -0.5].repeat(441), 44100, &mut phase);
        }
        let queue = monitor.frames.lock().unwrap();
        assert_eq!(queue.len(), 4800);
        assert_eq!(queue[0], [0.25, -0.5]);
    }
}
