import hashlib
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

class UserState(unittest.TestCase):
    def test_normal_launcher_preserves_isolated_install_bytecode_policy(self):
        import re
        launcher=Path(__file__).resolve().parents[2]/'engines/TrainingVoiceOffline/launch.cmd'
        raw=launcher.read_bytes()
        self.assertRegex(raw,rb'(?m)^"%~dp0runtime\\python\\python\.exe" -I -B "%~dp0app\\cli\.py" %\*\r?$')
        # Check the actual command flags, not PYTHONDONTWRITEBYTECODE: -I ignores env.
        with tempfile.TemporaryDirectory() as d:
            root=Path(d)
            (root/'fresh_module.py').write_text('value=7',encoding='utf8')
            flags=re.search(rb'python\.exe" (-I -B) ',raw).group(1).decode().split()
            code="import sys;sys.path.insert(0,sys.argv[1]);import fresh_module;assert sys.dont_write_bytecode and fresh_module.value==7"
            cmd=[sys.executable,*flags,'-c',code,str(root)]
            result=subprocess.run(cmd,capture_output=True)
            self.assertEqual(result.returncode,0,result.stderr)
            self.assertEqual(sorted(p.name for p in root.iterdir()),['fresh_module.py'])

    def test_real_report_writer_no_install_mutation(self):
        app=Path(__file__).resolve().parents[2]/'engines/TrainingVoiceOffline/app'
        with tempfile.TemporaryDirectory() as d:
            root=Path(d)/'只读 安装';script=root/'app';script.mkdir(parents=True)
            # Two Studio-owned scripts only; no models, speaker or audio used.
            for n in ('cli.py','speech_engine.py'):(script/n).write_bytes((app/n).read_bytes())
            stale=root/'selftest_result.json';stale.write_text('{"status":"PASSED","old":true}')
            def snap():return {str(p.relative_to(root)):hashlib.sha256(p.read_bytes()).hexdigest() for p in root.rglob('*') if p.is_file()}
            initial=snap();user=Path(d)/'test-user'
            env=dict(os.environ,LOCALAPPDATA=str(user))
            for i in [1,2]:
                cmd="import sys;sys.path.insert(0,sys.argv[1]);import cli;cli.publish_selftest({'synthetic':int(sys.argv[2])})"
                done=subprocess.run([sys.executable,'-I','-B','-c',cmd,str(script),str(i)],cwd=d,env=env,capture_output=True)
                self.assertEqual(done.returncode,0,done.stderr)
                self.assertEqual(json.loads((user/'Studio/diagnostics/selftest_result.json').read_text()),{'synthetic':i})
                self.assertEqual(snap(),initial)
            # Standalone CLI from another CWD must fail despite an old success record.
            fail=subprocess.run([sys.executable,'-I','-B',str(script/'cli.py'),'selftest'],cwd=d,env=env,capture_output=True)
            self.assertNotEqual(fail.returncode,0);self.assertEqual(snap(),initial)
