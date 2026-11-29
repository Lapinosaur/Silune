"""Verify native panel navigation with a loopback server and a separate Windows desktop."""
from collections import Counter
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from threading import Thread
from verify_meet_call_window import Child, u

class Pages(BaseHTTPRequestHandler):
    def do_GET(self):
        path = self.path.split("?")[0]
        if path == "/redirect":
            self.send_response(302)
            self.send_header("Location", "/arrived")
            self.end_headers()
            return
        self.server.requests[path] += 1
        name = path.strip("/")
        # BFCache restores the document on history navigation. A fresh load
        # can reliably identify a reload using the browser's NavigationTiming.
        # The native fixture uses the title as its readiness signal before it clicks
        # the button. Publish it after layout so a parser title cannot race input.
        body = (f"<!doctype html><title>Loading</title><p>{name}</p>"
                "<button style='position:fixed;left:0;top:0;width:90px;height:35px' "
                "onclick=\"open('/child','_blank','width=300,height=220')\">Open tab</button>"
                "<script>addEventListener('load',()=>requestAnimationFrame(function ready(){"
                "if(document.elementFromPoint(20,15)!==document.querySelector('button')){"
                "requestAnimationFrame(ready);return;}"
                "document.title=performance.getEntriesByType('navigation')[0]?.type==='reload'?"
                f"'reloaded':{json.dumps(name)}"
                "}));</script>").encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass

def verify(binary, report):
    with ThreadingHTTPServer(("127.0.0.1", 0), Pages) as server:
        server.requests = Counter()
        Thread(target=server.serve_forever, daemon=True).start()
        name = f"AerisPanelNavigation-{os.getpid()}"
        desktop = u.CreateDesktopW(name, None, None, 0, 0x01ff, None)
        if not desktop:
            raise OSError("Could not create fixture desktop")
        try:
            with TemporaryDirectory(prefix="Aeris-PanelNavigation-",ignore_cleanup_errors=True) as tmp:
                env=dict(os.environ, LOCALAPPDATA=tmp,
                         AERIS_SMOKE_PANEL_LINE=f"http://127.0.0.1:{server.server_port}")
                child = Child([str(binary), "--smoke-test", str(report)], env, name)
                try:
                    child.wait(70)
                finally:
                    child.terminate()
            result=json.loads(report.read_text())
            if not result["passed"]:
                raise AssertionError(result)
        finally:
            u.CloseDesktop(desktop)
            server.shutdown()

if __name__ == "__main__":
    verify(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
