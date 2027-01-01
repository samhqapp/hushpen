//! How loud the speech in a recording is, and the gain that brings a quiet voice to a normal
//! loudness. A built-in microphone can record a voice 25 dB below a normal one, which is hard
//! to hear when it plays back.

/// The speech level a quiet recording is raised to, in dBFS. Read speech from a close
/// microphone lies between -26 and -18.
const TARGET_DB: f32 = -22.0;
/// The most a recording is raised. Voices recorded at -50 dBFS come to -22 with 28 dB.
const MAX_GAIN_DB: f32 = 36.0;
/// Frames this far below the loudest ones are pauses.
const SPEECH_RANGE_DB: f32 = 20.0;
/// The loudest frames of speech stand at least this far above the quietest. Steady noise does
/// not, and is never raised.
const LEAST_CONTRAST_DB: f32 = 10.0;
/// Below this a raised sample passes unchanged; above it a soft knee bends it toward full
/// scale, so a loud word is rounded instead of cut flat.
const KNEE: f32 = 0.8;

/// Keeps a raised sample inside -1.0 to 1.0.
pub(crate) fn soft_knee(raised: f32) -> f32 {
    let size = raised.abs();
    if size <= KNEE {
        raised
    } else {
        raised.signum() * (KNEE + (1.0 - KNEE) * ((size - KNEE) / (1.0 - KNEE)).tanh())
    }
}

fn db(power: f32) -> f32 {
    10.0 * (power + 1e-12).log10()
}

/// The level of the speech in mono `samples` in dBFS, without its pauses. `None` when nothing
/// in them stands out like speech.
pub fn speech_level(samples: &[f32], rate: u32) -> Option<f32> {
    let frame = (rate as usize * 30 / 1000).max(1);
    let mut powers: Vec<f32> = samples
        .chunks_exact(frame)
        .map(|frame| frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32)
        .collect();
    powers.sort_by(f32::total_cmp);
    let at = |percent: usize| powers.get(powers.len() * percent / 100).copied();
    let (quiet, loud) = (db(at(10)?), db(at(95)?));
    if loud - quiet < LEAST_CONTRAST_DB {
        return None;
    }
    let speech = &powers[powers.partition_point(|&power| db(power) < loud - SPEECH_RANGE_DB)..];
    Some(db(speech.iter().sum::<f32>() / speech.len() as f32))
}

/// What to multiply a recording by so its speech plays at a normal loudness. 1.0 for speech
/// that is loud enough and for a recording without speech.
pub fn quiet_gain(samples: &[f32], rate: u32) -> f32 {
    speech_level(samples, rate).map_or(1.0, |level| {
        10f32.powf((TARGET_DB - level).clamp(0.0, MAX_GAIN_DB) / 20.0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Half a second of a tone, half a second of faint noise, and so on.
    fn speech(amplitude: f32) -> Vec<f32> {
        (0..16_000 * 4)
            .map(|n| {
                let size = if n / 8_000 % 2 == 0 { amplitude } else { 1e-4 };
                size * (n as f32 * 0.1).sin()
            })
            .collect()
    }

    #[test]
    fn quiet_speech_comes_to_the_target_and_normal_speech_is_not_touched() {
        let quiet = speech(0.005);
        let level = speech_level(&quiet, 16_000).unwrap();
        assert!((level + 49.0).abs() < 1.0, "{level}");
        let gain = quiet_gain(&quiet, 16_000);
        let raised: Vec<f32> = quiet.iter().map(|s| soft_knee(s * gain)).collect();
        let level = speech_level(&raised, 16_000).unwrap();
        assert!((level - TARGET_DB).abs() < 0.5, "{level}");
        assert_eq!(quiet_gain(&speech(0.2), 16_000), 1.0);
    }

    #[test]
    fn a_recording_without_speech_is_never_raised() {
        let hum: Vec<f32> = (0..32_000)
            .map(|n| 0.001 * (n as f32 * 0.1).sin())
            .collect();
        for samples in [&hum[..], &[0.0; 16_000], &[]] {
            assert_eq!(quiet_gain(samples, 16_000), 1.0);
        }
    }

    #[test]
    fn the_knee_never_leaves_full_scale() {
        assert_eq!(soft_knee(0.5), 0.5);
        assert!(soft_knee(30.0) <= 1.0 && soft_knee(-30.0) >= -1.0);
    }
}
