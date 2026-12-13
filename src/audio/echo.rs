//! Short-lived, per-session waveform references. Never compare caption text:
//! two speakers may legitimately say the same words.
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const RATE: usize = 4000;
const HISTORY: usize = RATE * 3;

struct History {
    pcm: VecDeque<f32>,
    last: Instant,
    phase: usize,
    sum: f32,
    count: usize,
}
impl Default for History {
    fn default() -> Self {
        Self {
            pcm: VecDeque::with_capacity(HISTORY),
            last: Instant::now(),
            phase: 0,
            sum: 0.,
            count: 0,
        }
    }
}

#[derive(Clone, Default)]
pub struct Reference(Arc<Mutex<History>>);
impl Reference {
    // Called on the output callback. No allocation or waiting for the matcher.
    pub fn record(&self, samples: impl Iterator<Item = i16>, sample_rate: usize) {
        let Ok(mut h) = self.0.try_lock() else {
            return;
        };
        let now = Instant::now();
        if now.duration_since(h.last) > Duration::from_secs(3) {
            h.pcm.clear();
            h.phase = 0;
            h.sum = 0.;
            h.count = 0;
        }
        h.last = now;
        for sample in samples {
            h.sum += sample as f32;
            h.count += 1;
            h.phase += RATE;
            if h.phase >= sample_rate {
                let v = h.sum / h.count as f32;
                h.phase -= sample_rate;
                h.count = 0;
                h.sum = 0.;
                if h.pcm.len() == HISTORY {
                    h.pcm.pop_front();
                }
                h.pcm.push_back(v);
            }
        }
    }
    fn snapshot(&self, out: &mut Vec<f32>, limit: usize) {
        out.clear();
        if let Ok(h) = self.0.lock() {
            if h.last.elapsed() <= Duration::from_secs(3) {
                out.extend(
                    h.pcm
                        .iter()
                        .skip(h.pcm.len().saturating_sub(limit))
                        .copied(),
                );
            }
        }
    }
}

#[derive(Clone, Default)]
pub struct EchoReferences {
    pub virtual_output: Reference,
    pub system: Reference,
}

#[derive(Default)]
pub struct EchoFilter {
    history: Vec<f32>,
    hold: usize,
    last_match: Option<Instant>,
    pub suppressed: usize,
}
impl EchoFilter {
    // Compare a 16 kHz input packet to actual rendered samples at every possible
    // offset. Normalized correlation tolerates gain changes and reversed polarity.
    fn matches(
        &mut self,
        reference: &Reference,
        limit: usize,
        packet: &[f32],
        raw: &[i16],
    ) -> bool {
        if self.history.capacity() < limit {
            self.history.reserve(limit);
        }
        reference.snapshot(&mut self.history, limit);
        let n = packet.len();
        if self.history.len() < n {
            return false;
        }
        let power = packet.iter().map(|x| x * x).sum::<f32>();
        if power < 16. * n as f32 {
            return false;
        }
        // Demand a strong match to start. Once locked, tolerate short codec
        // distortions without mistaking an unrelated vowel for an echo.
        let correlation = if self.hold > 0 { 0.68 } else { 0.82 };
        let threshold = correlation * correlation * power;
        let mut energy = self.history[..n]
            .iter()
            .map(|&x| f64::from(x).powi(2))
            .sum::<f64>();
        for (i, window) in self.history.windows(n).enumerate() {
            if i > 0 {
                energy += f64::from(window[n - 1]).powi(2) - f64::from(self.history[i - 1]).powi(2);
            }
            if energy < 16. * n as f64 {
                continue;
            }
            // Sum independent lanes to avoid a long floating-point dependency chain.
            let mut sums = [0f32; 8];
            for (a, b) in window
                .as_chunks::<8>()
                .0
                .iter()
                .zip(packet.as_chunks::<8>().0)
            {
                for j in 0..8 {
                    sums[j] += a[j] * b[j];
                }
            }
            let dot = sums.iter().sum::<f32>();
            if dot * dot > threshold * energy as f32 {
                return true;
            }
            if dot * dot > 0.36 * power * energy as f32 {
                // Search the other 16 kHz phases near a plausible 4 kHz match.
                // Otherwise an odd-sample delay can hide even an exact copy.
                for offset in 1..4 {
                    let mut cross = 0.;
                    let mut a2 = 0.;
                    let mut b2 = 0.;
                    let mut next_cross = 0.;
                    let mut next_power = 0.;
                    for (j, group) in raw[offset..]
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .take(n - 1)
                        .enumerate()
                    {
                        let a = group.iter().map(|&v| v as f32).sum::<f32>() * 0.25;
                        let b = window[j];
                        cross += a * b;
                        a2 += a * a;
                        b2 += b * b;
                        next_cross += a * window[j + 1];
                        next_power += window[j + 1] * window[j + 1];
                    }
                    if cross * cross > correlation * correlation * a2 * b2
                        || next_cross * next_cross > 0.88 * 0.88 * a2 * next_power
                    {
                        return true;
                    }
                }
            }
        }
        false
    }

    pub fn filter(&mut self, refs: &EchoReferences, mic: bool, samples: &mut [i16]) {
        // The mic gate can suspend callbacks between utterances.
        if self
            .last_match
            .is_some_and(|t| t.elapsed() >= Duration::from_millis(100))
        {
            self.hold = 0;
        }
        for frame in samples.chunks_mut(640) {
            let mut block = [0f32; 160];
            let n = (frame.len() / 32) * 8;
            for (dest, s) in block.iter_mut().zip(frame.as_chunks::<4>().0) {
                *dest = s.iter().map(|&v| v as f32).sum::<f32>() * 0.25;
            }
            let packet = &block[..n];
            if n >= 80
                && (self.matches(&refs.virtual_output, HISTORY, packet, frame)
                    || (mic && self.matches(&refs.system, RATE / 2, packet, frame)))
            {
                self.last_match = Some(Instant::now());
                self.hold = 1600; // 100 ms for packet loss and reverberation.
            } else {
                // Keep the lower matching threshold during the echo tail, but
                // never blank unrelated speech just because an echo preceded it.
                self.hold = self.hold.saturating_sub(frame.len());
                continue;
            }
            // Preserve the audio clock so voice detection sees a pause.
            frame.fill(0);
            self.suppressed += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn signal(mut seed: u32, n: usize) -> Vec<i16> {
        (0..n)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 16) as i16 / 4
            })
            .collect()
    }
    #[test]
    fn delayed_virtual_return_is_removed_from_both_paths() {
        let refs = EchoReferences::default();
        let original = signal(1, 4800);
        refs.virtual_output
            .record(original.iter().flat_map(|&v| [v; 3]), 48000);
        for mic in [true, false] {
            let mut returned: Vec<_> = original[137..1417]
                .iter()
                .zip(signal(37, 1280))
                .map(|(&x, noise)| -x / 3 + noise / 80)
                .collect();
            let mut filter = EchoFilter::default();
            filter.filter(&refs, mic, &mut returned);
            assert!(returned.iter().all(|&v| v == 0));
            // The next speaker starts immediately without a gap.
            let other = signal(2, 640);
            let mut clean = other.clone();
            filter.filter(&refs, mic, &mut clean);
            assert_eq!(clean, other);
        }
    }

    #[test]
    fn pause_does_not_swallow_new_speech() {
        let mut filter = EchoFilter {
            hold: 1600,
            last_match: Some(Instant::now() - Duration::from_secs(1)),
            ..Default::default()
        };
        let mut speech = signal(12, 640);
        filter.filter(&EchoReferences::default(), true, &mut speech);
        assert_eq!(speech, signal(12, 640));
    }

    #[test]
    fn system_audio_only_suppresses_mic_bleed() {
        let refs = EchoReferences::default();
        let original = signal(127, 1280);
        refs.system.record(original.iter().copied(), 16000);
        let mut returned = original.clone();
        let mut filter = EchoFilter::default();
        filter.filter(&refs, false, &mut returned);
        assert_eq!(original, returned);
        filter.filter(&refs, true, &mut returned);
        assert_eq!(returned, vec![0; 1280]);
    }
}
