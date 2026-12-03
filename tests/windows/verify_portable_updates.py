"""Exercise the packaged update helper on disposable Windows installations."""
import argparse
import ctypes
from contextlib import closing, contextmanager
import hashlib
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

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


def verify_deferred_launch(executable, root, candidate, *, manual=False):
    install = root / ("manual-launch" if manual else "normal-launch")
    cache = install / ".silune-update"
    cache.mkdir(parents=True)
    target = install / "Silune.exe"
    shutil.copyfile(executable, target)
    sha256 = hashlib.sha256(candidate).hexdigest()
    (cache / f"pending-{sha256}.exe").write_bytes(candidate)
    local = root / ("manual-profile" if manual else "isolated-profile")
    library = local / "AerisPrototype" / "library.sqlite"
    library.parent.mkdir(parents=True)
    with closing(sqlite3.connect(library)) as db:
        db.execute("CREATE TABLE portable_update_stage(installation TEXT PRIMARY KEY COLLATE NOCASE, "
                   "tag TEXT NOT NULL, sha256 TEXT NOT NULL)")
        db.execute("INSERT INTO portable_update_stage VALUES(?,?,?)", (str(target), "v9.0.0", sha256))
        if manual:
            db.execute("CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL)")
            db.execute("INSERT INTO desktop_settings VALUES('updates.automatic',0)")
            db.execute("CREATE TABLE portable_update_feed(installation TEXT PRIMARY KEY COLLATE NOCASE,"
                       "checked_at INTEGER NOT NULL,tag TEXT NOT NULL,notes TEXT NOT NULL,install_tag TEXT NOT NULL)")
            db.execute("INSERT INTO portable_update_feed VALUES(?,unixepoch(),'v9.0.0','','v9.0.0')", (str(target),))
        db.commit()
    env = dict(os.environ, LOCALAPPDATA=str(local))
    with subprocess.Popen([target], env=env) as browser:
        try:
            assert browser.wait(timeout=15) == 0
        finally:
            if browser.poll() is None:
                browser.terminate()
    wait(lambda: (cache / "previous.exe").is_file() and not (cache / "installing").exists()
         and target.read_bytes() == candidate and not (cache / f"pending-{sha256}.exe").exists())
    assert (cache / "previous.exe").read_bytes() == executable.read_bytes()
    with closing(sqlite3.connect(library)) as db:
        assert db.execute("SELECT COUNT(*) FROM portable_update_stage").fetchone() == (0,)
        assert db.execute("SELECT attempted_tag FROM portable_update_status").fetchone() == ("v9.0.0",)
    time.sleep(1)


@contextmanager
def visible_browser(target, local, *args):
    from ctypes import wintypes
    with subprocess.Popen([target, *args], env=dict(os.environ, LOCALAPPDATA=str(local))) as proc:
        found = []
        @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
        def visit(hwnd, _):
            owner = wintypes.DWORD()
            ctypes.windll.user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
            name = ctypes.create_unicode_buffer(64)
            ctypes.windll.user32.GetClassNameW(hwnd, name, len(name))
            if owner.value == proc.pid and name.value == "AerisPrototypeWindow" and ctypes.windll.user32.IsWindowVisible(hwnd):
                found.append(hwnd)
            return True
        def visible():
            ctypes.windll.user32.EnumWindows(visit, 0)
            return found
        try:
            wait(visible, 25)
            yield proc, found[0]
        finally:
            if proc.poll() is None:
                if found:
                    ctypes.windll.user32.PostMessageW(found[0], 0x10, 0, 0)
                try:
                    proc.wait(timeout=8)
                except subprocess.TimeoutExpired:
                    proc.terminate()


def verify_active_peer(executable, root, candidate):
    copy = root / "peer-install" / "Silune.exe"
    copy.parent.mkdir()
    shutil.copyfile(executable, copy)
    local = root / "peer-profile"
    library = local / "AerisPrototype" / "library.sqlite"
    library.parent.mkdir(parents=True)
    with closing(sqlite3.connect(library)) as db:
        db.execute("CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL)")
        db.execute("INSERT INTO desktop_settings VALUES('updates.automatic',0)")
        db.commit()
    visits = []
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            visits.append(self.path)
            body = b"<title>Update test</title><script>setInterval(()=>fetch('/heartbeat'),250)</script>"
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(body)
        def log_message(self, *args):
            pass
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    url = f"http://127.0.0.1:{server.server_port}"
    try:
        with visible_browser(copy, local, "--open-full", url + "/first") as (first, hwnd):
            with visible_browser(copy, local, "--open-full", url + "/second") as (second, _):
                wait(lambda: "/second" in visits)
                ctypes.windll.user32.PostMessageW(hwnd, 0x10, 0, 0)
                first.wait(timeout=10)
                sha256 = hashlib.sha256(candidate).hexdigest()
                cache = copy.parent / ".silune-update"
                cache.mkdir(exist_ok=True)
                (cache / f"pending-{sha256}.exe").write_bytes(candidate)
                with closing(sqlite3.connect(library)) as db:
                    db.execute("UPDATE desktop_settings SET value=1 WHERE key='updates.automatic'")
                    db.execute("INSERT OR REPLACE INTO portable_update_status(installation,last_check) VALUES(?,unixepoch())", (str(copy),))
                    db.execute("INSERT INTO portable_update_stage VALUES(?,?,?)", (str(copy), "v9.0.0", sha256))
                    db.commit()
                with visible_browser(copy, local):
                    tick = visits.count("/heartbeat")
                    wait(lambda: visits.count("/heartbeat") > tick)
                    assert second.poll() is None and copy.read_bytes() == executable.read_bytes()
                    assert not (cache / "previous.exe").exists()
                    with closing(sqlite3.connect(library)) as db:
                        assert db.execute("SELECT tag FROM portable_update_stage").fetchone() == ("v9.0.0",)
    finally:
        server.shutdown()
        server.server_close()
    time.sleep(1)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("executable", type=Path)
    parser.add_argument("--report", type=Path)
    parser.add_argument("--verify-peer", action="store_true", help="Exercise multiple live WebView2 windows")
    args = parser.parse_args()
    checks = {"executable_sha256": hashlib.sha256(args.executable.read_bytes()).hexdigest()}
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
        verify_deferred_launch(args.executable.resolve(), root, binaries["new"])
        checks["verified_stage_installed_on_ordinary_launch"] = True
        verify_deferred_launch(args.executable.resolve(), root, binaries["new"], manual=True)
        checks["explicit_install_survives_disabled_automatic_installation"] = True
        if args.verify_peer:
            verify_active_peer(args.executable.resolve(), root, binaries["new"])
            checks["active_peer_survives_reopened_first_slot"] = True
    text = json.dumps(checks, indent=2)
    if args.report:
        args.report.write_text(text + "\n", encoding="utf-8")
    print(text)


if __name__ == "__main__":
    main()
