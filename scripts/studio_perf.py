"""Release-only S12 measurement. Logs contain counters, never text/IDs/paths.

From a VS x64 shell, build the opt-in fixture with:
cargo test --release --locked --offline -p studio-desktop --lib --features s02-native-f1,tauri/custom-protocol --no-run
Use its printed test executable (not the installer or production EXE). Repeat
with identical synthetic inputs/device/power. No automatic retry after failure.
"""
import argparse, datetime, hashlib, json, math, os, re, shutil, statistics, subprocess, tempfile, threading, time
from pathlib import Path
F1 = "s12_native_formal_f1_measurement"
STAGES = {"selftest","enrol","synthesis_and_whisper","receipt_guard","export_decode",
          "initial_runtime_verify","course_cache_hit","course_cache_miss","formal_worker_request"}
FLAGS = {"worker":"FORMAL_WORKER","index":"COURSE_INDEX","layers":"VOICE_LAYERS","frames":"FRAME_LEASE"}
def utc(): return datetime.datetime.now(datetime.timezone.utc).isoformat()
def sha(p):
    with p.open("rb") as f: return hashlib.file_digest(f,"sha256").hexdigest()
def quantile(a,q): return sorted(a)[max(0, math.ceil(q*len(a))-1)]
def probe(line):
    marker="STUDIO_PERF "
    if marker not in line: return None
    try: d=json.loads(line.split(marker,1)[1])
    except ValueError: return None
    if not isinstance(d,dict) or d.get("v")!=1 or d.get("stage") not in STAGES or type(d.get("ok"))!=bool: return None
    if any(type(d.get(k))!=int or d[k]<0 for k in ("elapsed_us","units")): return None
    return {k:d[k] for k in ("stage","elapsed_us","units","ok")}
def main():
    a=argparse.ArgumentParser(); subs=a.add_subparsers(dest="op",required=True)
    s=subs.add_parser("summary");s.add_argument("records",type=Path,nargs="+")
    r=subs.add_parser("f1");r.add_argument("--test-exe",type=Path,required=True);r.add_argument("--expected-sha",required=True)
    r.add_argument("--evidence",type=Path,required=True);r.add_argument("--power-scheme",required=True)
    r.add_argument("--threads",type=int,required=True);r.add_argument("--probe",action="store_true");r.add_argument("--factor",choices=["none",*FLAGS],default="none")
    args=a.parse_args()
    if args.op=="summary":
        groups={}
        for path in args.records:
            d=json.loads(path.read_text());key=json.dumps(d["condition"],sort_keys=True)
            groups.setdefault(key,[]).append(d)
        for key,rows in groups.items():
            ok=[d["wall_s"] for d in rows if d["fixture_assertions_passed"]]
            print(json.dumps({"condition":json.loads(key),"n":len(rows),"failed":len(rows)-len(ok),
                "median":statistics.median(ok) if ok else None,"p50_nearest_rank":quantile(ok,.5) if ok else None,
                "p95_nearest_rank":quantile(ok,.95) if ok else None,"min_max":[min(ok),max(ok)] if ok else None}))
        return 0
    if os.name!="nt": raise SystemExit("Windows native-only fixture; not executed.")
    repo=Path(__file__).resolve().parent.parent
    exe=args.test_exe.resolve(strict=True); ev=args.evidence.resolve()
    if exe.parent.name!="deps" or exe.parent.parent.name!="release" or sha(exe)!=args.expected_sha.lower():
        raise SystemExit("Expected an explicitly fingerprinted Release test EXE.")
    if ev.drive.upper()!="E:" or ev.exists() or not any(x.startswith("Studio-S12-isolated-") for x in ev.parents[0].parts):
        raise SystemExit("Supply a fresh dedicated S12 evidence subdirectory on E:.")
    ppt=repo/".local/evidence/S01/F1.pptx"
    digest=sha(ppt)
    if digest!="4ef14edc773ad8ccc2384d6ad41746f8e9348fcdcfc84b49b211baa35382b1c1": raise SystemExit("Original F1 required.")
    env=dict(os.environ)
    # Refuse rather than falsely label a changed power mode/CPU setting.
    power=subprocess.check_output(["powercfg","/getactivescheme"])
    if not re.fullmatch(r"[A-Fa-f0-9-]{36}",args.power_scheme) or args.power_scheme.lower().encode() not in power.lower():raise SystemExit("Power plan mismatch.")
    if args.threads!=4: raise SystemExit("Formal CPU profile uses 4 threads; rerun with --threads 4.")
    listed=subprocess.check_output([str(exe),"--list"],env=env).decode("utf-8",errors="replace")
    names=[x.removesuffix(": test") for x in listed.splitlines() if x.endswith("::"+F1+": test")]
    if len(names)!=1: raise SystemExit("F1 missing or ambiguous; no measurement.")
    ev.mkdir(parents=True); scratch=ev/"scratch"; scratch.mkdir(); (ev/"synthetic-only").mkdir()
    env.update(TEMP=str(scratch),TMP=str(scratch),LOCALAPPDATA=str(scratch/"local"),CARGO_NET_OFFLINE="true",
               STUDIO_S02_TEST_REFERENCE="windows-system-current-test-only",STUDIO_S02_EVIDENCE=str(ev/"synthetic-only"))
    for k,v in FLAGS.items(): env["STUDIO_S12_"+v]="1" if args.factor==k else "0"
    env["STUDIO_S12_PROBE"]="1" if args.probe else "0"
    cond={"test_exe_sha256":sha(exe),"input_sha256":digest,"fixture":"F1-normal-formal-cold-warm",
          "condition":"fresh-session","factor":args.factor,"probe":args.probe,"threads":args.threads,"power":args.power_scheme.lower()}
    stamp=utc();t=time.monotonic();events=[];phase=None;reference=None;passed=False;last_code=None;finished=threading.Event()
    meters={"samples":0,"min_free_bytes":{}}
    def sample():
        while True:
            for vol in dict.fromkeys([ev.anchor,Path(os.getenv("SystemRoot",r"C:\Windows")).anchor]):
                if vol:
                    free=shutil.disk_usage(vol).free
                    meters["min_free_bytes"][vol[:1]]=min(meters["min_free_bytes"].get(vol[:1],free),free)
            meters["samples"]+=1
            if finished.wait(1): return
    monitor=threading.Thread(target=sample);monitor.start()
    try:
        with subprocess.Popen([str(exe),names[0],"--exact","--ignored","--nocapture","--test-threads=1"],env=env,cwd=repo,stderr=subprocess.STDOUT,stdout=subprocess.PIPE,text=True,encoding="utf8",errors="replace") as proc:
            for line in proc.stdout:
                if "S12_BEGIN=" in line:
                    v=line.split("S12_BEGIN=",1)[1].strip()
                    if v in ("cold","warm"): phase=v
                if "S12_REF_SHA=" in line:
                    v=line.split("S12_REF_SHA=",1)[1].strip()
                    if re.fullmatch("[0-9a-f]{64}",v): reference=v
                row=probe(line)
                if row: events.append(dict(row,phase=phase))
                if "test result: ok. 1 passed; 0 failed;" in line: passed=True
                for token in ("REVIEW_FRAME_UNAVAILABLE","MEDIA_TOOL_TIMEOUT","ASR","BAD_RECEIPT","REVOKED"):
                    if token in line: last_code=token
            rc=proc.wait()
    finally: finished.set();monitor.join()
    cond["reference_sha256"]=reference
    phases={}
    for ph in ("cold","warm"):
        fp=ev/"synthetic-only"/(ph+"-summary.json")
        if fp.exists(): phases[ph]=json.loads(fp.read_text(encoding="utf8"))
    ok=rc==0 and passed and len(phases)==2 and reference is not None
    result={"v":1,"condition":cond,"utc_start":stamp,"utc_end":utc(),"wall_s":round(time.monotonic()-t,3),
        "exit":rc,"fixture_assertions_passed":ok,"human_signoff":False,"phases":phases,"events":events,"drive_samples":meters,
        "failure_class":None if ok else last_code or "fixture_failed_or_zero_tests","physical_io":None,"rss":None}
    (ev/"summary.json").write_text(json.dumps(result,indent=2),"utf8")
    print(json.dumps(result,ensure_ascii=True));return 0 if ok else rc or 3
if __name__=="__main__": raise SystemExit(main())
