// Only version-controlled strokes are embedded; runtime project text cannot name a path or script.
fn main() {
    let directory = std::path::Path::new(
        "../../engines/TrainingVoiceOffline/skill/training-video-producer/assets/handwriting",
    );
    println!("cargo:rerun-if-changed={}", directory.display());
    let mut entries = std::fs::read_dir(directory)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect::<Vec<_>>();
    entries.sort();
    let mut body = String::from("fn strokes(ch:char)->Option<&'static [u8]>{match ch{");
    for p in entries {
        if p.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let s = p.file_stem().unwrap().to_str().unwrap();
        let mut chars = s.chars();
        let Some(c) = chars.next() else {
            continue;
        };
        if chars.next().is_some() || !c.is_alphanumeric() {
            continue;
        }
        body+=&format!("{c:?}=>Some(include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"),\"/../../engines/TrainingVoiceOffline/skill/training-video-producer/assets/handwriting/{c}.json\"))),");
    }
    body += "_=>None}}";
    std::fs::write(
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("stroke_index.rs"),
        body,
    )
    .unwrap();
}
