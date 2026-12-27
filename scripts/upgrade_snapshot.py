"""S10: local cold snapshot/inspection only; never reactivates an old library or consent."""
import argparse
import contextlib
import hashlib
import json
import os
from pathlib import Path
import shutil
import sqlite3
import stat
import tempfile

SEAL = "snapshot.json"
DB = "library.snapshot.sqlite"
RESERVE = 16 * 1024 * 1024


def require(ok, message):
    if not ok:
        raise ValueError(message)


def normal(p, directory):
    s = p.lstat()
    require(not (getattr(s, "st_file_attributes", 0) & 1024)
            and (stat.S_ISDIR if directory else stat.S_ISREG)(s.st_mode),
            "unexpected file type or redirect")
    return s


def digest(path):
    normal(path, False)
    h = hashlib.sha256()
    n = 0
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(block)
            n += len(block)
    return [n, h.hexdigest()]


def inventory(root):
    rows = {}
    def walk(d):
        normal(d, True)
        for p in sorted(d.iterdir()):
            rel = p.relative_to(root).as_posix()
            if p.is_dir():
                normal(p, True)
                rows[rel] = None
                walk(p)
            else:
                rows[rel] = digest(p)
    walk(root)
    return rows


def clone(src, dst, rows):
    for name, value in sorted(rows.items()):
        p = dst / name
        if value is None:
            p.mkdir()
        else:
            with (src / name).open("rb") as a, p.open("xb") as b:
                shutil.copyfileobj(a, b, 1024 * 1024)
                b.flush()
                os.fsync(b.fileno())
            require(digest(p) == value, "copy mismatch")


def independent(src, dst):
    src, dst = Path(src).resolve(strict=True), Path(dst).absolute()
    parent = dst.parent.resolve(strict=True)
    dst = parent / dst.name
    require(not dst.exists() and not dst.is_symlink() and src != dst and
            src not in dst.parents and dst not in src.parents, "destination must be new and separate")
    return src, dst


def room(parent, need):
    require(shutil.disk_usage(parent).free >= need + RESERVE, "insufficient destination space")


@contextlib.contextmanager
def output(dst):
    # Final directory reserved exclusively: concurrent callers can never replace one another.
    # Interrupted output without final manifest is never a valid snapshot, and is never reused.
    dst.mkdir(mode=0o700)
    yield dst


def put_seal(dst, data):
    with tempfile.NamedTemporaryFile(dir=dst, delete=False) as f:
        f.write(json.dumps(data, ensure_ascii=True, sort_keys=True).encode())
        f.flush()
        os.fsync(f.fileno())
    os.replace(f.name, dst / SEAL)


def snapshot(source, destination):
    source, dst = independent(source, destination)
    db = source / "library.sqlite"
    normal(db, False)
    project = source / "projects"
    # Application must be closed; additionally prevent new SQLite writers for the full copy.
    with contextlib.closing(sqlite3.connect(db.as_uri() + "?mode=rw", uri=True, timeout=0)) as lock:
        lock.execute("BEGIN IMMEDIATE")
        with contextlib.closing(sqlite3.connect(db.as_uri() + "?mode=ro", uri=True)) as src:
            require(src.execute("pragma integrity_check").fetchall() == [("ok",)], "library is damaged")
            ver = src.execute("select schema_version from schema_meta where id=1").fetchone()
            require(ver == (1,), "unsupported schema; do not migrate or downgrade")
            expected = list(src.execute("select id,root_ref,active_rev from projects"))
            require(not project.is_symlink(), "redirected project directory")
            rows = inventory(project) if project.exists() else {}
            for pid, root, rev in expected:
                require(root == "projects/" + pid and "/" not in pid and "\\" not in pid
                        and rev > 0 and rows.get(f"{pid}/project.json") is not None
                        and rows.get(f"{pid}/versions/v{rev:04d}/draft.json") is not None,
                        "project metadata or active draft missing")
                pointer = src.execute("select draft_seq,plan_sha from revisions where project_id=? and rev=?",
                                      (pid, rev)).fetchone()
                require(pointer is not None, "active revision missing")
                # Legacy rows may lack a hash. New journal rows must corroborate the committed
                # SQLite digest; never certify a torn mirror as the current draft.
                if pointer[1]:
                    d = rows[f"{pid}/versions/v{rev:04d}/draft.json"]
                    require(d[1] == pointer[1], "active draft changed or requires journal recovery")

            dbsize = src.execute("pragma page_size").fetchone()[0] * src.execute("pragma page_count").fetchone()[0]
            room(dst.parent, dbsize + sum(v[0] for v in rows.values() if v))
            with output(dst):
                (dst / "projects").mkdir()
                with contextlib.closing(sqlite3.connect(dst / DB)) as target:
                    src.backup(target)
                    require(target.execute("pragma integrity_check").fetchall() == [("ok",)], "invalid database copy")
                    target.execute("pragma journal_mode=delete")
                with (dst / DB).open("r+b") as b:
                    os.fsync(b.fileno())
                clone(project, dst / "projects", rows)
                require((inventory(project) if project.exists() else {}) == rows,
                        "project files changed during capture")
                require(inventory(dst / "projects") == rows, "incomplete external files")
                put_seal(dst, {"kind": "studio-offline-inspection-v1", "schema": 1, "projects": rows, "db": digest(dst / DB)})
    return digest(dst / SEAL)[1]


def inspect(source, destination, expected_sha):
    source, dst = independent(source, destination)
    # expected digest comes from the caller's prior capture record, never from this copy.
    require(digest(source / SEAL)[1] == expected_sha, "snapshot receipt mismatch")
    record = json.loads((source / SEAL).read_bytes())
    require(record["kind"] == "studio-offline-inspection-v1" and record["schema"] == 1,
            "unsupported recovery snapshot")
    # Derive paths exclusively from filesystem entries, not from arbitrary manifest paths.
    actual = inventory(source / "projects")
    require(actual == record["projects"] and digest(source / DB) == record["db"], "incomplete snapshot")
    room(dst.parent, record["db"][0] + sum(v[0] for v in actual.values() if v))
    with output(dst):
        clone(source, dst, {DB: record["db"], "projects": None, **{"projects/"+k:v for k,v in actual.items()}})
        # No library.sqlite, active pointer, rights restore, or running production version switch.
        put_seal(dst, {"kind": "inspection-copy-only", "source_receipt": expected_sha})


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="action", required=True)
    for act in ["capture", "inspect"]:
        s = sub.add_parser(act)
        s.add_argument("source", type=Path)
        s.add_argument("new_destination", type=Path)
        if act == "inspect":
            s.add_argument("receipt_sha256")
    a = p.parse_args()
    if a.action == "capture":
        print(snapshot(a.source, a.new_destination))
    else:
        inspect(a.source, a.new_destination, a.receipt_sha256)
