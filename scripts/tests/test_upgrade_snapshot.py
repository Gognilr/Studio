import contextlib
import pathlib
import sqlite3
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
import upgrade_snapshot as s


class Snapshot(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = pathlib.Path(self.tmp.name)
        self.data = self.root / "源 稿"
        self.draft = self.data / "projects/demo/versions/v0001/draft.json"
        self.draft.parent.mkdir(parents=True)
        self.draft.write_text("old")
        (self.data / "projects/demo/project.json").write_text("{}")
        self.pic = self.data / "projects/demo/page.png"
        self.pic.write_bytes(b"fictional page bytes")
        self.db = sqlite3.connect(self.data / "library.sqlite")
        self.addCleanup(self.db.close)
        self.db.execute("pragma journal_mode=wal")
        self.db.executescript("create table schema_meta(id,schema_version);insert into schema_meta values(1,1);create table projects(id,root_ref,active_rev);insert into projects values('demo','projects/demo',1);create table revisions(project_id,rev,draft_seq,plan_sha);create table flags(n);insert into flags values(17);")
        self.db.execute("insert into revisions values(?,?,?,?)",("demo",1,1,s.digest(self.draft)[1])); self.db.commit()
        self.dest = self.root / "备份"

    def test_wal_and_external_recovery_keeps_new_changes(self):
        sha = s.snapshot(self.data,self.dest)
        self.draft.write_text("new")
        self.db.execute("update flags set n=99"); self.db.commit()
        recover = self.root / "核对"
        s.inspect(self.dest,recover,sha)
        self.assertFalse((recover/"library.sqlite").exists())
        self.assertEqual((recover/"projects/demo/versions/v0001/draft.json").read_text(),"old")
        with contextlib.closing(sqlite3.connect((recover/s.DB).as_uri()+"?mode=ro",uri=True)) as copy:
            self.assertEqual(copy.execute("select * from flags").fetchone(),(17,))
        self.assertEqual(self.db.execute("select * from flags").fetchone(),(99,))
        self.assertEqual(self.draft.read_text(),"new")
        with self.assertRaises(ValueError): s.inspect(self.dest,recover,sha)

    def test_missing_external_refuses_without_destination(self):
        sha=s.snapshot(self.data,self.dest)
        (self.dest/"projects/demo/page.png").unlink()
        with self.assertRaises(ValueError): s.inspect(self.dest,self.root/"out",sha)
        self.assertFalse((self.root/"out").exists())

    def test_db_lock_abort(self):
        self.db.execute("begin immediate")
        with self.assertRaises(sqlite3.OperationalError): s.snapshot(self.data,self.dest)
        self.assertFalse(self.dest.exists())

    def test_future_schema_refused(self):
        self.db.execute("update schema_meta set schema_version=2"); self.db.commit()
        with self.assertRaises(ValueError): s.snapshot(self.data,self.dest)
        self.assertEqual(self.db.execute("select schema_version from schema_meta").fetchone(),(2,))

    def test_torn_mirror_refused(self):
        self.draft.write_text("new uncommitted bytes")
        with self.assertRaisesRegex(ValueError,"journal recovery"): s.snapshot(self.data,self.dest)
        self.assertFalse(self.dest.exists())

    def test_missing_active_draft(self):
        self.draft.unlink()
        with self.assertRaises(ValueError): s.snapshot(self.data,self.dest)

    def test_interruption_does_not_seal(self):
        with mock.patch.object(s,"clone",side_effect=OSError("simulated interrupted copy")):
            with self.assertRaises(OSError): s.snapshot(self.data,self.dest)
        self.assertFalse((self.dest/s.SEAL).exists())
        with self.assertRaises((ValueError,OSError)): s.inspect(self.dest,self.root/"out","0"*64)
        self.assertFalse((self.root/"out").exists())

    def test_low_space(self):
        with mock.patch.object(s.shutil,"disk_usage",return_value=mock.Mock(free=1)):
            with self.assertRaisesRegex(ValueError,"space"): s.snapshot(self.data,self.dest)
        self.assertFalse(self.dest.exists())

    def test_nested_and_overwrite_refused(self):
        with self.assertRaises(ValueError): s.snapshot(self.data,self.data/"unsafe")
        self.dest.mkdir()
        with self.assertRaises(ValueError): s.snapshot(self.data,self.dest)


if __name__ == "__main__": unittest.main()
