//! Genuine timeline and peak envelope of a finished, locally authorized MP4.
use crate::native_render::ReviewPoint;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    path::Path,
    process::{Command, Stdio},
};
pub const MAX_INLINE: u64 = 96 * 1024 * 1024;
pub const CHUNK: usize = 512 * 1024;
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Cue {
    pub scene_id: String,
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
}
pub fn timeline(
    srt: &str,
    order: &[String],
    points: &BTreeMap<String, Vec<ReviewPoint>>,
    duration: u64,
) -> Result<Vec<Cue>, String> {
    let start = order
        .iter()
        .map(|id| {
            points
                .get(id)
                .and_then(|v| v.first())
                .map(|p| p.time_ms)
                .ok_or("缺少成片语段时间")
        })
        .collect::<Result<Vec<_>, _>>()?;
    if start.first() != Some(&0)
        || start.windows(2).any(|w| w[1] <= w[0])
        || start.last().is_none_or(|x| *x >= duration)
    {
        return Err("成片语段顺序无效".into());
    }
    let mut out = vec![];
    let mut seen = BTreeSet::new();
    let mut last = 0;
    let normalized = srt.replace("\r\n", "\n");
    for (i, block) in normalized.trim().split("\n\n").enumerate() {
        let mut lines = block.lines();
        if lines.next().and_then(|s| s.parse::<usize>().ok()) != Some(i + 1) {
            return Err("字幕序号无效".into());
        }
        let (a, b) = lines
            .next()
            .and_then(|s| s.split_once(" --> "))
            .ok_or("字幕时间缺失")?;
        let a = crate::qc::parse_srt_time(a).ok_or("字幕起点无效")?;
        let b = crate::qc::parse_srt_time(b).ok_or("字幕终点无效")?;
        let index = start.partition_point(|&x| x <= a).saturating_sub(1);
        let stop = start.get(index + 1).copied().unwrap_or(duration);
        let text = lines.collect::<Vec<_>>().join("\n");
        if a < last || b <= a || b > stop || text.trim().is_empty() {
            return Err("字幕超出对应语段".into());
        }
        seen.insert(index);
        out.push(Cue {
            scene_id: order[index].clone(),
            start_ms: a,
            end_ms: b,
            text,
        });
        last = b;
    }
    if seen.len() != order.len() {
        return Err("字幕未覆盖所选全部语段".into());
    }
    Ok(out)
}
/// Stream signed PCM16 samples from a real decoder. Store at most 720 bins, never a file-size PCM buffer.
pub fn peaks(ffmpeg: &Path, movie: &Path, duration_ms: u64) -> Result<Vec<f32>, String> {
    if duration_ms == 0 || duration_ms > 14_400_000 {
        return Err("样片时长超出内嵌上限".into());
    }
    let mut cmd = Command::new(ffmpeg);
    crate::hide_window(&mut cmd);
    let mut child = cmd
        .args(["-nostdin", "-hide_banner", "-v", "error", "-xerror", "-i"])
        .arg(movie)
        .args([
            "-map",
            "0:a:0",
            "-vn",
            "-ac",
            "1",
            "-ar",
            "8000",
            "-f",
            "s16le",
            "-c:a",
            "pcm_s16le",
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "无法解码样片波形")?;
    let result = (|| {
        let mut rd = child.stdout.take().ok_or("波形管道不可用")?;
        let expected = duration_ms * 8;
        let mut high = vec![0u16; 720.min(((duration_ms + 39) / 40) as usize).max(1)];
        let n = high.len();
        let mut buf = [0u8; 16384];
        let mut carry = None;
        let mut count = 0u64;
        loop {
            let got = rd.read(&mut buf).map_err(|_| "波形读取失败")?;
            if got == 0 {
                break;
            }
            for byte in &buf[..got] {
                if let Some(lo) = carry.take() {
                    let value = i16::from_le_bytes([lo, *byte]).unsigned_abs();
                    let pos = ((count * n as u64 / expected) as usize).min(n - 1);
                    high[pos] = high[pos].max(value);
                    count += 1;
                } else {
                    carry = Some(*byte)
                }
            }
            if count > expected + 8192 {
                return Err("解码音频超出成片时长");
            }
        }
        if carry.is_some() || count == 0 || count.abs_diff(expected) > 8192 {
            return Err("实际音频与样片时长不符");
        }
        let norm = f32::from(high.iter().copied().max().unwrap_or(0).max(1));
        Ok(high.into_iter().map(|v| f32::from(v) / norm).collect())
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|_| "无法完成波形检测")?;
    if !status.success() {
        return Err("真实样片音轨无法解码".into());
    }
    result.map_err(str::to_owned)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timeline_uses_rendered_srt_and_never_crosses_units() {
        let points = BTreeMap::from([
            (
                "a".into(),
                vec![ReviewPoint {
                    label: "s".into(),
                    time_ms: 0,
                }],
            ),
            (
                "b".into(),
                vec![ReviewPoint {
                    label: "s".into(),
                    time_ms: 1000,
                }],
            ),
        ]);
        let order = vec!["a".into(), "b".into()];
        let text="1\n00:00:00,000 --> 00:00:00,400\n例甲。\n\n2\n00:00:00,500 --> 00:00:00,820\n补充。\n\n3\n00:00:01,000 --> 00:00:01,800\n例乙。\n";
        let c = timeline(text, &order, &points, 2000).unwrap();
        assert_eq!(c.len(), 3);
        assert_eq!(c[2].scene_id, "b");
        assert!(timeline(&text.replace("00,820", "01,001"), &order, &points, 2000).is_err());
    }
}
