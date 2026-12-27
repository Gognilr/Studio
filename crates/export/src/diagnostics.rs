//! Support bundle uses an allowlist; never collect logs, paths, lectures, keys, hostnames or user names.
use chrono::Utc;
use flate2::{write::GzEncoder, Compression};
use serde_json::json;
use std::{
    io::{self, Write},
    path::Path,
};

pub fn write_snapshot(
    destination: &Path,
    read_only: bool,
    states: &[(&str, &str)],
) -> io::Result<String> {
    const IDS: [&str; 5] = [
        "desktop_shell",
        "bundled_python",
        "ffmpeg",
        "office_com",
        "runtime_manifest",
    ];
    let capabilities: Vec<_> = IDS
        .iter()
        .map(|&id| {
            let status = states
                .iter()
                .find(|x| x.0 == id)
                .map(|x| x.1)
                .unwrap_or("not_probed");
            let status = match status {
                "ok" | "degraded" | "missing" => status,
                _ => "not_probed",
            };
            json!({"capability":id,"status":status})
        })
        .collect();
    let now = Utc::now();
    let bytes = serde_json::to_vec_pretty(
        &json!({"format":"studio.runtime.v1","created_utc":now.to_rfc3339(),
        "app_version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"arch":std::env::consts::ARCH,
        "read_only_library":read_only,"capabilities":capabilities}),
    )?;
    write_gzip(destination, &bytes, now)
}

pub type JobDiagnosticRow = (u64, String, String, Option<u32>, u32, Option<u32>, String);

/// Each row is projected into closed vocabularies, numeric counters and a local ordinal.
/// Job/project/source IDs, filenames, raw errors, text, hosts and recordings are never serialized.
pub fn write_job_snapshot(destination: &Path, rows: &[JobDiagnosticRow]) -> io::Result<String> {
    let stages = ["preflight", "voice", "render", "mux", "qc", "completion"];
    let states = [
        "queued",
        "running",
        "paused",
        "pausing",
        "interrupted",
        "failed",
        "blocked",
        "cancelled",
        "succeeded",
        "low_disk",
    ];
    let codes = [
        "production_queued",
        "processing_unit",
        "unit_reused",
        "unit_computed",
        "paused_at_boundary",
        "ready_for_primary_review",
        "ready_session_only_checkpoint_failed",
        "PRODUCTION_INTERRUPTED",
        "SPEECH_REVIEW_REQUIRED",
        "VOICE_AUTHORIZATION_REQUIRED",
        "DISK_SPACE_UNAVAILABLE",
        "MEDIA_TOOL_TIMEOUT",
        "MEDIA_TOOL_OUTPUT_LIMIT",
        "MEDIA_TOOL_NONZERO",
        "MEDIA_TOOL_LAUNCH_FAILED",
        "MEDIA_TOOL_IO_FAILED",
        "MEDIA_TOOL_RECEIPT_MISSING",
        "MEDIA_TOOL_BUSY",
        "MACHINE_CHECK_FAILED",
        "PRODUCTION_STEP_FAILED",
    ];
    let safe = |s: &str, allow: &[&str]| {
        if allow.contains(&s) {
            s.to_owned()
        } else {
            "unknown".into()
        }
    };
    let events:Vec<_>=rows.iter().map(|(seq,phase,status,unit,done,total,code)|json!({"seq":seq,"stage":safe(phase,&stages),"status":safe(status,&states),"unit":unit,"done":done,"total":total,"code":safe(code,&codes)})).collect();
    let now = Utc::now();
    let bytes = serde_json::to_vec_pretty(&json!({"format":"studio.job.v1","events":events}))?;
    write_gzip(destination, &bytes, now)
}
fn write_gzip(destination: &Path, bytes: &[u8], now: chrono::DateTime<Utc>) -> io::Result<String> {
    let mut temp = tempfile::Builder::new()
        .prefix(".studio-diag-")
        .tempfile_in(destination)?;
    let mut gz = GzEncoder::new(temp.as_file_mut(), Compression::fast());
    gz.write_all(bytes)?;
    gz.finish()?.sync_all()?;
    // Never overwrite existing support files, even in the same millisecond.
    let name = format!(
        "Studio-diagnostics-{}-{}.json.gz",
        now.format("%Y%m%dT%H%M%SZ"),
        temp.path()
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_prefix(".studio-diag-"))
            .ok_or(io::ErrorKind::InvalidData)?
    );
    temp.persist_noclobber(destination.join(&name))?;
    Ok(name)
}
#[cfg(test)]
mod tests {
    use super::*;
    use flate2::read::GzDecoder;
    use std::io::Read;
    #[test]
    fn exported_archive_has_only_allowlisted_local_status_and_never_overwrites() {
        let d = tempfile::tempdir().unwrap();
        let states = [
            ("office_com", "private-address"),
            ("ffmpeg", "missing"),
            ("private-title", "ok"),
        ];
        let a = write_snapshot(d.path(), true, &states).unwrap();
        let b = write_snapshot(d.path(), true, &states).unwrap();
        assert_ne!(a, b);
        let mut text = String::new();
        GzDecoder::new(std::fs::File::open(d.path().join(a)).unwrap())
            .read_to_string(&mut text)
            .unwrap();
        let j: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(j["read_only_library"], true);
        assert_eq!(j["capabilities"][2]["status"], "missing");
        assert_eq!(j["capabilities"][3]["status"], "not_probed");
        assert!(!text.contains("private-"));
    }
}

#[cfg(test)]
mod job_bundle_tests {
    use super::*;
    use std::io::Read;
    #[test]
    fn hostile_free_text_never_survives_job_gzip() {
        let t = tempfile::tempdir().unwrap();
        let rows = vec![
            (
                1,
                "secret-host".into(),
                "private".into(),
                Some(1),
                0,
                None,
                "sk-example 录音和原稿 X:/private".into(),
            ),
            (
                2,
                "qc".into(),
                "failed".into(),
                None,
                0,
                None,
                "MACHINE_CHECK_FAILED".into(),
            ),
        ];
        let mut rows = rows;
        rows.push((
            3,
            "voice".into(),
            "failed".into(),
            Some(2),
            0,
            Some(3),
            "MEDIA_TOOL_NONZERO".into(),
        ));
        let file = write_job_snapshot(t.path(), &rows).unwrap();
        let mut text = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(t.path().join(file)).unwrap())
            .read_to_string(&mut text)
            .unwrap();
        for word in ["secret-host", "private", "sk-example", "原稿", "录音"] {
            assert!(!text.contains(word));
        }
        assert!(text.contains("MACHINE_CHECK_FAILED"));
        assert!(text.contains("MEDIA_TOOL_NONZERO"));
        assert!(text.contains("unknown"));
    }
}
