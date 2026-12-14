"""Generate a portable speaker profile for the training-video-producer skill.

Takes the speaker.json produced by the offline voice package (`enrol`) and
turns it into the environment+references profile that course.py consumes.
All runtime paths are resolved against the package root (the directory that
contains runtime/). Regenerate the profile after moving the package.

Usage:
  python make_profile.py --speaker <speaker.json> --out <profile.json> [--package <package_root>]
"""
import argparse
import hashlib
import json
from pathlib import Path


def find_package_root(start: Path) -> Path:
    """Walk upward to the directory containing runtime/python/python.exe."""
    cur = start.resolve()
    for _ in range(8):
        if (cur / "runtime" / "python" / "python.exe").exists():
            return cur
        if cur.parent == cur:
            break
        cur = cur.parent
    raise FileNotFoundError(
        "Cannot locate package root (directory containing runtime/python/python.exe)"
    )


def build_profile(speaker_json: Path, package_root: Path) -> dict:
    original = speaker_json.read_bytes()
    sp = json.loads(original.decode("utf-8-sig"))
    if (sp.get("status") != "READY" or sp.get("voice_consent") is not True
            or not isinstance(sp.get("speaker_id"), str) or not sp["speaker_id"].strip()):
        raise ValueError("Require consented speaker with identity and READY transcript")
    speaker_dir = speaker_json.resolve().parent
    runtime = package_root / "runtime"

    references = {}
    for rid, v in sp.get("references", {}).items():
        f = Path(v["file"])
        if not f.is_absolute():
            f = speaker_dir / f
        f = f.resolve()
        if (not f.is_relative_to(speaker_dir) or not f.is_file()
                or v.get("text_reviewed") is not True or not (v.get("prompt_text") or "").strip()
                or hashlib.sha256(f.read_bytes()).hexdigest() != v.get("sha256")):
            raise ValueError("Unverified or changed reference: " + rid)
        references[rid] = {
            "file": str(f.resolve()),
            "prompt_text": v.get("prompt_text", ""),
            "sha256": v.get("sha256", ""),
        }
    if "neutral" not in references:
        raise ValueError("speaker.json has no 'neutral' reference; run enrol first")

    return {
        "speaker_id": sp["speaker_id"],
        "voice_consent": sp["voice_consent"],
        "enrolment": {"speaker_file":str(speaker_json.resolve()),
                      "sha256":hashlib.sha256(original).hexdigest()},
        "python": str(runtime / "python" / "python.exe"),
        "ffmpeg": str(runtime / "ffmpeg" / "bin" / "ffmpeg.exe"),
        "ffprobe": str(runtime / "ffmpeg" / "bin" / "ffprobe.exe"),
        "gpt_sovits_root": str(runtime / "GPT-SoVITS"),
        "asr_root": str(runtime / "asr_models"),
        "nltk_data": str(runtime / "nltk_data"),
        "font": "C:/Windows/Fonts/msyh.ttc",
        "bold_font": "C:/Windows/Fonts/msyhbd.ttc",
        "references": references,
        "auxiliary_reference": "neutral",
        "voice_threads": 4,
        "fine_tuning": False,
        "model_paths": {},
    }


def main():
    a = argparse.ArgumentParser()
    a.add_argument("--speaker", required=True, help="speaker.json produced by the offline voice package enrol")
    a.add_argument("--out", required=True, help="destination profile.json path")
    a.add_argument("--package", default=None, help="package root containing runtime/ (auto-detected if omitted)")
    x = a.parse_args()

    speaker = Path(x.speaker)
    if not speaker.is_file():
        raise FileNotFoundError(f"speaker.json not found: {speaker}")
    package = Path(x.package).resolve() if x.package else find_package_root(Path(__file__).resolve())

    profile = build_profile(speaker, package)
    out = Path(x.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    with out.open("x", encoding="utf-8") as f:
        json.dump(profile, f, ensure_ascii=False, indent=2)
    print("PROFILE_WRITTEN", out, "package_root", package)


if __name__ == "__main__":
    main()
