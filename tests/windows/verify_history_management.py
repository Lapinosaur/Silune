"""Exercise History selection, deletion, local icons and scoped visit counts on Windows."""
import argparse
import ctypes
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from io import BytesIO
import json
import os
from pathlib import Path
import socket
import sqlite3
import tempfile
import threading
from unittest.mock import patch

from PIL import Image
from playwright.sync_api import sync_playwright
from verify_browser_controls import application, chord
from verify_first_run_defaults import appearance
from verify_link_preview import user, wait, windows
from verify_profile_clearing import command

HISTORY = "aeris://history"
BOOK = "aeris://bookmarks"


def verify_danger(history, row):
    def paint(button):
        return button.evaluate("""button => {
            const css = getComputedStyle(button);
            return [css.color, css.backgroundColor, css.opacity];
        }""")

    def red(color):
        r, g, b = map(int, color.removeprefix("rgb(").removesuffix(")").split(","))
        return r > max(g, b) + 32

    trash = row.get_by_role("button")
    bulk = history.get_by_role("button", name="Delete selected")
    for button in (trash, bulk):
        history.get_by_role("heading", name="History").hover()
        ink, resting, opacity = paint(button)
        assert red(ink) and opacity == "1", (ink, opacity)
        button.hover()
        assert paint(button)[1] != resting
    bulk.click()
    confirm = history.get_by_role("dialog").get_by_role("button", name="Delete", exact=True)
    _, resting, _ = paint(confirm)
    assert red(resting), resting
    confirm.hover()
    assert paint(confirm)[1] != resting
    history.keyboard.press("Escape")


def verify_marks(history, row, proc, hwnd, screenshot):
    master = history.locator("#history-all")
    page_mark = row.get_by_role("checkbox")
    def paint(control):
        return control.evaluate("""input => {
            const box=getComputedStyle(input,'::before'), glyph=getComputedStyle(input,'::after');
            return {box:box.backgroundColor, border:box.borderColor, shape:glyph.transform,
                    stroke:glyph.borderBottomWidth,width:glyph.width,height:glyph.height,
                    ink:glyph.backgroundColor,checked:input.checked,mixed:input.indeterminate,
                    adjust:getComputedStyle(input).forcedColorAdjust};
        }""")
    accents={}
    for theme in ("Light","Dark"):
        appearance(proc,hwnd,theme)
        wait(lambda:history.evaluate("getComputedStyle(document.documentElement).colorScheme")==theme.lower(),
             theme+" live History theme")
        if page_mark.is_checked():
            page_mark.focus()
            page_mark.press("Space")
        off=paint(page_mark)
        assert history.get_by_role("checkbox", name="Select all").is_visible()
        assert not history.get_by_role("button", name="Delete selected").is_visible()
        surface = row.evaluate("r => getComputedStyle(r.parentNode).backgroundColor")
        assert not off["checked"] and not off["mixed"] and off["box"]!=off["border"],off
        page_mark.focus()
        page_mark.press("Space")
        tick,mixed=paint(page_mark),paint(master)
        assert history.get_by_role("button", name="Delete selected").is_visible()
        assert row.evaluate("r => getComputedStyle(r).backgroundColor") != surface
        assert row.evaluate("r => getComputedStyle(r).borderInlineStartWidth") == "0px"
        assert tick["checked"] and tick["box"]!=off["box"] and tick["stroke"]=="2px",tick
        assert tick["shape"]!="none" and mixed["shape"]=="none", (tick,mixed)
        assert mixed["mixed"] and mixed["width"]=="9px" and mixed["height"]=="2px",mixed
        assert mixed["ink"]!="rgba(0, 0, 0, 0)" and mixed["box"]==tick["box"]
        verify_danger(history, row)
        page_mark.focus()
        accents[theme]=tick["box"]
        if theme=="Dark" and screenshot:
            history.screenshot(path=str(screenshot))
        page_mark.press("Space")
    assert accents["Light"]!=accents["Dark"],accents
    history.emulate_media(forced_colors="active")
    page_mark.focus()
    page_mark.press("Space")
    forced=paint(master)
    system=master.evaluate("""input => {const p=document.createElement('span');p.style.cssText=
        'color:Highlight;background:HighlightText;forced-color-adjust:none';input.after(p);
        const css=getComputedStyle(p),out=[css.color,css.backgroundColor];p.remove();return out}""")
    assert forced["mixed"] and forced["adjust"]=="none" and [forced["box"],forced["ink"]]==system,(forced,system)
    history.get_by_role("searchbox").fill("No fixture record has this title")
    assert master.is_disabled() and master.evaluate("n=>getComputedStyle(n).cursor")== "not-allowed"
    disabled=paint(master)
    assert disabled["border"]!=forced["box"]
    history.get_by_role("searchbox").fill("")
    page_mark.focus()
    page_mark.press("Space")
    history.emulate_media(forced_colors=None)
    return {"native_checkbox_space":True, "checked_unchecked_and_mixed_geometry":True,
            "light_dark_accents":accents, "empty_filter_disabled":True, "forced_colors_use_system_palette":True}


def verify(executable, screenshot=None, selection_screenshot=None):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    icon = BytesIO()
    Image.new("RGBA", (48, 48), (45, 143, 176, 255)).save(icon, format="PNG")
    requests = []
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass
        def do_GET(self):
            requests.append(self.path)
            if self.path == "/fixture.png":
                mime = "image/png"
                data = icon.getvalue()
            else:
                mime = "text/html"
                title = self.path.lstrip("/").title()
                data = (f'<title>{title}</title><link rel="icon" href="/fixture.png">'
                        '<a href="/alpha">Alpha</a><a href="/beta">Beta</a>').encode()
            self.send_response(200)
            self.send_header("Content-Type", mime)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

    checks = {}
    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server, tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        origin = f"http://127.0.0.1:{server.server_port}"
        alpha, beta = [origin + "/" + p for p in ("alpha", "beta")]
        gamma = f"http://localhost:{server.server_port}/gamma"
        data = Path(temp) / "AerisPrototype"
        data.mkdir()
        db = sqlite3.connect(data / "library.sqlite")
        with db:
            db.execute("CREATE TABLE entries(kind TEXT,url TEXT,title TEXT,PRIMARY KEY(kind,url))")
            db.executemany("INSERT INTO entries VALUES(?,?,?)", [
                (HISTORY, "https://legacy.example/old", "Old page"), (HISTORY, gamma, "Gamma"),
                (HISTORY, "http://127.0.0.1:1/old", "Other port"),
                ("2/"+HISTORY, alpha, "Other profile"), (BOOK, alpha, "Saved Alpha")])
        try:
            for private in (False, True):
                with socket.socket() as sock:
                    sock.bind(("127.0.0.1", 0))
                    port = sock.getsockname()[1]
                args = ["--private"] if private else ["--open-full", alpha]
                with (patch.dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port}"),
                      application(str(executable), temp, *args) as (proc, hwnd), sync_playwright() as pw):
                    def connect():
                        try:
                            return pw.chromium.connect_over_cdp(f"http://127.0.0.1:{port}", timeout=700)
                        except Exception:
                            return None
                    context = wait(connect, "WebView2").contexts[0]
                    page = next(iter(context.pages), None) or context.wait_for_event("page", timeout=15000)
                    if private:
                        edit = chord(hwnd, ord("L"), lambda: next(iter(windows(proc.pid,"Edit",hwnd)),None))
                        user.SendMessageW(edit, 0x0C, 0, origin+"/private")
                        user.PostMessageW(edit, 0x100, 13, 1)
                        page.wait_for_url(origin+"/private")
                    else:
                        page.wait_for_url(alpha)
                        wait(lambda: db.execute("SELECT count FROM visit_counts WHERE kind=? AND url=?", (HISTORY,alpha)).fetchone()==(1,), "first visit")
                        page.get_by_role("link", name="Beta").click()
                        page.wait_for_url(beta)
                        page.get_by_role("link", name="Alpha").click()
                        page.wait_for_url(alpha)
                        wait(lambda: db.execute("SELECT count FROM visit_counts WHERE kind=? AND url=?", (HISTORY,alpha)).fetchone()==(2,), "repeat visit")
                        wait(lambda: db.execute("SELECT 1 FROM tab_icons WHERE store=1 AND origin=?",(origin,)).fetchone(), "cached page favicon")
                    before = requests.count("/fixture.png")
                    command(proc.pid, hwnd, "History")
                    def find_history():
                        page.wait_for_timeout(70)
                        return next((p for p in context.pages if p.title()=="History"), None)
                    history = wait(find_history, "History")
                    if private:
                        history.get_by_text("History is not saved in private windows.").wait_for()
                        assert history.locator("a").count()==0
                        assert not db.execute("SELECT 1 FROM entries WHERE url=?",(origin+"/private",)).fetchone()
                        checks["private_history_empty_and_unrecorded"] = True
                        continue
                    row = lambda url: history.locator("article").filter(has=history.locator(f'a[href="{url}"]'))
                    row(alpha).wait_for()
                    assert row(alpha).locator(".visits").inner_text()=="2 page visits · 3 site visits"
                    assert row(beta).locator(".visits").inner_text()=="1 page visit · 3 site visits"
                    row(alpha).locator(".visits").hover()
                    tip = history.get_by_role("tooltip")
                    tip.wait_for(state="visible")
                    assert tip.inner_text() == "Site totals for " + origin
                    assert "Earlier visit totals are unknown" in row("https://legacy.example/old").inner_text()
                    assert row(alpha).locator("img").evaluate("node=>node.complete && node.naturalWidth>=16 && node.src.startsWith('data:image/png;base64,')")
                    assert not row("https://legacy.example/old").locator("img").count()
                    assert requests.count("/fixture.png")==before
                    if screenshot:
                        history.screenshot(path=str(screenshot))
                    if selection_screenshot:
                        checks["selection_visuals"]=verify_marks(history,row(alpha),proc,hwnd,selection_screenshot)
                    checks.update(counts_per_page_and_exact_origin=True, legacy_total_unknown=True,
                                  cached_favicon_and_offline_monogram=True)
                    row(alpha).get_by_role("checkbox").check()
                    row("https://legacy.example/old").get_by_role("button").click()
                    history.get_by_role("button",name="Cancel").click()
                    assert row(alpha).get_by_role("checkbox").is_checked()
                    row("https://legacy.example/old").get_by_role("button").click()
                    history.get_by_role("dialog").get_by_role("button",name="Delete",exact=True).click()
                    row("https://legacy.example/old").wait_for(state="detached")
                    checks["individual_delete_and_cancel"] = True
                    search = history.get_by_role("searchbox")
                    search.fill("/beta")
                    history.get_by_role("checkbox",name="Select matching").check()
                    assert history.locator("#history-selection").inner_text()=="2 selected"
                    history.locator("#history-all").focus()
                    history.keyboard.press("Delete")
                    assert "1 selected page outside" in history.get_by_role("dialog").inner_text()
                    history.keyboard.press("Escape")
                    assert history.get_by_role("dialog").count()==0
                    search.fill("")
                    history.get_by_role("button",name="Delete selected").click()
                    history.get_by_role("dialog").get_by_role("button",name="Delete",exact=True).click()
                    row(alpha).wait_for(state="detached")
                    row(beta).wait_for(state="detached")
                    assert db.execute("SELECT COUNT(*) FROM entries WHERE kind=? AND url=?",(BOOK,alpha)).fetchone()==(1,)
                    assert db.execute("SELECT COUNT(*) FROM entries WHERE kind=? AND url=?",("2/"+HISTORY,alpha)).fetchone()==(1,)
                    assert not db.execute("SELECT 1 FROM visit_counts WHERE kind=? AND url IN (?,?)",(HISTORY,alpha,beta)).fetchone()
                    checks.update(filtered_selection_keyboard_and_confirmation=True, bookmarks_and_other_profile_preserved=True)
                    row(gamma).get_by_role("link").click()
                    history.wait_for_url(gamma)
                    wait(lambda: db.execute("SELECT count FROM visit_counts WHERE kind=? AND url=?", (HISTORY,gamma)).fetchone()==(1,),
                         "first observed revisit of an older entry")
                    assert db.execute("SELECT 1 FROM history_untracked WHERE kind=? AND url=?", (HISTORY,gamma)).fetchone()
                    checks["history_link_navigates_and_only_observed_revisit_counted"] = True
            return checks
        finally:
            db.close()
            server.shutdown()


if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("executable",type=Path)
    parser.add_argument("--screenshot",type=Path)
    parser.add_argument("--selection-screenshot",type=Path)
    args=parser.parse_args()
    print(json.dumps(verify(args.executable.resolve(),args.screenshot,args.selection_screenshot),indent=2))
