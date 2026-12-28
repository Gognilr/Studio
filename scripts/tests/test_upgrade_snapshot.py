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


    def reference_fixture(self):
        import json
        import hashlib
        deck = self.data/"decks/deck-demo"
        (deck/"slides").mkdir(parents=True)
        (deck/"source.pptx").write_bytes(b"synthetic path-level unit; not a PPTX")
        size, source_sha = s.digest(deck/"source.pptx")
        self.draft.write_bytes(json.dumps({"page_count":2,"source_sha256":source_sha,"units":[]},
                                          separators=(",",":")).encode())
        dh = s.digest(self.draft)[1]
        self.db.execute("update revisions set plan_sha=?",(dh,)); self.db.commit()
        im = b"synthetic index fixture; native decode is tested separately"
        h = hashlib.sha256(im).hexdigest()
        manual = deck/"slides"/("manual_001_"+h+".png"); manual.write_bytes(im)
        (deck/"source.index.json").write_text(json.dumps({"snapshot":{"original_name":"sample.pptx","snapshot_path":"","sha256":source_sha,"bytes":size},
            "page_count":2,"slides":[{"page":i,"slide_id":100+i,"title":"","body_text":"","source_notes":"",
                "has_chart":False,"has_staticized_animation":False,"missing_image":True} for i in (1,2)]}))
        editor = self.draft.parent/"editor.seq1.json"
        editor.write_text(json.dumps({"project_id":"demo","revision":1,"seq":1,"draft_sha":dh,
                                      "workspace":{"source_slug":"deck-demo","slide_images":{"1":h},"last_step":"script",
                                                   "teaching_style":"practical","reviewed_ids":[],"annotations":[]}}))
        return deck, manual, editor

    def test_only_referenced_assets_and_truthful_missing_pages(self):
        deck, manual, _ = self.reference_fixture()
        (deck/"unrelated.bin").write_bytes(b"not bound")
        sha=s.snapshot(self.data,self.dest); out=self.root/"independent"
        scope=s.inspect(self.dest,out,sha)
        self.assertEqual(scope["revisions"][0]["missing_pages"],[2])
        self.assertEqual((out/manual.relative_to(self.data)).read_bytes(),manual.read_bytes())
        self.assertFalse((out/(deck/"unrelated.bin").relative_to(self.data)).exists())
        self.assertFalse(scope["activation"])

    def test_bad_manual_hash_before_capture(self):
        _, manual, _ = self.reference_fixture()
        manual.write_bytes(b"changed bytes")
        with self.assertRaisesRegex(ValueError,"hash mismatch"): s.snapshot(self.data,self.dest)
        self.assertFalse(self.dest.exists())

    def test_absent_production_checkpoint_is_not_success(self):
        self.reference_fixture()
        (self.data/"productions/demo").mkdir(parents=True)
        with self.assertRaisesRegex(ValueError,"no usable production checkpoint"):
            s.snapshot(self.data,self.dest)
        self.assertFalse(self.dest.exists())

    def test_reject_mismatched_workspace_identity(self):
        import json
        _,_,editor=self.reference_fixture()
        record=json.loads(editor.read_bytes());record["seq"]=2;editor.write_text(json.dumps(record))
        with self.assertRaisesRegex(ValueError,"sequence"): s.snapshot(self.data,self.dest)
        self.assertFalse(self.dest.exists())

    def test_independent_inspection_rejects_missing_deck(self):
        _, manual, _ = self.reference_fixture()
        sha=s.snapshot(self.data,self.dest)
        (self.dest/manual.relative_to(self.data)).unlink()
        with self.assertRaises((OSError,ValueError)): s.inspect(self.dest,self.root/"other",sha)
        self.assertFalse((self.root/"other").exists())

    def test_native_deck_index_boundaries_and_field_errors(self):
        import copy
        import json
        from snapshot_references import deck_pages
        deck, _, _ = self.reference_fixture()
        original = json.loads((deck/"source.index.json").read_bytes())
        draft = json.loads(self.draft.read_bytes())
        size, sha = s.digest(deck/"source.pptx")
        def edited(path, value):
            obj = copy.deepcopy(original)
            target = obj
            for k in path[:-1]: target = target[k]
            if value is missing: del target[path[-1]]
            else: target[path[-1]]=value
            return obj
        missing = object()
        for path, values in [
            (("snapshot","original_name"),[missing,None,False]),
            (("snapshot","snapshot_path"),[missing,None,{}]),
            (("snapshot","bytes"),[missing,-1,True,1.25,2**64]),
            (("page_count",),[None,True,"2",0,-1,2**32]),
            (("slides",1,"slide_id"),[missing,-1,0,False,True,2**32,101]),
            (("slides",1,"page"),[None,-1,0,1,2**32]),
            (("slides",0,"page"),[True]),
            (("slides",0,"title"),[missing,None,2]),
            (("slides",0,"body_text"),[missing,None]),
            (("slides",1,"source_notes"),[missing,{}]),
            (("slides",1,"has_chart"),[missing,0,"false"]),
            (("slides",0,"missing_image"),[None,1]),
            (("slides",0,"has_staticized_animation"),[missing,0]),
        ]:
            label = ".".join(str(k) for k in path if isinstance(k,str))
            for value in values:
                with self.subTest(path=path,value=value):
                    with self.assertRaises(ValueError) as caught:
                        deck_pages(edited(path,value),draft,sha,size)
                    self.assertIn(label.split(".")[-1],str(caught.exception))
        for dim in ([False,2], [-1,2], [1,2**32], [1], {}, "size"):
            with self.subTest(dim=dim), self.assertRaisesRegex(ValueError,"slide_size"):
                deck_pages({**original,"slide_size":dim},draft,sha,size)
        for allowed in (1,2**32-1):
            ix = edited(("slides",1,"slide_id"),allowed)
            ix["slide_size"]=[0,2**32-1]
            ix["slides"][0]["image_data_url"]=None
            self.assertEqual(deck_pages(ix,draft,sha,size)["2"], allowed)
        with self.assertRaisesRegex(ValueError,"image_data_url"):
            deck_pages({**original,"slides":[{**original["slides"][0],"image_data_url":[]},original["slides"][1]]},draft,sha,size)

    def test_json_fields_must_be_readable_by_rust_not_coerced_by_python(self):
        import json
        deck,_,_=self.reference_fixture()
        idx=deck/"source.index.json";good=idx.read_bytes()
        for what,data in [
                ("UTF-16",good.decode().encode("utf-16")),
                ("duplicate field",good.replace(b'"original_name":',b'"original_name":"duplicate","original_name":')),
                ("invalid string scalar",good.replace(b'sample.pptx',b'bad'+bytes([92])+b'ud800name')),
                ("NaN",good.replace(b'"missing_image": true',b'"missing_image": NaN'))]:
            with self.subTest(what=what):
                self.assertNotEqual(good,data)
                idx.write_bytes(data)
                destination=self.root/what
                with self.assertRaises(ValueError): s.snapshot(self.data,destination)
                self.assertFalse(destination.exists())

    def test_interrupted_editor_requires_canonical_resave_not_implicit_empty(self):
        import json
        _,_,editor=self.reference_fixture()
        raw=editor.read_bytes(); editor.unlink()
        previous=editor.with_name("editor.seq0.json"); previous.write_bytes(raw)
        with self.assertRaisesRegex(ValueError,"finish saving"):
            s.snapshot(self.data,self.dest)
        self.assertFalse(self.dest.exists())
        previous.unlink()
        slot=editor.with_name("editor.recovery.slot1.json")
        slot.write_text(json.dumps([{}, "0"*64, "{}"]))
        with self.assertRaisesRegex(ValueError,"finish saving"):
            s.snapshot(self.data,self.dest)
        self.assertFalse(self.dest.exists())
        editor.write_bytes(raw)
        sha=s.snapshot(self.data,self.dest)
        scope=s.inspect(self.dest,self.root/"out",sha)
        self.assertEqual(scope["revisions"][0]["source"],"deck-demo")
        self.assertEqual(scope["grants_and_signoff"],"not restored")

    def test_unbound_draft_with_explicitly_cleared_edit_slot_is_compatible(self):
        self.draft.with_name("editor.recovery.slot1.json").write_text("null")
        sha=s.snapshot(self.data,self.dest)
        self.assertEqual(s.inspect(self.dest,self.root/"out",sha)["revisions"][0]["source"],"no saved workspace")

    def test_reject_non_native_editor_and_page_references(self):
        import copy
        import json
        deck,_,editor=self.reference_fixture()
        doc=json.loads(editor.read_bytes())
        for key,value in [("last_unit","missing-unit"),("last_step","typo"),("slide_images",None),
                          ("reviewed_ids",["foreign"]),("model_sources",{"foreign":"not a request:P1"}),
                          ("annotations",[{"id":"a","page":False,"unitId":"z"}])]:
            with self.subTest(field=key):
                bad=copy.deepcopy(doc); bad["workspace"][key]=value; editor.write_text(json.dumps(bad))
                with self.assertRaisesRegex(ValueError,"workspace reference"): s.snapshot(self.data,self.dest)
                self.assertFalse(self.dest.exists())
        editor.write_text(json.dumps({**doc,"seq":True}))
        with self.assertRaisesRegex(ValueError,"sequence"): s.snapshot(self.data,self.dest)
        editor.write_text(json.dumps(doc))
        source=json.loads((deck/"source.index.json").read_bytes())
        source["slides"][0]["slide_id"]=1
        (deck/"source.index.json").write_text(json.dumps(source))
        (deck/"native.images.json").write_text(json.dumps({"source_sha256":source["snapshot"]["sha256"],
            "pages":{"1":[True,"0"*64]}}))
        with self.assertRaisesRegex(ValueError,"native slide identity"): s.snapshot(self.data,self.dest)

    def test_v1_only_limited_inspection(self):
        rows=s.inventory(self.data/"projects")
        self.dest.mkdir(); (self.dest/"projects").mkdir()
        s.clone(self.data/"projects",self.dest/"projects",rows)
        with contextlib.closing(sqlite3.connect(self.dest/s.DB)) as copy: self.db.backup(copy)
        s.put_seal(self.dest,{"kind":"studio-offline-inspection-v1","schema":1,
                              "projects":rows,"db":s.digest(self.dest/s.DB)})
        result=s.inspect(self.dest,self.root/"legacy",s.digest(self.dest/s.SEAL)[1])
        self.assertIn("NOT verified",result["legacy"])
        self.assertFalse(result["activation"])



if __name__ == "__main__": unittest.main()
