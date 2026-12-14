/// Shared PCM conversion and resampling utilities.
///
/// Converts interleaved multi-channel audio (`f32` or `i16`) into mono `i16`
/// and resamples between sample rates using linear interpolation.
pub fn f32_interleaved_to_mono_i16(data: &[f32], channels: usize) -> Vec<i16> {
    if channels == 0 || data.is_empty() {
        return Vec::new();
    }
    let mut pcm = Vec::with_capacity(data.len() / channels);
    for frame in data.chunks_exact(channels) {
        let sum: f32 = frame.iter().copied().sum();
        let mono = (sum / channels as f32).clamp(-1.0, 1.0);
        pcm.push((mono * i16::MAX as f32) as i16);
    }
    pcm
}

pub fn i16_interleaved_to_mono_i16(data: &[i16], channels: usize) -> Vec<i16> {
    if channels == 0 || data.is_empty() {
        return Vec::new();
    }
    if channels == 1 {
        return data.to_vec();
    }
    let mut pcm = Vec::with_capacity(data.len() / channels);
    for frame in data.chunks_exact(channels) {
        let sum: i32 = frame.iter().map(|&s| s as i32).sum();
        pcm.push((sum / channels as i32) as i16);
    }
    pcm
}

pub fn i32_interleaved_to_mono_i16(data: &[i32], channels: usize) -> Vec<i16> {
    if channels == 0 || data.is_empty() {
        return Vec::new();
    }
    let mut pcm = Vec::with_capacity(data.len() / channels);
    for frame in data.chunks_exact(channels) {
        let sum: i64 = frame.iter().map(|&s| (s >> 16) as i64).sum();
        pcm.push((sum / channels as i64).clamp(i16::MIN as i64, i16::MAX as i64) as i16);
    }
    pcm
}

/// Computes RMS amplitude of mono `i16` PCM samples (0.0 .. 32768.0).
#[cfg(test)]
pub fn rms_i16(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples
        .iter()
        .map(|&s| {
            let v = s as f64;
            v * v
        })
        .sum();
    (sum_sq / samples.len() as f64).sqrt() as f32
}

/// Integrate the input over each output sample interval. Keep fractional
/// intervals across callbacks so 44.1 kHz devices do not drift.
pub struct CaptureResampler {
    source: u64,
    target: u64,
    filled: u64,
    sum: i64,
}
impl CaptureResampler {
    pub fn new(source: u32, target: u32) -> Self {
        Self {
            source: source.max(1) as u64,
            target: target as u64,
            filled: 0,
            sum: 0,
        }
    }
    pub fn process(&mut self, input: &[i16]) -> Vec<i16> {
        let mut out =
            Vec::with_capacity((input.len() as u64 * self.target / self.source) as usize + 1);
        for &sample in input {
            let mut left = self.target;
            while left > 0 {
                let weight = left.min(self.source - self.filled);
                self.sum += sample as i64 * weight as i64;
                self.filled += weight;
                left -= weight;
                if self.filled == self.source {
                    out.push((self.sum / self.source as i64) as i16);
                    self.filled = 0;
                    self.sum = 0;
                }
            }
        }
        out
    }
}
#[test]
fn quiet_audio_survives_irregular_callbacks() {
    let mut converter = CaptureResampler::new(44100, 16000);
    let samples = vec![35; 44100];
    let out: Vec<_> = samples
        .chunks(256)
        .flat_map(|x| converter.process(x))
        .collect();
    assert_eq!(out, vec![35; 16000]);
    assert_eq!(
        CaptureResampler::new(48000, 16000).process(&[0, 300, 0]),
        vec![100]
    );
}

/// Linear-interpolation resampler for mono `i16` PCM audio.
pub fn resample_mono_i16(input: &[i16], source_rate: u32, target_rate: u32) -> Vec<i16> {
    if input.is_empty() || source_rate == 0 || target_rate == 0 {
        return Vec::new();
    }
    if source_rate == target_rate {
        return input.to_vec();
    }

    // Count frames exactly. Repeated floating-point additions can add an
    // extra sample per packet at 44.1 kHz, shifting every subsequent packet.
    let source = u64::from(source_rate);
    let target = u64::from(target_rate);
    let out_len = (input.len() as u64 * target).div_ceil(source) as usize;
    let mut output = Vec::with_capacity(out_len);
    for frame in 0..out_len {
        let pos = frame as u64 * source;
        let idx = (pos / target) as usize;
        let frac = (pos % target) as f64 / target as f64;
        let s0 = input[idx] as f64;
        let s1 = input[(idx + 1).min(input.len() - 1)] as f64;
        output.push((s0 + (s1 - s0) * frac).round() as i16);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_f32_to_mono_i16() {
        let stereo = [0.5_f32, -0.5, 1.0, 1.0, -1.0, -1.0];
        let mono = f32_interleaved_to_mono_i16(&stereo, 2);
        assert_eq!(mono, vec![0, i16::MAX, -i16::MAX]);
    }

    #[test]
    fn exact_packet_duration_at_44100() {
        for size in [240, 2400, 36000, 96000] {
            let converted = resample_mono_i16(&vec![42; size], 24000, 44100);
            assert_eq!(converted.len(), size * 441 / 240);
        }
    }

    #[test]
    fn test_resample_identity_and_downsample() {
        let input: Vec<i16> = (0..480).map(|i| ((i * 50) % 10000) as i16).collect();
        assert_eq!(resample_mono_i16(&input, 16000, 16000), input);

        let down = resample_mono_i16(&input, 48000, 16000);
        assert_eq!(down.len(), 160);

        let up = resample_mono_i16(&down, 16000, 48000);
        assert!((475..=485).contains(&up.len()));
    }

    #[test]
    fn test_rms_i16_silence_vs_signal() {
        assert_eq!(rms_i16(&[0, 0, 0, 0]), 0.0);
        assert!((rms_i16(&[1000, -1000, 1000, -1000]) - 1000.0).abs() < 0.01);
    }
}
