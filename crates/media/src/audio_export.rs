use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum AudioExportError {
    #[error("离线配音回执与本次讲师、分段或输出文件不一致")]
    ReceiptGuardFailed,
    #[error("音频不是完整、可解码且非静音的 PCM16 WAV")]
    InvalidAudioSignal,
    #[error("请先输入完整讲稿")]
    EmptyScript,
}

/// Engine output only. Neither this report nor the encoded audio is an IPC input.
#[derive(Debug, Deserialize)]
pub struct EngineAudioReport {
    pub status: String,
    pub units: usize,
    pub speaker_id: String,
    pub wav_sha256: String,
    pub mp3_sha256: String,
    pub seconds: f64,
    pub human_naturalness_acceptance_claimed: bool,
    pub network_socket_connections: String,
    pub downloads: u64,
}

pub struct AudioExportInput<'a> {
    pub report: &'a EngineAudioReport,
    pub wav: &'a [u8],
    pub mp3: &'a [u8],
    pub full_script: &'a str,
    pub speaker_id: &'a str,
    pub unit_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioExportReceipt {
    pub audio_sha256: String,
    pub mp3_sha256: String,
    pub duration_ms: u64,
    pub script_chars: usize,
    pub script_sha256: String,
    pub unit_count: usize,
}

#[derive(Debug)]
pub struct Pcm16<'a> {
    pub data: &'a [u8],
    pub rate: u32,
    pub channels: u16,
    pub frames: u64,
}

impl Pcm16<'_> {
    pub fn duration_ms(&self) -> u64 {
        self.frames * 1000 / u64::from(self.rate)
    }
}

/// Strict RIFF chunk traversal. Do not search for "data" in arbitrary metadata,
/// trust a declared byte rate, or include trailing LIST chunks in the signal.
pub fn decode_pcm16(bytes: &[u8]) -> Result<Pcm16<'_>, AudioExportError> {
    use AudioExportError::InvalidAudioSignal as Invalid;
    let u32_at = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let u16_at = |b: &[u8]| u16::from_le_bytes([b[0], b[1]]);
    if bytes.len() < 44
        || &bytes[..4] != b"RIFF"
        || &bytes[8..12] != b"WAVE"
        || u32_at(&bytes[4..]) as usize != bytes.len() - 8
    {
        return Err(Invalid);
    }
    let mut rest = &bytes[12..];
    let mut format = None;
    let mut data = None;
    while !rest.is_empty() {
        let header = rest.get(..8).ok_or(Invalid)?;
        let n = u32_at(&header[4..]) as usize;
        rest = &rest[8..];
        let chunk = rest.get(..n).ok_or(Invalid)?;
        match &header[..4] {
            b"fmt " => {
                if format.is_some()
                    || !matches!(n, 16 | 18)
                    || u16_at(chunk) != 1
                    || u16_at(&chunk[14..]) != 16
                    || (n == 18 && u16_at(&chunk[16..]) != 0)
                {
                    return Err(Invalid);
                }
                let channels = u16_at(&chunk[2..]);
                let rate = u32_at(&chunk[4..]);
                if !(1..=2).contains(&channels)
                    || !(8000..=192000).contains(&rate)
                    || u16_at(&chunk[12..]) != channels * 2
                    || u32_at(&chunk[8..]) != rate * u32::from(channels) * 2
                {
                    return Err(Invalid);
                }
                format = Some((rate, channels));
            }
            b"data" if format.is_some() && data.is_none() => data = Some(chunk),
            b"data" => return Err(Invalid),
            _ => {}
        }
        rest = rest.get(n + n % 2..).ok_or(Invalid)?;
    }
    let (rate, channels) = format.ok_or(Invalid)?;
    let data = data.ok_or(Invalid)?;
    let width = usize::from(channels) * 2;
    let frames = (data.len() / width) as u64;
    if !data.len().is_multiple_of(width) || frames < u64::from(rate) / 20 {
        return Err(Invalid);
    }
    let mut max = [i16::MIN; 2];
    let mut min = [i16::MAX; 2];
    let mut active = [0_u64; 2];
    for (index, sample) in data.chunks_exact(2).enumerate() {
        let c = index % usize::from(channels);
        let value = i16::from_le_bytes([sample[0], sample[1]]);
        min[c] = min[c].min(value);
        max[c] = max[c].max(value);
        if value.unsigned_abs() >= 328 {
            active[c] += 1;
        }
    }
    if !(0..usize::from(channels)).any(|c| {
        i32::from(max[c]) - i32::from(min[c]) >= 328 && active[c] >= u64::from(rate) / 1000
    }) {
        return Err(Invalid);
    }
    Ok(Pcm16 {
        data,
        rate,
        channels,
        frames,
    })
}

/// Reassemble same-rate mono preview segments without copying a RIFF header into PCM.
pub fn mono_wave(rate: u32, samples: &[u8]) -> Result<Vec<u8>, AudioExportError> {
    use AudioExportError::InvalidAudioSignal as Invalid;
    let len = u32::try_from(samples.len()).map_err(|_| Invalid)?;
    let mut wav = Vec::with_capacity(samples.len() + 44);
    wav.extend(b"RIFF");
    wav.extend(len.checked_add(36).ok_or(Invalid)?.to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend(rate.to_le_bytes());
    wav.extend(rate.checked_mul(2).ok_or(Invalid)?.to_le_bytes());
    wav.extend(b"\x02\0\x10\0data");
    wav.extend(len.to_le_bytes());
    wav.extend(samples);
    decode_pcm16(&wav)?;
    Ok(wav)
}

// Defense in depth in addition to the pinned CLI's ffmpeg -xerror decode:
// the 48 kHz Layer III stream must contain contiguous complete frames and
// cover the WAV duration (including the encoder's delay and metadata frame).
fn matches_mp3(mut bytes: &[u8], wav_frames: u64) -> bool {
    if bytes.starts_with(b"ID3") {
        let Some(size) = bytes.get(6..10) else {
            return false;
        };
        if size.iter().any(|&n| n >= 128) {
            return false;
        }
        let n = size.iter().fold(0usize, |v, &n| v * 128 + n as usize);
        let Some(audio) = bytes.get(10 + n..) else {
            return false;
        };
        bytes = audio;
    }
    let kbps: [usize; 16] = [
        0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0,
    ];
    let mut frames = 0u64;
    while bytes.len() >= 4 {
        if bytes[0] != 0xff || bytes[1] & 0xfe != 0xfa || bytes[2] & 0x0c != 0x04 {
            return false;
        }
        let bitrate = kbps[usize::from(bytes[2] >> 4)];
        if bitrate == 0 {
            return false;
        }
        let length = 3 * bitrate + usize::from((bytes[2] >> 1) & 1);
        let Some(tail) = bytes.get(length..) else {
            return false;
        };
        frames += 1152;
        bytes = tail;
    }
    bytes.is_empty() && (wav_frames..=wav_frames + 4 * 1152).contains(&frames)
}

/// Called only after the managed guard has checked the exact script, weights,
/// references, unit WAVs and alignments. The exporter itself decodes the MP3.
pub fn verify_standalone_audio(
    input: &AudioExportInput<'_>,
) -> Result<AudioExportReceipt, AudioExportError> {
    if input.full_script.trim().is_empty() {
        return Err(AudioExportError::EmptyScript);
    }
    let pcm = decode_pcm16(input.wav)?;
    let report = input.report;
    let digest = |b: &[u8]| hex::encode(Sha256::digest(b));
    let audio_sha256 = digest(input.wav);
    let mp3_sha256 = digest(input.mp3);
    if report.status != "AUDIO_QC_PASSED"
        || report.units != input.unit_count
        || input.unit_count == 0
        || input.speaker_id.is_empty()
        || report.speaker_id != input.speaker_id
        || report.wav_sha256 != audio_sha256
        || !matches_mp3(input.mp3, pcm.frames)
        || report.mp3_sha256 != mp3_sha256
        || report.human_naturalness_acceptance_claimed
        || report.downloads != 0
        || report.network_socket_connections != "blocked"
        || pcm.rate != 48_000
        || pcm.channels != 1
        || !report.seconds.is_finite()
        || (report.seconds * f64::from(pcm.rate) - pcm.frames as f64).abs() > 0.5
    {
        return Err(AudioExportError::ReceiptGuardFailed);
    }
    Ok(AudioExportReceipt {
        audio_sha256,
        mp3_sha256,
        duration_ms: pcm.duration_ms(),
        script_chars: input.full_script.chars().count(),
        script_sha256: digest(input.full_script.as_bytes()),
        unit_count: input.unit_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_decoder_rejects_truncation_silence_dc_and_bad_rates() {
        let pcm = [0, 8, 0, 248].repeat(4000);
        let wav = mono_wave(8000, &pcm).unwrap();
        assert_eq!(decode_pcm16(&wav).unwrap().duration_ms(), 1000);
        assert!(decode_pcm16(b"RIFF$\0\0\0").is_err());
        assert!(mono_wave(8000, &vec![0; 16000]).is_err());
        assert!(mono_wave(8000, &[0, 8].repeat(8000)).is_err());
        assert!(mono_wave(8000, &[0, 8, 0, 248]).is_err());
        for i in [0, 4, 8, 12, 16, 20, 22, 24, 28, 32, 34, 36, 40] {
            let mut bad = wav.clone();
            bad[i] ^= 1;
            assert!(decode_pcm16(&bad).is_err(), "bad header at {i}");
        }
        assert!(decode_pcm16(&wav[..wav.len() - 1]).is_err());
    }

    #[test]
    fn metadata_is_not_pcm_even_if_it_contains_the_word_data() {
        let valid = mono_wave(8000, &[0, 8, 0, 248].repeat(4000)).unwrap();
        let mut extra = valid[..36].to_vec();
        extra.extend(b"LIST\x05\0\0\0data!\0");
        extra.extend(&valid[36..]);
        let len = (extra.len() - 8) as u32;
        extra[4..8].copy_from_slice(&len.to_le_bytes());
        assert_eq!(decode_pcm16(&extra).unwrap().duration_ms(), 1000);
        extra[58..].fill(0);
        assert!(decode_pcm16(&extra).is_err());
        assert!(!matches_mp3(b"ID3", 48000));
        assert!(!matches_mp3(b"arbitrary bytes", 48000));
    }
}
