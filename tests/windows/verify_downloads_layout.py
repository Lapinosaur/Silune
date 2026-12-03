"""Check the Downloads document in WebView2 with synthetic transfer and encoding events."""
import argparse
import json
import os
from pathlib import Path
import socket
import sqlite3
import tempfile
from unittest.mock import patch

from playwright.sync_api import sync_playwright
from verify_browser_controls import application
from verify_link_preview import wait


def check_page(page, screenshot=None):
    rows = [
        dict(kind="completed", id=1, name="Coastal walk.mp4", status="Encoding", received=28000000,
             detail="H.265 · Balanced", progress=61, actions=["stop"]),
        dict(kind="completed", id=2, name="Forest study.png", status="Completed", received=1200000,
             actions=["reveal", "original", "remove"]),
        dict(kind="active", id=3, name="Field recording.m4a", status="Downloading", received=4500000,
             total=10000000, actions=["pause", "cancel"]),
        dict(kind="active", id=1, name="Second recording.wav", status="Downloading", received=1,
             total=100, actions=["pause", "cancel"]),
        dict(kind="capture", id="1", name="Screenshot.webp", status="Screenshot", received=None, actions=["capture"]),
    ]
    page.evaluate("""() => {
        window.renderFixture = window.aerisUpdateDownloads;
        window.aerisUpdateDownloads = () => {};
        window.commands = [];
        window.open = (url, name) => window.commands.push([url, name]);
    }""")
    page.evaluate("rows => renderFixture(rows, {video:2,image:1,quality:0})", rows)
    search = page.get_by_role("searchbox")
    video = page.get_by_label("Video format")
    image = page.get_by_label("Image compression")
    page.locator("summary").click()
    assert video.input_value() == "2" and image.input_value() == "1"
    assert "H.265" in page.locator("#format-summary").inner_text()
    progress = page.get_by_role("progressbar", name="Encoding progress for Coastal walk.mp4")
    assert progress.evaluate("bar=>bar.value") == 61
    cancel = page.get_by_role("button", name="Cancel encoding")
    cancel.focus()
    node = cancel.element_handle()
    rows[0]["progress"] = 72
    page.evaluate("rows=>renderFixture(rows)", rows)
    assert node.evaluate("button=>button.isConnected && document.activeElement===button")
    assert progress.evaluate("bar=>bar.value") == 72
    assert page.get_by_text("4.5 MB of 10 MB", exact=False).is_visible()
    assert page.locator('article[data-kind="image"]').count() == 2

    def last_command(expected):
        assert page.evaluate("""expected=>{const [url,name]=commands.at(-1);
            return url==='about:blank' && name==='aeris-download-'+aerisDownloadsKey+'-'+expected}""", expected)

    def action(label, name):
        return page.get_by_role("button", name=f"{label} — {name}", exact=True)

    def focused(label, name):
        assert action(label, name).evaluate("button => document.activeElement === button"), (label, name)

    def render():
        page.evaluate("rows=>renderFixture(rows)", rows)

    page.evaluate("""() => {
        window.announced = [];
        const region = document.querySelector('#transfer-announcements');
        new MutationObserver(() => announced.push(region.textContent)).observe(region, {childList:true});
    }""")
    second = rows[3]["name"]
    assert action("Cancel", rows[2]["name"]).count() == action("Cancel", second).count() == 1
    action("Pause", second).focus()
    page.keyboard.press("Enter")
    last_command("pause-1")
    rows[3].update(status="Paused", actions=["resume", "cancel"])
    render()
    focused("Resume", second)
    page.keyboard.press("Space")
    last_command("resume-1")
    rows[3].update(status="Downloading", actions=["pause", "cancel"])
    render()
    focused("Pause", second)
    page.keyboard.press("Tab")
    focused("Cancel", second)
    page.keyboard.press("Enter")
    last_command("cancel-1")
    rows[3].update(kind="canceled", id=2, previousActive=1, status="Canceled", actions=["forget"])
    rows.insert(0, rows.pop(3))
    render()
    focused("Remove from list", second)
    del rows[0]["previousActive"]
    rows[3]["received"] += 1
    render()
    assert page.evaluate("announced") == [f"{second}: Canceled."]
    assert page.locator("article").count() == 5
    rows.pop(0)
    render()
    focused("Cancel encoding", rows[0]["name"])
    page.keyboard.press("Enter")
    last_command("stop-1")
    rows[0].update(status="Canceled", actions=["reveal", "original", "remove"], progress=None)
    render()
    focused("Show in File Explorer", rows[0]["name"])
    page.keyboard.press("Tab")
    focused("Save original as…", rows[0]["name"])
    page.keyboard.press("Enter")
    last_command("original-1")
    rows[0].update(status="Saving original", actions=["stop"])
    render()
    focused("Cancel saving original", rows[0]["name"])
    rows[0].update(status="Completed", actions=["reveal", "original", "remove"])
    render()
    focused("Save original as…", rows[0]["name"])
    assert page.evaluate("announced") == [f"{second}: Canceled.", "Coastal walk.mp4: Canceled.", "Coastal walk.mp4: Completed."]
    rows[0]["actions"] = ["stop"]
    for status, label in (("Saving original", "Cancel saving original"), ("Downloading original", "Cancel downloading original")):
        rows[0]["status"] = status
        page.evaluate("rows=>renderFixture(rows)", rows)
        page.get_by_role("button", name=label).click()
        last_command("stop-1")
    rows[0]["status"] = "Encoding"
    page.evaluate("rows=>renderFixture(rows)", rows)
    page.get_by_role("button", name="Save original as…").click()
    last_command("original-2")
    video.select_option("1")
    last_command("video-1")
    image.select_option("2")
    last_command("image-2")
    assert page.locator("#sample-after").evaluate("img => img.complete && img.naturalWidth === 160")
    assert page.locator("#sample-after").get_attribute("src") != page.locator("#sample-before").get_attribute("src")
    page.get_by_role("button", name="Download settings").click()
    last_command("settings-0")
    rows[1]["actions"] = ["redownload", "remove"]
    page.evaluate("rows=>renderFixture(rows)", rows)
    page.get_by_role("button", name="Download original again").click()
    last_command("redownload-2")
    search.fill("forest")
    assert page.locator("article").count() == 1
    search.fill("Missing file")
    assert page.get_by_text("No matching downloads.").is_visible()
    search.fill("")

    for theme in ("light", "dark"):
        page.evaluate("theme=>document.documentElement.style.colorScheme=theme", theme)
        for width in (320, 640, 1000):
            page.set_viewport_size({"width": width, "height": 640})
            assert page.evaluate("document.documentElement.scrollWidth <= innerWidth"), (theme, width)
            for button in (cancel, page.get_by_role("button", name="Download settings")):
                box = button.bounding_box()
                assert box and box["x"] >= 0 and box["x"] + box["width"] <= width
        if screenshot and theme == "dark":
            page.get_by_role("heading").hover()
            search.blur()
            page.screenshot(path=str(screenshot))
    page.evaluate("()=>renderFixture([], {video:0,image:0,quality:2})")
    assert page.get_by_text("No downloads yet.").is_visible()
    assert page.get_by_text("Keep originals").is_visible()


def verify(executable, screenshot=None):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
        profile = Path(temp) / "AerisPrototype"
        profile.mkdir()
        with sqlite3.connect(profile / "library.sqlite") as db:
            db.executescript("""
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('welcome_complete',1),('updates.schedule',0);
            """)
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps({"tabs":[{"url":"aeris://downloads"}]})])
            db.execute("CREATE TABLE completed_downloads(id INTEGER PRIMARY KEY,profile INTEGER NOT NULL,path TEXT NOT NULL,bytes INTEGER NOT NULL,finished INTEGER NOT NULL DEFAULT(unixepoch()))")
            db.execute("INSERT INTO completed_downloads(profile,path,bytes) VALUES(1,'Ready.txt',20)")
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        flags = f"--remote-debugging-port={port} --proxy-server=http://127.0.0.1:1"
        with (patch.dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=flags),
              application(str(executable), temp), sync_playwright() as pw):
            def connect():
                try:
                    return pw.chromium.connect_over_cdp(f"http://127.0.0.1:{port}", timeout=700)
                except Exception:
                    return None
            context = wait(connect, "WebView2").contexts[0]
            def downloads():
                if context.pages:
                    context.pages[0].wait_for_timeout(65)
                return next((p for p in context.pages if p.title() == "Downloads"), None)
            page = wait(downloads, "restored Downloads tab")
            page.get_by_text("Ready.txt", exact=True).wait_for()
            page.locator("summary").click()
            with sqlite3.connect(profile / "library.sqlite") as db:
                for key in ("video", "image"):
                    picker = page.locator("#" + key + "-format")
                    if key == "video":
                        picker.click()
                        picker.get_by_role("option").last.click()
                    else:
                        picker.focus()
                        page.keyboard.press("Space")
                        page.keyboard.press("End")
                        page.keyboard.press("Enter")
                    def saved():
                        page.wait_for_timeout(50)
                        result = db.execute("SELECT value FROM desktop_settings WHERE key=?",
                                            ["downloads.image_compression" if key == "image" else "downloads.video"]).fetchone()
                        return result and int(result[0]) == 2
                    wait(saved, key + " format persisted by the native bridge")
            page.locator("summary").click()
            check_page(page, screenshot)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("executable", type=Path)
    parser.add_argument("--screenshot", type=Path)
    args = parser.parse_args()
    verify(args.executable.resolve(), args.screenshot)
    print("Passed Downloads commands, search, encode progress, stable focus and responsive layouts.")
