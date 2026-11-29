"""Exercise the packaged update helper on disposable Windows installations."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

FIXTURE = r'''
#![windows_subsystem = "windows"]
use std::{env,fs,thread,time::Duration};
const BUILD: &str = env!("SILUNE_TEST_FIXTURE_VERSION");
fn main() {
    let exe=env::current_exe().unwrap();
    let home=exe.parent().unwrap();
    if let Ok(token)=env::var("SILUNE_UPDATE_HEALTH_TOKEN") {
        if BUILD == "new" && !home.join("simulate-failure").exists() {
            let _=fs::write(home.join(".silune-update").join(format!("ready-{token}")), b"ready");
            thread::sleep(Duration::from_millis(800));
        }
    } else {
        fs::write(home.join("normal-start"), BUILD).unwrap();
    }
}
'''


def wait(predicate, timeout=12):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if predicate():
            return
        time.sleep(0.05)
    raise RuntimeError("Timed out waiting for the installer transaction")


def verify(executable, root, original, candidate, case):
    instance = root / case
    cache = instance / ".silune-update"
    cache.mkdir(parents=True)
    helper = cache / "Silune.Update.exe"
    shutil.copyfile(executable, helper)
    target = instance / "Silune.exe"
    target.write_bytes(original)
    sha256 = hashlib.sha256(candidate).hexdigest()
    staged = cache / "pending.exe"
    staged.write_bytes(candidate)
    journal = cache / "installing"
    if case in ("interrupted", "direct_recovery"):
        (cache / "previous.exe").write_bytes(original)
        target.write_bytes(candidate)
        journal.write_text("interrupted", encoding="ascii")
    if case == "rollback":
        (instance / "simulate-failure").touch()
    if case == "tampering":
        staged.write_bytes(candidate + b"tampered")
    # The updater must wait until the old process exits before touching the target.
    parent = subprocess.Popen([os.sys.executable, "-c", "import time; time.sleep(0.3)"])
    mode = "--recover-update" if case == "interrupted" else "--install-update"
    args = [] if case == "direct_recovery" else [mode, str(parent.pid), sha256]
    process = subprocess.Popen([helper, *args])
    try:
        parent.wait(timeout=2)
        if case == "tampering":
            # The GUI helper presents the integrity error in a native error dialog.
            from ctypes import WINFUNCTYPE, windll, byref, c_bool, c_void_p, c_long
            def dialog_visible():
                matches = []
                @WINFUNCTYPE(c_bool, c_void_p, c_long)
                def visit(hwnd, _):
                    owner = c_long()
                    windll.user32.GetWindowThreadProcessId(hwnd, byref(owner))
                    if owner.value == process.pid and windll.user32.IsWindowVisible(hwnd):
                        matches.append(hwnd)
                    return True
                windll.user32.EnumWindows(visit, 0)
                return bool(matches)
            wait(dialog_visible)
            assert target.read_bytes() == original and not journal.exists()
        elif case == "success":
            assert process.wait(timeout=12) == 0
            assert target.read_bytes() == candidate
            assert (cache / "previous.exe").read_bytes() == original
            assert not journal.exists() and not staged.exists()
        else:
            wait(lambda: (instance / "normal-start").exists())
            assert (instance / "normal-start").read_text() == "old"
            assert target.read_bytes() == original and not journal.exists()
    finally:
        if process.poll() is None:
            process.terminate()
        process.wait(timeout=4)
        # The healthy fixture exits shortly after acknowledging its first window.
        if case == "success":
            time.sleep(1)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("executable", type=Path)
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    checks = {}
    with tempfile.TemporaryDirectory(prefix="Silune-Update-Test-") as folder:
        root = Path(folder)
        source = root / "fixture.rs"
        source.write_text(FIXTURE, encoding="utf-8")
        binaries = {}
        for version in ("old", "new"):
            fixture = root / f"{version}.exe"
            subprocess.run(["rustc", str(source), "-o", str(fixture)], check=True,
                           env=dict(os.environ, SILUNE_TEST_FIXTURE_VERSION=version))
            binaries[version] = fixture.read_bytes()
        assert binaries["old"] != binaries["new"]
        for case in ("success", "rollback", "interrupted", "direct_recovery", "tampering"):
            verify(args.executable.resolve(), root, binaries["old"], binaries["new"], case)
            checks[case] = True
    text = json.dumps(checks, indent=2)
    if args.report:
        args.report.write_text(text + "\n", encoding="utf-8")
    print(text)


if __name__ == "__main__":
    main()
