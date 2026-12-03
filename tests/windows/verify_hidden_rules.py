"""Exercise persisted hidden rules at parse time and across live rule changes."""
import json
import sqlite3
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

from verify_browser_controls import application
from verify_link_preview import wait


def verify(exe):
    reports = set()

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            route = urlsplit(self.path)
            if route.path == "/report":
                data = parse_qs(route.query)
                reports.add((data["page"][0], data["when"][0], data["value"][0]))
                self.send_response(204)
                self.end_headers()
                return
            if route.path == "/style.css":
                body = b"#target { display: block !important }"
                kind = "text/css"
            else:
                body = b"""<!doctype html><title>Element visibility</title>
                    <link rel=stylesheet href=/style.css>
                    <div id=target>Target</div><div id=neighbor>Neighbor</div>
                    <div id=shadow></div>
                    <script>
                    const scope=location.pathname;
                    const computed=el=>getComputedStyle(el).display;
                    const target=document.querySelector('#target');
                    function report(when,value) {
                       fetch('/report?'+new URLSearchParams({page:scope,when,value}));
                    }
                    const root=document.querySelector('#shadow').attachShadow({mode:'open'});
                    const child=document.createElement('div');
                    child.id='target'; root.append(child);
                    report('parser',computed(target));
                    report('shadow',computed(child));
                    report('neighbor',computed(document.querySelector('#neighbor')));
                    report('rule-scope',document.adoptedStyleSheets.some(s=>Array.from(s.cssRules)
                       .some(r=>r.cssText.includes('another-profile')||r.cssText.includes('other-origin'))) ? 'leaked':'isolated');
                    requestAnimationFrame(()=>report('frame',computed(target)));
                    let last;
                    setInterval(()=>{
                       const v=computed(target);
                       if(v!==last) {last=v;report('live',v);}
                    },75);
                    if(scope=='/top') {
                       for(const path of ['/same-frame','/other-frame']) {
                          const f=document.createElement('iframe');
                          const dest=new URL(path,location.href);
                          if(path=='/other-frame') dest.hostname='localhost';
                          f.src=dest;document.body.append(f);
                       }
                    }
                    </script>"""
                kind = "text/html"
            self.send_response(200)
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Content-Security-Policy", "style-src 'self'")
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_):
            pass

    def expect(path, event, state):
        try:
            wait(lambda: (path, event, state) in reports, f"{path} {event} {state}")
        except AssertionError as error:
            raise AssertionError(f"{error}. Observed {reports.copy()}") from error

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
            data = Path(folder) / "AerisPrototype"
            data.mkdir()
            db = sqlite3.connect(data / "library.sqlite")
            try:
                db.execute("CREATE TABLE hidden_items(profile INTEGER, host TEXT, selector TEXT, PRIMARY KEY(profile,host,selector))")
                db.executemany("INSERT INTO hidden_items VALUES (?,?,?)", [
                    (1, "127.0.0.1", "#target"), (1, "localhost", "#other-origin"),
                    (2, "127.0.0.1", "#another-profile"), (1, "127.0.0.1", "[bad"),
                ])
                db.commit()
                url = f"http://127.0.0.1:{server.server_port}/top"
                with application(exe, folder, "--open-full", url):
                    for event in ("parser", "frame", "live"):
                        expect("/top", event, "none")
                    expect("/top", "shadow", "block")
                    expect("/top", "neighbor", "block")
                    expect("/top", "rule-scope", "isolated")
                    for frame in ("/same-frame", "/other-frame"):
                        expect(frame, "parser", "block")
                        expect(frame, "frame", "block")
                    db.execute("DELETE FROM hidden_items WHERE selector='#target'")
                    db.commit()
                    expect("/top", "live", "block")
                reports.clear()
                with application(exe, folder, "--open-full", url):
                    expect("/top", "parser", "block")
                    expect("/top", "frame", "block")
            finally:
                db.close()
    finally:
        server.shutdown()
        server.server_close()
    return dict(hidden_before_first_inline_script=True, hidden_at_first_animation_frame=True,
                strict_style_csp_and_site_important_rule=True, main_document_and_shadow_scope=True,
                same_and_cross_origin_iframes_unchanged=True, profile_and_origin_scoped=True,
                malformed_legacy_rule_ignored=True, removal_live_and_after_restart=True)


if __name__ == "__main__":
    print(json.dumps(verify(Path(sys.argv[1]).resolve()), indent=2))
