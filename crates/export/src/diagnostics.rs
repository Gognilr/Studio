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
    let mut temp = tempfile::Builder::new()
        .prefix(".studio-diag-")
        .tempfile_in(destination)?;
    let mut gz = GzEncoder::new(temp.as_file_mut(), Compression::fast());
    gz.write_all(&bytes)?;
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
