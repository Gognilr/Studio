"""Resolve only Studio-owned project references for offline snapshot inspection."""
import ctypes
import hashlib
import json
import math
import os
from pathlib import Path
import re


def check(condition, message):
    if not condition:
        raise ValueError(message)


def identifier(value):
    check(isinstance(value, str) and re.fullmatch(r"[A-Za-z0-9_-]{1,96}", value)
          and not Path(value).is_reserved(), "invalid local identifier")
    return value


def hash_value(value):
    check(isinstance(value, str) and re.fullmatch(r"[0-9a-f]{64}", value), "invalid asset digest")
    return value


def compact(obj):
    return json.dumps(obj, ensure_ascii=False, separators=(",", ":"), allow_nan=False).encode()


def stored_draft_digest(data):
    # StudioStore writes serde_json pretty bytes; WorkspaceFile binds compact serde_json bytes.
    # Preserve literal spelling (notably float exponent/precision and escaped strings).
    compacted = re.sub(rb'"(?:[^"\\]|\\.)*"|[ \t\r\n]+',
                       lambda m: m[0] if m[0].startswith(b'"') else b"", data)
    return hashlib.sha256(compacted).hexdigest()


def unprotect(data, domain):
    """Current user, UI forbidden, same optional entropy as protected_cache.rs."""
    check(os.name == "nt", "protected checkpoint requires its original Windows account")
    from ctypes import wintypes
    class Blob(ctypes.Structure):
        _fields_ = [("size", wintypes.DWORD), ("data", ctypes.c_void_p)]
    inp, ent = ctypes.create_string_buffer(data), ctypes.create_string_buffer(domain)
    a, b, out = Blob(len(data), ctypes.addressof(inp)), Blob(len(domain), ctypes.addressof(ent)), Blob()
    ok = ctypes.windll.crypt32.CryptUnprotectData(ctypes.byref(a), None, ctypes.byref(b),
                                                   None, None, 1, ctypes.byref(out))
    check(ok, "checkpoint not readable under current Windows account or damaged")
    try:
        check(0 < out.size <= 8*1024*1024, "invalid protected checkpoint size")
        return json.loads(ctypes.string_at(out.data, out.size))
    finally:
        ctypes.windll.kernel32.LocalFree(ctypes.c_void_p(out.data))



U32_MAX = 2**32 - 1
MIB = 1024 * 1024


def uint(value, limit=U32_MAX):
    return type(value) is int and 0 <= value <= limit


def deck_pages(idx, draft, source_sha, source_size):
    # Mirror ParsedDeckResult / checked_deck. Never follow snapshot_path from the JSON.
    def field(ok, name, expected):
        check(ok, f"source.index.json {name}: {expected}")
    field(isinstance(idx, dict), "$", "expected an object")
    snapshot = idx.get("snapshot")
    field(isinstance(snapshot, dict), "snapshot", "expected an object")
    for key in ("original_name", "snapshot_path", "sha256"):
        field(isinstance(snapshot.get(key), str), "snapshot."+key, "required string")
    field(snapshot["sha256"] == source_sha, "snapshot.sha256", "does not match draft and source")
    size = snapshot.get("bytes")
    field(uint(size, 2**64-1) and size == source_size <= 200*MIB, "snapshot.bytes",
          "expected u64 matching source size (up to 200 MiB)")
    count, slides = idx.get("page_count"), idx.get("slides")
    field(uint(count) and count > 0, "page_count", "expected positive u32")
    field(isinstance(slides, list) and len(slides) == count, "slides", "length must match page_count")
    field(uint(draft.get("page_count")) and count == draft["page_count"], "page_count", "does not match draft")
    dim = idx.get("slide_size")
    field(dim is None or (isinstance(dim, list) and len(dim) == 2 and all(uint(n) for n in dim)),
          "slide_size", "expected null or two u32 values")
    ids, seen = {}, set()
    for i, slide in enumerate(slides):
        loc = f"slides[{i}]"
        field(isinstance(slide, dict), loc, "required slide object")
        page, sid = slide.get("page"), slide.get("slide_id")
        field(uint(page) and page == i+1, loc+".page", "expected consecutive one-based u32 page")
        field(uint(sid) and sid != 0 and sid not in seen, loc+".slide_id", "expected unique nonzero u32")
        for key in ("title", "body_text", "source_notes"):
            field(isinstance(slide.get(key), str), loc+"."+key, "required string")
        for key in ("has_chart", "has_staticized_animation", "missing_image"):
            field(type(slide.get(key)) is bool, loc+"."+key, "required boolean")
        field(slide.get("image_data_url") is None or isinstance(slide["image_data_url"], str),
              loc+".image_data_url", "expected null or string")
        seen.add(sid)
        ids[str(page)] = sid
    return ids


def workspace_references(w, draft):
    # Validate the typed editor view and its in-draft references. Proofs and speaker consent
    # are NOT granted by these checks. Do not use a retired or provisional editor as authority.
    import uuid
    def need(ok, name):
        check(ok, "invalid workspace reference or type: "+name)
    allowed = {"speaker_id","speaker_rev","source_slug","slide_images","last_unit","last_step",
               "teaching_style","reviewed_ids","review_bindings","model_sources","annotations"}
    need(isinstance(w,dict) and not set(w)-allowed,"workspace fields")
    need(w.get("last_step") in ("intake","script") and
         w.get("teaching_style") in ("practical","concise","interactive"),"last_step/teaching_style")
    units = draft.get("units")
    need(isinstance(units,list) and all(isinstance(u,dict) and isinstance(u.get("id"),str)
         and uint(u.get("page")) for u in units),"draft.units")
    by_id = {u["id"]:u["page"] for u in units}
    need(w.get("last_unit") is None or isinstance(w["last_unit"],str) and w["last_unit"] in by_id,"last_unit")
    speaker, rev = w.get("speaker_id"), w.get("speaker_rev")
    need((speaker is None and rev is None) or
         (isinstance(speaker,str) and re.fullmatch(r"[A-Za-z0-9_-]{1,96}",speaker) and uint(rev) and rev>0),
         "speaker_id/speaker_rev")
    reviewed = w.get("reviewed_ids")
    need(isinstance(reviewed,list) and len(reviewed)<=len(by_id)
         and all(isinstance(s,str) and s in by_id for s in reviewed),"reviewed_ids")
    for key in ("review_bindings","model_sources"):
        vals = w.get(key,{})
        need(isinstance(vals,dict) and all(isinstance(v,str) for v in vals.values()), key)
    for unit, trace in w.get("model_sources", {}).items():
        req, sep, page = trace.partition(":P")
        try:
            uuid.UUID(req)
            n = int(page) if re.fullmatch(r"[+]?[0-9]+",page) else None
        except ValueError:
            n = None
        need(sep and unit in by_id and uint(n) and n == by_id[unit], "model_sources")
    notes, seen = w.get("annotations"), set()
    need(isinstance(notes,list),"annotations")
    for a in notes:
        keys = {"id","kind","page","unitId","label","triggerWord","coordinateSpace","x","y","w","h"}
        need(isinstance(a,dict) and not set(a)-keys and all(isinstance(a.get(k),str)
             for k in ("id","unitId","label","triggerWord")),"annotations fields")
        need(a["id"] and a["id"] not in seen and uint(a.get("page")) and by_id.get(a["unitId"]) == a["page"]
             and a.get("kind") in (None,"circle","underline","highlight","arrow")
             and a.get("coordinateSpace") in (None,"image-v1")
             and all(type(a.get(k)) in (int,float) and 0<=a[k]<=1 for k in ("x","y","w","h")),
             "annotations identity/coordinate")
        seen.add(a["id"])
    manual = w.get("slide_images",{})
    need(isinstance(manual,dict),"slide_images")
    return w.get("source_slug"), manual


def resolve(root, db, normal, digest):
    rows, scope = {}, {"revisions": [], "checkpoints": [], "absent_checkpoints": [],
                       "activation": False, "external_deliveries": "ledger only",
                       "grants_and_signoff": "not restored"}
    def guarded(rel):
        p = root / rel
        for parent in reversed(p.parents):
            if parent == root or root in parent.parents:
                normal(parent, True)
        return p

    def add(rel, expected=None):
        p = guarded(rel)
        v = digest(p)
        check(not expected or v[1] == expected, "referenced file hash mismatch: "+rel)
        rows[rel] = v
        for parent in Path(rel).parents:
            if parent != Path("."):
                rows[parent.as_posix()] = None
        return p

    def obj(path, limit=16*1024*1024):
        check(normal(path, False).st_size <= limit, "oversized reference index")
        # serde_json reads UTF-8 and rejects non-finite JSON literals, invalid scalar
        # escapes and repeated struct fields. Do not silently pick the last binding.
        def invalid(value):
            raise ValueError(f"{path.name}: invalid JSON constant {value}")
        def members(pairs):
            result = {}
            for key, val in pairs:
                check(key not in result, f"{path.name}: duplicate field {key}")
                result[key] = val
            return result
        def finite(token):
            number = float(token)
            check(math.isfinite(number), f"{path.name}: out-of-range JSON float")
            return number
        raw = path.read_bytes()
        value = json.loads(raw.decode("utf-8"), object_pairs_hook=members,
                           parse_float=finite, parse_constant=invalid)
        # Python accepts escaped lone surrogates; only scan the decoded structure if the
        # input actually used a Unicode escape (ordinary non-ASCII UTF-8 is already checked).
        if bytes((92, 117)) in raw:  # JSON Unicode escape
            json.dumps(value, ensure_ascii=False, allow_nan=False).encode("utf-8")
        return value

    revisions = {}
    for pid, rev, seq, sha in db.execute("select project_id,rev,draft_seq,plan_sha from revisions order by project_id,rev"):
        identifier(pid)
        check(uint(rev) and rev > 0 and uint(seq), "invalid revision")
        revisions[pid, rev] = seq
        base = f"projects/{pid}/versions/v{rev:04}"
        draft = guarded(base+"/draft.json")
        draft_hash = digest(draft)[1]
        if sha:
            check(draft_hash == sha, "draft changed or requires journal recovery")
        else:
            receipt = obj(guarded(base+"/draft.receipt.json"))
            check((receipt.get("project_id"), receipt.get("revision"), receipt.get("draft_seq"),
                   receipt.get("draft_sha256")) == (pid,rev,seq,draft_hash),
                  "legacy draft lacks a matching committed receipt")
        info = {"project":pid, "revision":rev, "seq":seq, "source":"no saved workspace", "missing_pages":[]}
        scope["revisions"].append(info)
        editor = guarded(base+f"/editor.seq{seq}.json")
        if not os.path.lexists(editor):
            # R2-01 native may recover the unsigned editing view from this generation or
            # the preceding one. Never certify "no saved workspace" and omit its deck.
            # Only a completed normal save is a canonical backup of such a recovered view.
            previous = guarded(base+f"/editor.seq{seq-1}.json") if seq else None
            slots = [guarded(base+f"/editor.recovery.slot{n}.json") for n in (0, 1)]
            check(not (previous and os.path.lexists(previous)) and
                  not any(os.path.lexists(p) and obj(p, 12*MIB+4096) is not None for p in slots),
                  "pending editor recovery: reopen and finish saving this revision before backup")
            continue
        e = obj(editor, 2*MIB)
        check(isinstance(e, dict) and set(e) == {"project_id","revision","seq","draft_sha","workspace"}
              and uint(e.get("revision")) and uint(e.get("seq"))
              and (e.get("project_id"), e.get("revision"), e.get("seq")) == (pid,rev,seq),
              "workspace does not match committed sequence")
        check(normal(draft,False).st_size <= 64*1024*1024
              and e.get("draft_sha") == stored_draft_digest(draft.read_bytes()),
              "workspace digest does not match stored draft; reopen and resave before backup")
        d = obj(draft, 64*MIB)
        slug, manual = workspace_references(e["workspace"], d)
        if slug is None:
            check(not manual, "manual image without source")
            info["source"] = "no bound deck"
            continue
        deck = "decks/"+identifier(slug)
        source_sha = hash_value(d["source_sha256"])
        idx = obj(add(deck+"/source.index.json"))
        source = add(deck+"/source.pptx", source_sha)
        ids = deck_pages(idx, d, source_sha, source.stat().st_size)
        info["source"] = slug
        check(set(manual)<=ids.keys(), "invalid manual page")
        native = {}
        if os.path.lexists(root/deck/"native.images.json"):
            ix = obj(add(deck+"/native.images.json"))
            check(isinstance(ix,dict) and set(ix)=={"source_sha256","pages"} and ix["source_sha256"] == source_sha,
                  "native page index schema or source mismatch")
            native = ix["pages"]
            check(isinstance(native,dict) and set(native)<=ids.keys(), "invalid native page")
        for page, sid in ids.items():
            if page in native:
                ni, h = native[page]
                check(uint(ni) and ni == sid, "native slide identity mismatch")
                add(deck+f"/slides/slide_{int(page):03}.png", hash_value(h))
            if page in manual:
                h = hash_value(manual[page])
                add(deck+f"/slides/manual_{int(page):03}_{h}.png", h)
            elif page not in native:
                info["missing_pages"].append(int(page))

    for pid in sorted({pid for pid, _ in revisions}):
        for kind, namespace in (("production","productions"),("sample","samples")):
            domain = ("studio/v1/"+kind+"-checkpoint").encode()
            rel = "native-checkpoints/"+hashlib.sha256(domain+pid.encode()).hexdigest()+".dpapi"
            parent = root/"native-checkpoints"
            if os.path.lexists(parent):
                normal(parent,True)
            if not os.path.lexists(root/rel):
                # A retained media tree without its checkpoint must not be reported as restored.
                if os.path.lexists(root/namespace):
                    normal(root/namespace,True)
                    check(not os.path.lexists(root/namespace/pid),
                          "project media directory has no usable "+kind+" checkpoint; preserve separately")
                scope["absent_checkpoints"].append([pid,kind])
                continue
            cp = add(rel)
            check(cp.stat().st_size <= 8*1024*1024, "oversized checkpoint")
            version, owner, saved = unprotect(cp.read_bytes(),domain)
            check(version == 1 and owner == pid, "checkpoint owner or version mismatch")
            p = saved["plan"]
            rev, seq = p["revision"], p["draft_seq"]
            check(p["project_id"] == pid and (pid,rev) in revisions and 0 < seq <= revisions[pid,rev],
                  "checkpoint is not bound to this revision")
            directory = identifier(saved["dir"])
            check(directory.startswith("render-"), "invalid checkpoint media directory")
            plan_hash = hash_value(p["course_plan_sha256"])
            identifier(p["job_id"])
            chapters, scenes = p["chapter_ids"],p["scene_ids"]
            check(0<len(chapters)<=4096 and all(type(i) is int and 0<i<=2**32-1 for i in chapters)
                  and len(set(chapters))==len(chapters) and 0<len(scenes)<=32768
                  and len(set(scenes))==len(scenes) and all(identifier(i) for i in scenes),"invalid media plan")
            # Only the producer-defined inventory; no file path supplied by the checkpoint is opened.
            base = f"{namespace}/{pid}/"+(f"render-v{rev:04}" if kind=="production" else plan_hash)+"/"+directory+"/"
            entries = []
            for name in sorted(n+"."+ext for n in ["course"]+[f"chapter-{i}" for i in chapters]
                               for ext in ("mp4","srt")):
                add(base+name)
                size,h = rows[base+name]
                check(size>0,"empty referenced media")
                entries.append({"relative_path":name,"sha256":h,"bytes":size})
            ordered = {k:p[k] for k in ("project_id","revision","draft_seq","job_id","course_plan_sha256","chapter_ids","scene_ids")}
            actual = hashlib.sha256(compact(["studio-bundle-v1",ordered,entries])).hexdigest()
            expected = saved["machine"]["media_bundle_sha256"] if kind=="production" else saved["sha"]
            check(actual == expected, "checkpoint media bundle differs from producer receipt")
            scope["checkpoints"].append({"project":pid,"kind":kind,"revision":rev,"seq":seq,
                                          "files":len(entries),"bundle":actual,"inspection_only":True})
    return rows, scope

