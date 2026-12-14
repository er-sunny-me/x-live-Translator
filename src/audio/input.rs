use anyhow::Result;
use cpal::traits::{DeviceTrait, StreamTrait};

use tokio::sync::broadcast;

use super::resample::{f32_interleaved_to_mono_i16, i16_interleaved_to_mono_i16};

const GEMINI_INPUT_RATE: u32 = 16_000;
/// Captures microphone audio cleanly from the Windows default physical microphone
/// (or a user-selected device) and streams active 16 kHz mono `i16` PCM chunks to `tx`.
pub fn start_audio_input_with_device(
    tx: broadcast::Sender<Vec<i16>>,
    device_name: Option<&str>,
    threshold: u16,
    echo_protection: bool,
) -> Result<cpal::Stream> {
    let host = cpal::default_host();

    let device =
        match device_name.filter(|n| !n.trim().is_empty() && !n.eq_ignore_ascii_case("Default")) {
            Some(name) => {
                anyhow::ensure!(
                    !super::devices::is_virtual_audio_device(name),
                    "Select a physical microphone to avoid a feedback loop"
                );
                super::devices::find_device_by_name(name, true)?
            }
            None => super::devices::select_best_physical_input(&host)?,
        };

    if let Ok(name) = device.name() {
        crate::logger::log_line("AUDIO", &format!("Microphone: {}", name));
    }

    let config = device.default_input_config()?;
    let sample_rate = config.sample_rate().0;
    let channels = config.channels() as usize;
    let sample_format = config.sample_format();

    let mut gate = MicGate::new(threshold);
    let mut resampler = super::resample::CaptureResampler::new(sample_rate, GEMINI_INPUT_RATE);
    let stream = match sample_format {
        cpal::SampleFormat::F32 => device.build_input_stream(
            &config.into(),
            move |data: &[f32], _: &_| {
                let mono = f32_interleaved_to_mono_i16(data, channels);
                let resampled = resampler.process(&mono);
                gate.capture(
                    &resampled,
                    echo_protection && super::protecting_mic(),
                    |pcm| {
                        let _ = tx.send(pcm);
                    },
                );
            },
            |err| crate::logger::log_line("ERROR", &format!("Microphone stream: {}", err)),
            None,
        )?,
        cpal::SampleFormat::I16 => device.build_input_stream(
            &config.into(),
            move |data: &[i16], _: &_| {
                let mono = i16_interleaved_to_mono_i16(data, channels);
                let resampled = resampler.process(&mono);
                gate.capture(
                    &resampled,
                    echo_protection && super::protecting_mic(),
                    |pcm| {
                        let _ = tx.send(pcm);
                    },
                );
            },
            |err| crate::logger::log_line("ERROR", &format!("Microphone stream: {}", err)),
            None,
        )?,
        other => anyhow::bail!("Unsupported microphone sample format: {:?}", other),
    };

    stream.play()?;
    Ok(stream)
}

// Process fixed 20 ms frames regardless of the audio device callback size.
// Keep 240 ms before a trigger and 800 ms after it to preserve quiet words.
const FRAME: usize = 320;
const PRE_ROLL: usize = 12;
const TAIL: usize = 40;
struct MicGate {
    threshold: u16,
    frame: Vec<i16>,
    history: std::collections::VecDeque<Vec<i16>>,
    consecutive: usize,
    tail: usize,
}
impl MicGate {
    fn new(threshold: u16) -> Self {
        Self {
            threshold,
            frame: Vec::with_capacity(FRAME),
            history: std::collections::VecDeque::with_capacity(PRE_ROLL),
            consecutive: 0,
            tail: 0,
        }
    }
    fn capture(&mut self, samples: &[i16], blocked: bool, emit: impl FnMut(Vec<i16>)) {
        if blocked {
            // Do not put speaker audio into pre-roll, even with the noise filter off.
            self.frame.clear();
            self.history.clear();
            self.consecutive = 0;
            self.tail = 0;
            return;
        }
        self.feed(samples, emit);
    }

    fn feed(&mut self, mut samples: &[i16], mut emit: impl FnMut(Vec<i16>)) {
        while !samples.is_empty() {
            let count = (FRAME - self.frame.len()).min(samples.len());
            self.frame.extend_from_slice(&samples[..count]);
            samples = &samples[count..];
            if self.frame.len() != FRAME {
                continue;
            }
            let frame = std::mem::replace(&mut self.frame, Vec::with_capacity(FRAME));
            // Ignore DC offsets on analogue inputs.
            let mean = frame.iter().map(|&x| x as f64).sum::<f64>() / FRAME as f64;
            let level = frame
                .iter()
                .map(|&x| (x as f64 - mean).powi(2))
                .sum::<f64>()
                / FRAME as f64;
            let loud = level >= (self.threshold as f64).powi(2);
            if self.tail > 0 || self.threshold == 0 {
                if loud {
                    self.tail = TAIL;
                } else {
                    self.tail -= 1;
                }
                emit(frame);
                continue;
            }
            if self.history.len() == PRE_ROLL {
                self.history.pop_front();
            }
            self.history.push_back(frame);
            self.consecutive = if loud { self.consecutive + 1 } else { 0 };
            if self.consecutive >= 3 {
                self.consecutive = 0;
                self.tail = TAIL;
                for saved in self.history.drain(..) {
                    emit(saved);
                }
            }
        }
    }
}
#[test]
fn gate_rejects_idle_noise_and_clicks_then_keeps_quiet_onsets() {
    let mut gate = MicGate::new(80);
    let mut frames = Vec::new();
    let quiet = [-22, 22].repeat(FRAME / 2);
    let loud = [-500, 500].repeat(FRAME / 2);
    gate.feed(&vec![1000; FRAME * 50], |_| panic!("DC offset triggered"));
    gate.feed(&loud, |_| panic!("click triggered"));
    for _ in 0..20 {
        gate.feed(&quiet, |_| panic!("noise triggered"));
    }
    for chunk in loud.repeat(3).chunks(117) {
        gate.feed(chunk, |pcm| frames.push(pcm));
    }
    assert_eq!(frames.len(), PRE_ROLL);
    assert_eq!(frames[PRE_ROLL - 4], quiet);
    assert_eq!(frames[PRE_ROLL - 1], loud);
    gate.feed(&vec![0; FRAME * 60], |pcm| frames.push(pcm));
    assert_eq!(frames.len(), PRE_ROLL + TAIL);
}

#[test]
fn speaker_feedback_never_reenters_mic_even_with_gate_open() {
    let speech = [-800, 800].repeat(3 * FRAME / 2);
    let echo = [-5000, 5000].repeat(3 * FRAME / 2);
    for threshold in [0, 80] {
        let mut gate = MicGate::new(threshold);
        let mut sent = Vec::new();
        gate.capture(&speech, false, |frame| sent.extend(frame));
        assert_eq!(sent, speech);
        gate.capture(&[123; 70], false, |_| panic!("partial frame"));
        for _ in 0..40 {
            gate.capture(&echo, true, |_| panic!("speaker echo escaped"));
        }
        gate.capture(&speech, false, |frame| sent.extend(frame));
        assert_eq!(
            sent,
            speech.repeat(2),
            "intentional repetition must survive"
        );
    }
}
#[test]
fn echo_clears_pending_pre_roll() {
    let mut gate = MicGate::new(80);
    let frame = [-700, 700].repeat(FRAME / 2);
    gate.capture(&frame.repeat(2), false, |_| panic!());
    gate.capture(&frame, true, |_| panic!());
    gate.capture(&frame, false, |_| panic!("old onset still armed"));
}
