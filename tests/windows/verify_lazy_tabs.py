"""Exercise deferred link gestures and external batches with a disposable profile."""
import json
import os
from pathlib import Path
import socket
import sqlite3
import subprocess
import sys
import tempfile
import threading
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from playwright.sync_api import sync_playwright
from verify_link_preview import user, wait, windows


def run(exe):
    requests = []

    class Pages(BaseHTTPRequestHandler):
        def do_GET(self):
            requests.append(self.path)
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write(b'<title>Link fixture</title><a href="/control">Control</a> <a href="/middle">Middle</a> <a href="/front">Front</a>')

        def log_message(self, *args):
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), Pages)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{server.server_port}"
    checks = {}
    try:
        for lazy in (True, False):
            requests.clear()
            with socket.socket() as available:
                available.bind(("127.0.0.1", 0))
                port = available.getsockname()[1]
            with tempfile.TemporaryDirectory(prefix="Aeris-LazyTabs-", ignore_cleanup_errors=True) as profile:
                root = Path(profile) / "AerisPrototype"
                root.mkdir()
                with sqlite3.connect(root / "library.sqlite") as db:
                    db.execute("CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL)")
                    db.execute("INSERT INTO workspace_settings VALUES('tabs.lazy',?)", (int(lazy),))
                db.close()
                batch = [base + path for path in ("/start", "/batch-a", "/batch-b")]
                env = dict(os.environ, LOCALAPPDATA=profile, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1")
                proc = subprocess.Popen([exe, "--open-links", *batch], env=env)
                try:
                    hwnd = wait(lambda: next(iter(windows(proc.pid, "AerisPrototypeWindow")), None), "browser window")
                    def endpoint():
                        try:
                            with urllib.request.urlopen(f"http://127.0.0.1:{port}/json/version", timeout=1) as response:
                                return json.load(response)["webSocketDebuggerUrl"]
                        except OSError:
                            return None
                    with sync_playwright() as play:
                        browser = play.chromium.connect_over_cdp(wait(endpoint, "browser endpoint"))
                        context = browser.contexts[0]
                        def first_page():
                            if context.pages:
                                context.pages[0].wait_for_timeout(50)
                            return next((page for page in context.pages if page.url == batch[0]), None)
                        page = wait(first_page, "first external link")
                        page.wait_for_function("!!window[Symbol.for('aeris.pageInput')]")
                        if not lazy:
                            wait(lambda: all(p in requests for p in ("/batch-a", "/batch-b")), "eager batch")
                        page.locator('[href="/control"]').click(modifiers=["Control"])
                        page.locator('[href="/middle"]').click(button="middle")
                        assert page.evaluate("document.visibilityState === 'visible'"), "Background clicks hid the source tab"
                        page.locator('[href="/front"]').click(modifiers=["Control", "Shift"])
                        wait(lambda: "/front" in requests, "foreground modified click")
                        deferred = ["/batch-a", "/batch-b", "/control", "/middle"]
                        if lazy:
                            assert not set(deferred).intersection(requests), requests
                            assert not any(p.url in (base + path for path in deferred) for p in context.pages)
                        else:
                            wait(lambda: all(path in requests for path in deferred), "eager background gestures")
                        user.PostMessageW(hwnd, 0x10, 0, 0)
                        proc.wait(10)
                    with sqlite3.connect(root / "library.sqlite") as db:
                        state = json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0])
                    urls = [t["url"] for t in state["tabs"]]
                    assert all(urls.count(url) == 1 for url in batch + [base + path for path in ("/control", "/middle", "/front")]), urls
                    assert urls.index(batch[1]) < urls.index(batch[2])
                    assert urls.index(base + "/control") < urls.index(base + "/middle")
                    checks["background_links_keep_source_visible_and_follow_click_order"] = True
                    assert urls[state["active"]] == base + "/front"
                    checks["deferred_batch_and_gestures" if lazy else "eager_batch_and_gestures"] = True
                    checks["ctrl_shift_click_opens_in_front"] = True
                    checks["background_links_persist_in_order_without_duplicates"] = True
                finally:
                    if proc.poll() is None:
                        for hwnd in windows(proc.pid, "AerisPrototypeWindow"):
                            user.PostMessageW(hwnd, 0x10, 0, 0)
                        try:
                            proc.wait(5)
                        except subprocess.TimeoutExpired:
                            proc.terminate()
                            proc.wait()
    finally:
        server.shutdown()
        server.server_close()
    return checks


if __name__ == "__main__":
    print(json.dumps(run(str(Path(sys.argv[1]).resolve())), indent=2))
