import hashlib
import sys
import tempfile
import unittest
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from verify_runtime import inspect_tree


class Runtime(unittest.TestCase):
    def test_inventory(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)/'虚构 root'
            root.mkdir()
            rows=[]
            for name in ['工具.exe','模型.bin','模型2.bin','模型3.bin','模型4.bin','模型5.bin','skill.py']:
                (root/name).write_bytes(b'abc')
                rows.append(dict(file=name,bytes=3,sha256=hashlib.sha256(b'abc').hexdigest()))
            self.assertEqual(inspect_tree(root,rows),[])
            for r in rows:
                p=root/r['file']
                p.write_bytes(b'def')
                self.assertIn(('sha256',r['file']),inspect_tree(root,rows))
                p.unlink()
                self.assertIn(('missing',r['file']),inspect_tree(root,rows))
                p.write_bytes(b'abc')
            (root/'unexpected.dll').write_bytes(b'fiction')
            self.assertIn(('unlisted','unexpected.dll'),inspect_tree(root,rows))
            with self.assertRaises(ValueError): inspect_tree(root,rows+[dict(rows[0],file=rows[0]['file'].upper())])

    def test_checked_in_speech_policy_rejects_unexpected_script_substitution(self):
        from verify_runtime import load_records, BASE
        paths={'app/speech_engine.py','skill/training-voice-producer/scripts/receipt_guard.py'}
        rows=[r for r in load_records(BASE/'resources/runtime-manifest') if r['file'] in paths]
        self.assertEqual({r['file'] for r in rows},paths)
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            for r in rows:
                path=root/r['file'];path.parent.mkdir(parents=True,exist_ok=True)
                path.write_bytes((BASE/'engines/TrainingVoiceOffline'/r['file']).read_bytes())
            self.assertEqual(inspect_tree(root,rows),[])
            for r in rows:
                path=root/r['file'];original=path.read_bytes()
                path.write_bytes(original[:-1]+bytes([original[-1]^1]))
                self.assertEqual(inspect_tree(root,rows),[('sha256',r['file'])])
                path.write_bytes(original)
            self.assertEqual(inspect_tree(root,rows),[])

    def test_release_manifest_must_match_code_pin(self):
        from verify_runtime import load_records
        with tempfile.TemporaryDirectory() as d:
            root=Path(d)
            (root/'windows-cpu.json').write_bytes(b'{"files":[]}')
            with self.assertRaisesRegex(ValueError,'trusted build'):
                load_records(root)

    def test_shipped_pins_match_both_verifiers_and_reject_one_bit_change(self):
        import re
        from verify_runtime import PINS, load_records, BASE
        manifests=BASE/'resources/runtime-manifest'
        ps=(BASE/'scripts/runtime-bootstrap.ps1').read_text(encoding='utf-8')
        ps_pins=dict(re.findall(r"'([^']+\.json)'='([a-f0-9]{64})'",ps))
        self.assertEqual(ps_pins,PINS)
        self.assertEqual(len(load_records(manifests)),27363)
        for name,digest in PINS.items():
            raw=(manifests/name).read_bytes()
            self.assertEqual(hashlib.sha256(raw).hexdigest(),digest)
            with tempfile.TemporaryDirectory() as d:
                root=Path(d)
                for n in PINS:
                    sample=(manifests/n).read_bytes()
                    if n==name:
                        sample=sample[:-1]+bytes([sample[-1]^1])
                    (root/n).write_bytes(sample)
                with self.assertRaisesRegex(ValueError,'trusted build'):
                    load_records(root)
