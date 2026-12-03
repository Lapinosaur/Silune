"""Exercise an available portable update and its in-flight notice on a temporary installation."""

import ctypes
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import shutil
import sqlite3
import sys
import tempfile
import threading
from unittest.mock import patch

from verify_address_line import value
from verify_browser_controls import application, chord
from verify_link_preview import user, wait


def verify(source):
    checks = {}
    entered, release = threading.Event(), threading.Event()
    target = []

    class LocalProxy(BaseHTTPRequestHandler):
        def do_CONNECT(self):
            target.append(self.path)
            entered.set()
            release.wait(10)
            self.send_error(503)

        def log_message(self, *args):
            pass

    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder, ThreadingHTTPServer(("127.0.0.1",0), LocalProxy) as proxy:
        root = Path(folder)
        exe = root / "Silune.exe"
        shutil.copyfile(source, exe)
        profile = root / "profile" / "AerisPrototype"
        profile.mkdir(parents=True)
        dbpath = profile / "library.sqlite"
        with sqlite3.connect(dbpath) as db:
            db.executescript("""
                CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('updates.automatic',0),('updates.schedule',0),('welcome_complete',1);
                CREATE TABLE portable_update_feed(installation TEXT PRIMARY KEY COLLATE NOCASE, checked_at INTEGER NOT NULL DEFAULT 0,
                    tag TEXT NOT NULL DEFAULT '', notes TEXT NOT NULL DEFAULT '', install_tag TEXT NOT NULL DEFAULT '');
            """)
            db.execute("INSERT INTO portable_update_feed(installation,checked_at,tag,notes) VALUES(?,unixepoch(),?,?)",
                       (str(exe),"v9.0.0","Local release fixture."))
        db.close()

        def option():
            with sqlite3.connect(dbpath) as db:
                row = db.execute("SELECT value FROM desktop_settings WHERE key='updates.notice'").fetchone()
            db.close()
            return row[0] if row else None

        def toggle(hwnd):
            search = user.GetDlgItem(hwnd,380)
            if not user.IsWindowVisible(search):
                chord(hwnd,0xBC,lambda:user.IsWindowVisible(search))
            user.SendMessageW(search,0x0C,0,"Show when an update is ready")
            user.PostMessageW(search,0x100,13,1)
            wait(lambda:value(search)=="","ready notice setting")
            user.PostMessageW(hwnd,0x100,13,1)

        def notice(hwnd):
            button = user.GetDlgItem(hwnd,0x75b)
            return value(button) if button and user.IsWindowVisible(button) else ""

        address=f"http://127.0.0.1:{proxy.server_port}"
        threading.Thread(target=proxy.serve_forever,daemon=True).start()
        try:
            with patch.dict(os.environ, HTTPS_PROXY=address, HTTP_PROXY=address, ALL_PROXY=address, NO_PROXY="127.0.0.1,localhost"):
                def window():
                    return application(exe,str(profile.parent),"--open-full","http://127.0.0.1:9/")

                with window() as (_,hwnd):
                    caption=wait(lambda:notice(hwnd),"available release in the chrome")
                    assert caption.startswith("Download update (v9.0.0)"),caption
                    assert option() is None
                    checks["newer_offer_shown_by_default_without_enabling_automatic_install"]=caption
                    toggle(hwnd)
                    wait(lambda:option()==0 and not notice(hwnd),"turn off update offers")
                with window() as (_,hwnd):
                    wait(lambda:user.GetDlgItem(hwnd,0x75b),"update action initialized")
                    assert option()==0 and not notice(hwnd)
                    toggle(hwnd)
                    wait(lambda:option()==1,"reenable the notice in About")
                    assert not notice(hwnd)
                    checks["notice_stays_out_of_settings_even_when_enabled"]=True
                    user.PostMessageW(hwnd,0x100,0x1b,1)
                    wait(lambda:notice(hwnd)==caption,"restore same offer after leaving About")
                    checks["about_notice_preference_hides_persists_and_restores_the_same_offer"]=True
                    user.SendMessageW(user.GetDlgItem(hwnd,0x75b),0xf5,0,0)
                    assert entered.wait(5),"no download reached the isolated proxy"
                    wait(lambda:not notice(hwnd),"hide the action during an in-flight download")
                    checks["download_action_starts_https_request_and_hides_notice_while_it_runs"]=True
                    release.set()
                    wait(lambda:notice(hwnd)==caption,"failed download leaves the offer available")
                    assert target==["github.com:443"],target
                    checks["failed_transfer_restores_offer_without_staging_or_installing"]=True
                    with sqlite3.connect(dbpath) as db:
                        assert db.execute("SELECT COUNT(*) FROM portable_update_stage").fetchone()==(0,)
                    db.close()
        finally:
            release.set()
            proxy.shutdown()
    return checks


if __name__ == "__main__":
    exe=Path(sys.argv[1]).resolve()
    print(json.dumps({"executable_sha256":hashlib.sha256(exe.read_bytes()).hexdigest(),"checks":verify(exe)},indent=2))
