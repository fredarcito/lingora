//! Streaming windowed-sinc resampling. Keep fractional position across device blocks.
const RATE: usize = 16_000;
const TAPS: usize = 64;
const PHASES: usize = 160;
pub(super) const BYTES: usize = 3_200;

pub(super) struct Encoder {
    step: usize,
    offset: usize,
    history: Vec<f32>,
    filters: Vec<[f32; TAPS]>,
    packet: Vec<u8>,
}

impl Encoder {
    pub fn new(rate: u32) -> Self {
        use std::f64::consts::PI;
        let cutoff = 0.91 * (RATE as f64 / rate as f64).min(1.);
        let filters = (0..PHASES)
            .map(|phase| {
                let mut taps = std::array::from_fn(|i| {
                    let x = i as f64 - (TAPS / 2 - 1) as f64 - phase as f64 / PHASES as f64;
                    let w = 0.5 + 0.5 * (2. * PI * x / TAPS as f64).cos();
                    (w * if x == 0. {
                        cutoff
                    } else {
                        (PI * cutoff * x).sin() / (PI * x)
                    }) as f32
                });
                let sum: f32 = taps.iter().sum();
                taps.iter_mut().for_each(|v| *v /= sum);
                taps
            })
            .collect();
        Self {
            step: rate as usize,
            offset: 0,
            history: vec![0.; TAPS - 1],
            filters,
            packet: Vec::with_capacity(BYTES),
        }
    }

    pub fn push(&mut self, block: &[f32]) -> Vec<Vec<u8>> {
        self.history.extend_from_slice(block);
        let mut packets = Vec::new();
        while self.offset / RATE + TAPS <= self.history.len() {
            let coeff = &self.filters[self.offset % RATE * PHASES / RATE];
            let value: f32 = self.history[self.offset / RATE..]
                .iter()
                .zip(coeff)
                .map(|(x, y)| x * y)
                .sum();
            self.packet.extend(((value * 32768.).round() as i16).to_le_bytes());
            if self.packet.len() == BYTES {
                packets.push(std::mem::replace(&mut self.packet, Vec::with_capacity(BYTES)));
            }
            self.offset += self.step;
        }
        let consumed = (self.offset / RATE).min(self.history.len());
        self.history.drain(..consumed);
        self.offset -= consumed * RATE;
        packets
    }

    pub fn tail(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.packet)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn device_blocks_keep_phase_and_duration() {
        for rate in [44100, 48000, 16000, 96000, 8000] {
            let signal: Vec<_> = (0..rate).map(|i| (i as f32 * 0.13).sin()).collect();
            let mut stream = Encoder::new(rate);
            let packets: Vec<_> = signal.chunks(4096).flat_map(|b| stream.push(b)).collect();
            assert_eq!(packets.len(), 10);
            assert_eq!(packets, Encoder::new(rate).push(&signal));
            assert!(stream.tail().is_empty());
        }
    }

    #[test]
    fn silence_and_clipping() {
        let mut stream = Encoder::new(48000);
        assert_eq!(stream.push(&vec![0.; 4800])[0], vec![0; BYTES]);
        assert_eq!(&stream.push(&vec![2.; 4800])[0][100..102], &i16::MAX.to_le_bytes());
    }
}
