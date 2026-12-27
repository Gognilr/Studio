import copy
import datetime
import sys
import unittest
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from candidate_assets import RIGHTS, project


class Rights(unittest.TestCase):
    def setUp(self):
        self.day=datetime.date(2026,12,26)
        self.rows=[dict(id=f'v{i}',path=f'voices/v{i}.wav',sha256=str(i)*64,
                        contract=f'fiction-{i}',revocation_revision=1,channels=['internal','customer'],valid_from='2026-01-01',
                        valid_until='2027-01-01',revocation_state='active',
                        permissions=dict.fromkeys(RIGHTS,True),transcript='do not export') for i in range(5)]
        self.rows[1]['channels']=['internal']
        self.rows[2]['permissions']['synthesis']=False
        self.rows[3]['revocation_state']='revoked'
        self.rows[4]['valid_until']='2026-12-25'
    def run_policy(self,t,required=()):
        return project(dict(schema=1,assets=self.rows),t,self.day,required)
    def test_channels(self):
        for target,expected in [('internal',['v0','v1','v2']),('customer',['v0','v2'])]:
            result=self.run_policy(target)
            self.assertEqual([x['id'] for x in result['voices']],expected)
            self.assertEqual(result['voices'][-1]['capabilities'],dict(synthesis=False,history_view=True,commercial_output=False))
            self.assertNotIn('do not export',str(result))
            self.assertIsNone(result['default_voice'])
            self.rows.reverse()
            self.assertEqual(self.run_policy(target),result)
    def test_reject(self):
        with self.assertRaises(ValueError): self.run_policy('other')
        with self.assertRaises(ValueError): self.run_policy('customer',['v1'])
        r=copy.deepcopy(self.rows[0]);self.rows.append(r)
        with self.assertRaises(ValueError): self.run_policy('internal')
        r.update(id='other',sha256='a'*64)
        with self.assertRaises(ValueError): self.run_policy('internal')
