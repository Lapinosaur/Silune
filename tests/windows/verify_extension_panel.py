"""Run the production extension-panel smoke on an isolated Windows desktop."""
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from verify_meet_call_window import Child, u
def run(executable,report):
    desktop_name=f'Search-ExtensionPanel-{os.getpid()}'
    desktop=u.CreateDesktopW(desktop_name,None,None,0,0x01ff,None)
    if not desktop: raise RuntimeError('Could not create the fixture desktop')
    try:
        with TemporaryDirectory(prefix='Search-Panel-',ignore_cleanup_errors=True) as tmp:
            env=dict(os.environ,LOCALAPPDATA=tmp,AERIS_SMOKE_EXTENSION_PANEL='1')
            child=Child([str(executable),'--smoke-test',str(report)],env,desktop_name)
            try:child.wait(75)
            except subprocess.TimeoutExpired:child.terminate();raise
        result=json.loads(report.read_text())
        if not result['passed']: raise AssertionError(result)
    finally:u.CloseDesktop(desktop)
if __name__=='__main__': run(Path(sys.argv[1]).resolve(),Path(sys.argv[2]).resolve())
