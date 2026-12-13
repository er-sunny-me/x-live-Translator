//! Remove the app's own rendered digital signal from the Windows mix.
//! Only the per-session playback and loopback workers share this buffer.
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub struct Monitor(Arc<Mutex<History>>);

#[derive(Default)]
struct History {
    rate: u32,
    pcm: VecDeque<i16>,
    written: u64,
}

#[derive(Default)]
pub struct Alignment {
    snapshot: Vec<i16>,
    next: Option<(u64, f64)>,
}

fn powers(reference: &[i16], mix: &[i16]) -> (f64, f64, f64) {
    let (mut xx, mut xy, mut yy) = (0., 0., 0.);
    for (&x, &y) in reference.iter().zip(mix) {
        let (x, y) = (x as f64, y as f64);
        xx += x * x;
        xy += x * y;
        yy += y * y;
    }
    (xx, xy, yy)
}
fn subtract(reference: &[i16], mix: &mut [i16], gain: f64) {
    for (y, &x) in mix.iter_mut().zip(reference) {
        *y = (*y as f64 - gain * x as f64).round() as i16;
    }
}

impl Monitor {
    pub fn configure(&self, rate: u32) {
        *self.0.lock().unwrap() = History {
            rate,
            pcm: VecDeque::with_capacity(rate as usize / 4),
            written: 0,
        };
    }
    pub fn record(&self, audio: impl Iterator<Item = i16>) {
        let Ok(mut state) = self.0.try_lock() else {
            return;
        };
        let History { rate, pcm, written } = &mut *state;
        let limit = *rate as usize / 4;
        if limit == 0 {
            return;
        }
        for sample in audio {
            if pcm.len() == limit {
                pcm.pop_front();
            }
            pcm.push_back(sample);
            *written += 1;
        }
    }
    pub fn remove(&self, mix: &mut [i16], rate: u32, alignment: &mut Alignment) {
        let n = mix.len();
        if n < 64 {
            return;
        }
        let snapshot = &mut alignment.snapshot;
        if snapshot.capacity() < rate as usize / 4 {
            snapshot.reserve(rate as usize / 4);
        }
        let base = {
            let Ok(state) = self.0.lock() else {
                return;
            };
            if state.rate != rate || state.pcm.len() < n {
                return;
            }
            snapshot.clear();
            snapshot.extend(state.pcm.iter().copied());
            state.written - state.pcm.len() as u64
        };
        // Once synchronized, follow the sample positions across callbacks instead
        // of searching each packet independently. Reuse the measured playback
        // gain so a second speaker cannot be mistaken for a volume change.
        if let Some((position, gain)) = alignment.next.take() {
            if let Some(index) = position.checked_sub(base).map(|v| v as usize) {
                if let Some(reference) = snapshot.get(index..index + n) {
                    let (xx, xy, yy) = powers(reference, mix);
                    if xx == 0. || (xy > 0. && xy * xy > 0.06 * xx * yy && xy > 0.5 * gain * xx) {
                        let gain = if xx > 0. && xy * xy > 0.998 * xx * yy {
                            xy / xx
                        } else {
                            gain
                        };
                        alignment.next = Some((position + n as u64, gain));
                        subtract(reference, mix, gain);
                        return;
                    }
                }
            }
        }
        // Search all sample offsets on a sparse subset, then verify the
        // winning match using every sample before subtracting anything.
        let mut best = 0.;
        let mut offset = 0;
        let stride = (n / 64).max(1);
        for (i, window) in snapshot.windows(n).enumerate() {
            let mut xx = 0f64;
            let mut xy = 0f64;
            for j in (0..n).step_by(stride) {
                let x = window[j] as f64;
                xx += x * x;
                xy += x * (mix[j] as f64);
            }
            if xx > 0. && xy > 0. && xy * xy > best * xx {
                best = xy * xy / xx;
                offset = i;
            }
        }
        if best == 0. {
            return;
        }
        let reference = &snapshot[offset..offset + n];
        let (xx, xy, yy) = powers(reference, mix);
        // Leave unrelated call audio alone. A near-perfect match is only
        // local playback plus device rounding and can be silenced completely.
        if xy * xy < 0.36 * xx * yy || xy <= 0. {
            return;
        }
        let gain = (xy / xx).min(1.0);
        alignment.next = Some((base + (offset + n) as u64, gain));
        if xy * xy > 0.999 * xx * yy {
            mix.fill(0);
            return;
        }
        subtract(reference, mix, gain);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn noise(mut seed: u32, n: usize) -> Vec<i16> {
        (0..n)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 16) as i16 / 4
            })
            .collect()
    }
    #[test]
    fn loopback_preserves_another_speaker_during_playback() {
        let m = Monitor::default();
        m.configure(48000);
        let local = noise(51, 12000);
        m.record(local.iter().copied());
        let mut scratch = Alignment::default();
        let clip = &local[7453..7933];
        let mut solo = clip.to_vec();
        m.remove(&mut solo, 48000, &mut scratch);
        assert_eq!(solo, vec![0; 480]);
        let friend = noise(17, 480);
        let mut mix: Vec<i16> = clip.iter().zip(&friend).map(|(a, b)| a + b).collect();
        m.remove(&mut mix, 48000, &mut scratch);
        let residual: f64 = mix
            .iter()
            .zip(&friend)
            .map(|(a, b)| (*a as f64 - *b as f64).powi(2))
            .sum();
        let power: f64 = friend.iter().map(|v| (*v as f64).powi(2)).sum();
        assert!(residual < power * 0.02);
        let mut solo = friend.clone();
        m.remove(&mut solo, 48000, &mut scratch);
        assert_eq!(solo, friend);
    }
}
