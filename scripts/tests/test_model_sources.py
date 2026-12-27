import hashlib
import sys
import tempfile
import unittest
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from bundle_provenance import REQUIRED,gaps


def fixture(root,kind,name):
    row={'id':name,'kind':kind,'targets':['internal','customer'],'proof':{}}
    for role in REQUIRED[kind]:
        data=('synthetic '+name+' '+role).encode();path=name+'-'+role
        (root/path).write_bytes(data)
        row['proof'][role]=dict(path=path,bytes=len(data),sha256=hashlib.sha256(data).hexdigest())
    return row


class Model(unittest.TestCase):
    def test_separate_obligations(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d)
            for kind in ('code','weight','conversion','dictionary'):
                row=fixture(root,kind,kind)
                for t in ('internal','customer'):
                    self.assertFalse(gaps(row,t,root))
                    for role in REQUIRED[kind]:
                        record=row['proof'].pop(role)
                        self.assertTrue(gaps(row,t,root))
                        row['proof'][role]=record
                        file=root/record['path'];old=file.read_bytes()
                        file.write_bytes(bytes(len(old)))
                        self.assertTrue(gaps(row,t,root))
                        file.write_bytes(old)
            row=fixture(root,'dictionary','zip')
            row['proof']['expanded_member']=row['proof']['archive']
            self.assertTrue(gaps(row,'customer',root))
            other=fixture(root,'conversion','independent')
            self.assertFalse(gaps(other,'customer',root))
