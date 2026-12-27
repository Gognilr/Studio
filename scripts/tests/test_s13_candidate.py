import copy, hashlib, importlib.util, json, tempfile, unittest
from pathlib import Path
from unittest.mock import patch
spec=importlib.util.spec_from_file_location("s13",Path(__file__).resolve().parents[1]/"candidate_identity.py")
s=importlib.util.module_from_spec(spec);spec.loader.exec_module(s)
class Identity(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory();self.addCleanup(self.tmp.cleanup)
        self.p=Path(self.tmp.name);self.e=self.p/"studio-desktop.exe";self.man=self.p/"private.json"
        self.e.write_bytes(b"MZ"+b"x"*58+(64).to_bytes(4,"little")+b"PE\0\0"+b"fictional")
        cfg=self.p/"desktop/src-tauri/tauri.conf.json";cfg.parent.mkdir(parents=True);cfg.write_text('{"version":"0.1.0"}')
        self.state={"head":"fictional-h","tree":"fictional-tree","locks":{"Cargo.lock":"fictional-lock"}}
        self.d={"schema":1,"scope":"private-engineering-only","source":copy.deepcopy(self.state),
                "exe":{"bytes":self.e.stat().st_size,"sha256":s.digest(self.e)},"services":[],"releaseVersion":"0.1.0",
                "build":"--locked --offline --release -p studio-desktop --features tauri/custom-protocol",
                "experiments":{"formalWorker":False,"voiceLayers":False,"courseIndex":False,"frameLease":False}}
    def runcheck(self,expected=None):
        self.man.write_text(json.dumps(self.d));expected=expected or s.digest(self.man)
        with patch.object(s,"source",return_value=self.state):
            return s.verify(self.man,expected,self.p,self.e)
    def test_synthetic_only(self):self.assertEqual("0.1.0",self.runcheck())
    def test_wrong_digest(self):
        with self.assertRaises(ValueError):self.runcheck("0"*64)
    def test_mutations(self):
        orig=copy.deepcopy(self.d)
        for key,new in [("source",{}),("services",["external"]),("scope","customer"),("experiments",{}),("releaseVersion","0.2"),("exe",{}),("build","debug"),("schema",0)]:
            with self.subTest(key=key):
                self.d=copy.deepcopy(orig);self.d[key]=new
                with self.assertRaises(ValueError):self.runcheck()
    def test_tampered_program(self):
        self.e.write_bytes(b"no");self.assertRaises(ValueError,self.runcheck)
    def test_forged_nonpe(self):
        self.e.write_bytes(b"no");self.d["exe"]={"bytes":2,"sha256":s.digest(self.e)};self.assertRaises(ValueError,self.runcheck)
    def test_missing_program(self):
        self.e.unlink();self.assertRaises(OSError,self.runcheck)
    def test_symlink(self):
        other=self.p/"other";self.e.rename(other)
        try:self.e.symlink_to(other)
        except OSError:self.skipTest("OS does not permit fixture links")
        self.assertRaises(ValueError,self.runcheck)
if __name__=="__main__":unittest.main()
