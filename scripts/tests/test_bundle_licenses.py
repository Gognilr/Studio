import tempfile
import unittest
from pathlib import Path
from test_model_sources import fixture,gaps


class Bundle(unittest.TestCase):
    def test_two_codecs(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d)
            g=fixture(root,'codec','external');p=fixture(root,'codec','wheel')
            for t in ('internal','customer'):
                self.assertFalse(gaps(g,t,root));self.assertFalse(gaps(p,t,root))
                for k in ('notice','binary','corresponding_source','x264','x265','build_recipe'):
                    f=root/p['proof'][k]['path']; old=f.read_bytes()
                    f.write_bytes(bytes(len(old)));self.assertTrue(gaps(p,t,root))
                    f.unlink();self.assertTrue(gaps(p,t,root));f.write_bytes(old)
                    self.assertFalse(gaps(g,t,root))
            p['targets']=['internal']
            self.assertTrue(gaps(p,'customer',root));self.assertFalse(gaps(p,'internal',root))

from bundle_provenance import artifact_findings
import hashlib


class OfflineArtifact(unittest.TestCase):
    def test_extracted_artifact(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d)/'虚构候选';root.mkdir()
            comps=[fixture(root,k,k+suffix) for k,suffix in [('codec','-gyan'),('codec','-pyav'),('conversion','-model')]]
            for c in comps:c['next']='restore signed evidence'
            voice='resources/voices/fixture.wav'
            p=root/voice;p.parent.mkdir(parents=True);p.write_bytes(b'fiction only')
            approved={'voices':[{'path':voice,'sha256':hashlib.sha256(p.read_bytes()).hexdigest()}]}
            rows=[dict(file=x.relative_to(root).as_posix(),bytes=x.stat().st_size,sha256=hashlib.sha256(x.read_bytes()).hexdigest()) for x in root.rglob('*') if x.is_file()]
            check=lambda v:artifact_findings(root,rows,comps,'customer',v)
            self.assertEqual(check(approved),[])
            self.assertIn(voice,str(check({'voices':[]})))
            extra=root/'internal_only.dll';extra.write_bytes(b'fixture')
            self.assertIn('internal_only.dll',str(check(approved)))
            extra.unlink()
            for c in comps:
                for role in ('notice','corresponding_source','converted_weight','build_recipe'):
                    if role not in c['proof']:continue
                    f=root/c['proof'][role]['path']; orig=f.read_bytes();f.write_bytes(bytes(len(orig)))
                    self.assertTrue(check(approved));f.unlink();self.assertTrue(check(approved));f.write_bytes(orig)
            self.assertFalse(check(approved))
