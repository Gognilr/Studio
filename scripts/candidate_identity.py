"""Read-only source/physical-byte identity. A manifest is not a signature or install receipt."""
import argparse
import hashlib
import json
import re
import stat
import subprocess
import sys
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).resolve().parent.parent
SOURCE = {"adapters", "crates", "desktop", "engines", "resources", "scripts", ".cargo", ".github"}
EXCLUDED = {"resources/voices/presets/" + n + ".wav" for n in (
    "li_rui_neutral", "std_female_xiaoxiao", "std_female_xiaoyi", "std_male_yunxi", "std_male_yunyang")}
REQUIRED = {"Cargo.toml", "Cargo.lock", "pnpm-lock.yaml", "package.json", "pnpm-workspace.yaml",
            "rust-toolchain.toml", "desktop/src-tauri/tauri.conf.json", "resources/runtime-manifest/windows-cpu.json",
            "resources/runtime-manifest/skills.json", "resources/licenses/artifact-trust.json"}
def sha(data):
    return hashlib.sha256(data).hexdigest()
def exact_file(path):
    for part in (path, *path.parents):
        s = part.lstat()
        if stat.S_ISLNK(s.st_mode) or getattr(s, "st_file_attributes", 0) & 1024:
            raise ValueError("redirected artifact or source")
    if not path.is_file():
        raise ValueError("expected regular file")
def digest(path):
    exact_file(path)
    h = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()
def source(root):
    def git(*args):
        return subprocess.check_output(["git","-C",str(root),*args])
    head = git("rev-parse","HEAD").decode().strip()
    names = sorted(set(git("ls-files","--cached","--others","--exclude-standard","-z").decode().split("\0"))-{""})
    rows = {}
    for name in names:
        p = PurePosixPath(name)
        if name in EXCLUDED:
            continue  # historic private voices are excluded, never opened, copied, or shipped
        if p.parts[0] not in SOURCE and (len(p.parts)>1 or name.lower().endswith(".md")):
            continue
        f = root/name
        if not f.exists() and not f.is_symlink():
            continue  # deletion is reflected by absence from content identity
        if p.suffix.casefold() in {".wav",".mp3",".mp4",".ogg",".pt",".pth",".ckpt",".onnx",".safetensors",".pkl",".env",".key",".pem",".pfx"}:
            raise ValueError("unapproved private/media/weight input in product path; contents not read")
        rows[name] = digest(f)
    if not REQUIRED <= rows.keys():
        raise ValueError("missing required tracked inputs")
    return {"head":head, "files":len(rows),"tree":sha(json.dumps(rows,sort_keys=True,ensure_ascii=False,
        separators=(",",":")).encode()),"locks":{p:rows[p] for p in sorted(REQUIRED)}}

def verify(desc, expected, root, exe):
    if not re.fullmatch("[a-f0-9]{64}",expected) or digest(desc)!=expected:
        raise ValueError("descriptor SHA differs from independent handoff")
    d=json.loads(desc.read_bytes())
    if set(d)!={"schema","scope","source","exe","services","releaseVersion","build","experiments"} or d["schema"]!=1:
        raise ValueError("unknown or incomplete descriptor")
    if type(d["schema"]) is not int or type(d["experiments"]) is not dict or any(type(x) is not bool for x in d["experiments"].values()):
        raise ValueError("schema version and experiment flag types must be exact")
    if d["scope"]!="private-engineering-only" or d["services"]!=[] or d["experiments"]!={"formalWorker":False,"voiceLayers":False,"courseIndex":False,"frameLease":False}:
        raise ValueError("unauthorized capabilities or scope")
    if source(root)!=d["source"]:
        raise ValueError("source tree, locks or trust inventory differs")
    version=json.loads((root/"desktop/src-tauri/tauri.conf.json").read_text(encoding="utf-8"))["version"]
    if d["releaseVersion"]!=version or d["build"]!="--locked --offline --release -p studio-desktop --features tauri/custom-protocol":
        raise ValueError("version or build profile differs")
    dw=d["exe"]
    if exe.name.lower()!="studio-desktop.exe" or not dw or dw!={"bytes":exe.stat().st_size,"sha256":digest(exe)}:
        raise ValueError("program bytes or SHA differs")
    with exe.open("rb") as f:
        mz=f.read(64)
        if len(mz)!=64 or mz[:2]!=b"MZ":
            raise ValueError("not a Windows executable")
        f.seek(int.from_bytes(mz[60:64],"little"))
        if f.read(4)!=b"PE\0\0":
            raise ValueError("missing Windows PE header")
    return version
def main():
    p=argparse.ArgumentParser(description=__doc__); sub=p.add_subparsers(dest="cmd",required=True)
    sub.add_parser("source")
    s=sub.add_parser("private");s.add_argument("descriptor",type=Path);s.add_argument("expected");s.add_argument("exe",type=Path)
    a=p.parse_args()
    if a.cmd=="source": print(json.dumps(source(ROOT),sort_keys=True));return
    v=verify(a.descriptor.absolute(),a.expected,ROOT,a.exe.absolute())
    print("PRIVATE SOURCE/EXE BYTES MATCH",v,"; installed runtime, OS version metadata, launch, installation, rollback and human approval NOT verified here")
if __name__=="__main__":
    try: main()
    except (ValueError,KeyError,TypeError,OSError,subprocess.CalledProcessError) as exc:
        print("REFUSED:",exc,file=sys.stderr);sys.exit(1)
