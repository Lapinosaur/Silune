"""Exercise real paused, canceled and completed downloads on a disposable profile."""
import argparse
import ctypes
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import re
import shutil
import socket
import sqlite3
import tempfile
import threading
import time
from unittest.mock import patch

from playwright.sync_api import sync_playwright
from verify_browser_controls import application, chord
from verify_download_dialog import dialog
from verify_link_preview import user, wait, windows



def choose_destination(pid, target):
    picker = wait(lambda: dialog(pid), "download destination")
    def field():
        for candidate in windows(pid, "Edit", picker):
            value = ctypes.create_unicode_buffer(512)
            user.SendMessageW(candidate, 0x0D, len(value), value)
            if value.value in (target.name, target.stem):
                return candidate
    edit = wait(field, "suggested filename")
    user.SendMessageW(edit, 0xB1, 0, -1)
    user.SendMessageW(edit, 0xC2, 1, str(target))
    user.PostMessageW(edit, 0x100, 13, 1)
    wait(lambda: not dialog(pid), "accepted destination")


def verify(executable, screenshot=None):
    size = 1024 * 1024 * 4
    chunk = b"Silune-download-fixture." * 512
    finish = threading.Event()
    requests = []
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass
        def do_GET(self):
            if not self.path.startswith("/download/"):
                self.send_response(200)
                self.send_header("Content-Type", "text/html")
                self.end_headers()
                self.wfile.write(b'<title>Local download fixture</title><a download href="/download/paused.crx">Paused</a> <a download href="/download/running.bin">Running</a> <a download href="/download/keep.bin">Keep</a>')
                return
            start = int((self.headers.get("Range") or "bytes=0-").split("=")[1].split("-")[0])
            name = self.path.rsplit("/", 1)[1]
            requests.append((name,start))
            self.send_response(206 if start else 200)
            self.send_header("ETag", '"fixture"')
            self.send_header("Accept-Ranges","bytes")
            if start:
                self.send_header("Content-Range",f"bytes {start}-{size-1}/{size}")
            self.send_header("Content-Disposition",f'attachment; filename="{name}"')
            self.send_header("Content-Type","application/octet-stream")
            if name!="unknown.crx":
                self.send_header("Content-Length",str(size-start))
            self.send_header("X-Content-Type-Options","nosniff")
            self.end_headers()
            if name=="unknown.crx":
                self.wfile.flush()
                time.sleep(7)
            try:
                for offset in range(start,size,len(chunk)):
                    self.wfile.write(chunk[:min(len(chunk),size-offset)])
                    self.wfile.flush()
                    if not finish.is_set():
                        time.sleep(.075)
            except (ConnectionError,OSError):
                pass

    checks={}
    with ThreadingHTTPServer(("127.0.0.1",0),Handler) as server, tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
        threading.Thread(target=server.serve_forever,daemon=True).start()
        root=Path(temp)
        url=f"http://127.0.0.1:{server.server_port}/"
        data=root/"AerisPrototype"; data.mkdir()
        dest=root/"files"; dest.mkdir()
        with sqlite3.connect(data/"library.sqlite") as db:
            db.execute("CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)")
            db.execute("INSERT INTO session VALUES(1,?)",[json.dumps({"ask_download":True,"tabs":[{"url":url}]})])
        for name in ("running","keep","unknown"):
            folder=root/name/"AerisPrototype"
            folder.mkdir(parents=True)
            shutil.copyfile(data/"library.sqlite",folder/"library.sqlite")
        try:
            for phase in ("paused", "running", "keep", "unknown", "restart"):
                profile_root=root if phase in ("paused","restart") else root/phase
                arguments=["--open-full",url+"?"+phase]
                if phase=="restart":
                    with sqlite3.connect(data/"library.sqlite") as db:
                        assert db.execute("SELECT COUNT(*) FROM canceled_downloads WHERE name='paused.crx'").fetchone()==(1,)
                        db.execute("UPDATE session SET state=? WHERE id=1",[json.dumps({"active":0,"tabs":[{"url":"aeris://downloads"}]})])
                    arguments=[]
                with socket.socket() as sock:
                    sock.bind(("127.0.0.1",0)); port=sock.getsockname()[1]
                with (patch.dict(os.environ,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port}"),
                      application(str(executable),str(profile_root),*arguments) as (proc,hwnd),sync_playwright() as pw):
                    def connect():
                        try:
                            return pw.chromium.connect_over_cdp(f"http://127.0.0.1:{port}",no_defaults=True,timeout=700)
                        except Exception:
                            return None
                    context=wait(connect,"WebView2").contexts[0]
                    def fixture_page():
                        context.pages[0].wait_for_timeout(80)
                        return next((p for p in context.pages if p.url==url+"?"+phase),None)
                    site=wait(fixture_page,"active fixture page") if phase!="restart" else context.pages[0]
                    file={"paused":"paused.crx","running":"running.bin","keep":"keep.bin","unknown":"unknown.crx"}.get(phase)
                    if file:
                        site.evaluate("name => setTimeout(() => location.href='/download/'+name,0)",file)
                        choose_destination(proc.pid,dest/file)
                    def internal_downloads():
                        site.wait_for_timeout(65)
                        return next((p for p in reversed(context.pages) if p.url=="about:blank" and p.title()=="Downloads" and p.evaluate("!document.hidden")),None)
                    page=wait(internal_downloads,"restored Downloads tab") if phase=="restart" else chord(hwnd,ord("J"),internal_downloads)

                    row=lambda name:page.locator("article").filter(has=page.get_by_text(name,exact=True))
                    paused=row("paused.crx")
                    if phase=="restart":
                        assert not paused.get_by_role("button",name="Resume").count()
                        paused.get_by_text("Canceled",exact=False).wait_for()
                        assert not (dest/"paused.crx").exists()
                        checks["restart_does_not_resume_canceled_transfer"]=True
                        paused.get_by_role("button",name="Remove from list").click()
                        paused.wait_for(state="detached")
                        assert (dest/"keep.bin").stat().st_size==size
                        checks["canceled_record_can_be_removed_without_touching_other_files"]=True
                        continue
                    item=row(file)
                    def action(label):
                        return item.get_by_role("button",name=f"{label} — {file}",exact=True)
                    action("Pause").wait_for()
                    if phase=="running":
                        cancel=item.get_by_role("button",name="Cancel").element_handle()
                        description=item.locator("small").inner_text()
                        wait(lambda:item.locator("small").inner_text()!=description,"progress bytes change")
                        assert cancel.evaluate("button=>button.isConnected && button.dataset.action.startsWith('cancel-')")
                        checks["cancel_button_preserved_during_progress"]=True
                    if phase=="keep":
                        action("Pause").focus()
                        finish.set()
                        item.get_by_text("Completed",exact=False).wait_for()
                        assert action("Show in File Explorer").evaluate("b=>b===document.activeElement")
                        assert (dest/file).stat().st_size==size
                        checks["completion_still_saved"]=True
                        finish.clear()
                        continue
                    if phase in ("paused","unknown"):
                        action("Pause").focus()
                        page.keyboard.press("Enter")
                        action("Resume").wait_for()
                        assert action("Resume").evaluate("b=>b===document.activeElement")
                    if phase=="paused":
                        page.keyboard.press("Space")
                        action("Pause").wait_for()
                        assert action("Pause").evaluate("b=>b===document.activeElement")
                        page.keyboard.press("Enter")
                        action("Resume").wait_for()
                        checks["pause_resume_pause"]=True
                    if phase=="unknown" and screenshot:
                        page.screenshot(path=str(screenshot))
                    if phase=="unknown":
                        assert not item.locator("progress").evaluate("bar=>bar.matches(':indeterminate')")
                        checks["unknown_length_pause_has_static_progress"]=True
                        if re.search(r"\b0\s+bytes?\b",item.locator("small").inner_text()):
                            checks["zero_bytes_at_pause"]=True
                    before=len(requests)
                    action("Cancel").focus()
                    page.keyboard.press("Enter")
                    item.get_by_text("Canceled",exact=False).wait_for()
                    assert action("Remove from list").evaluate("b=>b===document.activeElement")
                    assert not item.get_by_role("button",name="Resume").count()
                    assert len(requests)==before
                    wait(lambda:not (dest/file).exists(),"canceled partial discarded by WebView2")
                    checks[phase+"_cancel_without_network_restart"]=True
            return checks
        finally:
            finish.set();server.shutdown()


if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("executable",type=Path)
    parser.add_argument("--screenshot",type=Path)
    args=parser.parse_args()
    print(json.dumps(verify(args.executable.resolve(),args.screenshot),indent=2))
