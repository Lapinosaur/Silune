"""Exercise the Windows watcher with real browser processes and an isolated build fixture."""
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tempfile
import time

def until(fn, timeout=40):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        value = fn()
        if value:
            return value
        time.sleep(.1)
    raise AssertionError(fn)

def verify(exe):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
        root = Path(temp)
        for folder in ("scripts", "web", "bin", "profile"):
            (root / folder).mkdir()
        script = root / "scripts" / "dev_watch.pyw"
        shutil.copyfile(Path(__file__).resolve().parents[2] / "scripts" / script.name, script)
        tools = runpy.run_path(str(script))
        source = root / "web" / "revision.ts"
        source.write_text("initial")
        target = root / "target/x86_64-pc-windows-msvc/release/silune.exe"
        target.parent.mkdir(parents=True)
        (root / "bin" / "cargo.cmd").write_text(
            '@echo off\n"' + sys.executable + '" "' + str(root / "compile.py") + '"\nexit /b %errorlevel%\n'
        )
        (root / "compile.py").write_text(
            "from pathlib import Path\n"
            "version = Path('web/revision.ts').read_bytes()\n"
            "print(version.decode())\n"
            "if version == b'broken': raise SystemExit(1)\n"
            f"Path({str(target)!r}).write_bytes(Path({str(exe)!r}).read_bytes() + version)\n"
        )
        env = dict(os.environ, PATH=str(root / "bin") + os.pathsep + os.environ["PATH"], LOCALAPPDATA=str(root / "profile"))
        watcher = subprocess.Popen([sys.executable, str(script)], env=env)
        state = root / "dist/watch"
        def pid():
            try:
                return int((state / "browser.pid").read_text())
            except (FileNotFoundError, ValueError):
                return 0
        def ready():
            return pid() and tools["window_for"](pid())
        try:
            until(ready)
            first = pid()
            subprocess.run([sys.executable, str(script)], env=env, timeout=8, check=True)
            assert pid() == first
            source.write_text("broken")
            until(lambda: "Build failed" in (state / "watch.log").read_text())
            assert pid() == first and ready()
            source.write_text("recovered")
            until(lambda: pid() != first and ready())
            assert Path((state / "latest.txt").read_text()).read_bytes().endswith(b"recovered")
            tools["user"].PostMessageW(ready(), 0x10, 0, 0)
            assert watcher.wait(15) == 0
            print("Verified single instance, failed build, recovery, live restart and manual exit.")
        finally:
            if watcher.poll() is None:
                watcher.terminate()
                watcher.wait()
            if ready():
                tools["user"].PostMessageW(ready(), 0x10, 0, 0)

if __name__ == "__main__":
    verify(Path(sys.argv[1]).resolve())
