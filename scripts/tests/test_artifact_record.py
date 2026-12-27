import datetime
import hashlib
import json
import tempfile
import unittest
from pathlib import Path
from test_model_sources import fixture
from verify_artifact import verify


class ReverseAudit(unittest.TestCase):
    def test_frozen_fictional_record_only(self):
        with tempfile.TemporaryDirectory() as d:
            p=Path(d)
            c=fixture(p,'code','fictional-code');c['next']='reconcile frozen fixture'
            rows=[dict(file=f.name,sha256=hashlib.sha256(f.read_bytes()).hexdigest(),bytes=f.stat().st_size,owner=c['id']) for f in p.iterdir()]
            descriptor=json.dumps(dict(schema=1,target='customer',files=rows,components=[c])).encode()
            pin={'sha256':hashlib.sha256(descriptor).hexdigest(),'signing_receipt':'fictional-test-only-not-a-real-signature'}
            check=lambda record,trust:verify(p,'customer',record,trust,dict(schema=1,assets=[]),datetime.date(2026,12,26))
            trust={'targets':{'customer':pin}}
            self.assertFalse(check(descriptor,trust))
            with self.assertRaises(ValueError):check(descriptor,{'targets':{}})
            with self.assertRaises(ValueError):check(descriptor+b' ',trust)
            (p/'unexpected.dll').write_bytes(b'not-executable')
            self.assertTrue(check(descriptor,trust))
