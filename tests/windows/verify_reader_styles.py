"""Verify Reader and live CSS in an actual browser with disposable page content."""
import ctypes
import json
import os
from pathlib import Path
import socket
import sqlite3
import sys
import tempfile
import urllib.request
from playwright.sync_api import sync_playwright
from verify_address_line import shortcut
from verify_browser_controls import application
from verify_link_preview import user, wait, windows


def run(exe, observe=None, observe_reader=None):
    checks = {}
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root, socket.socket() as sock:
        sock.bind(("127.0.0.1",0))
        port=sock.getsockname()[1]
        sock.close()
        os.environ["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"]=f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1"
        def endpoint():
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{port}/json/version",timeout=1) as r:
                    return json.load(r)["webSocketDebuggerUrl"]
            except OSError:
                return None
        data=Path(root)/"AerisPrototype"
        data.mkdir()
        with sqlite3.connect(data/"library.sqlite") as seed:
            seed.execute("CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)")
            seed.execute("INSERT INTO session VALUES(1,?)",[json.dumps({"active":0,"tabs":[{"url":"aeris://scroll"}]})])
        seed.close()
        with application(exe,root) as (proc,hwnd), sync_playwright() as pw:
            browser=pw.chromium.connect_over_cdp(wait(endpoint,"browser inspector"))
            context=browser.contexts[0]
            page=wait(lambda:next(iter(context.pages),None),"page")
            page.wait_for_function("document.title.includes('Scroll test')")
            requested=[]
            def fixture(route):
                url=route.request.url
                requested.append(url)
                if url.endswith("/media.md"):
                    route.fulfill(status=404,body="No publisher copy")
                elif url.endswith("/media"):
                    para="<p>"+"The city library keeps its maps and journals together. "*12+"</p>"
                    story="""<iframe title="Player" src="about:blank" data-src="https://player.vimeo.com/video/1"></iframe>
                    <iframe title="Chart" src="about:blank#loading" style="height:260px;border:0" data-src="https://datawrapper.dwcdn.net/probe/"></iframe>
                    <iframe title="Placeholder" src="about:blank#flourish-chart"></iframe>
                    <iframe title="Widget" data-src="https://widget.example.test/?name=vimeo"></iframe>
                    <video id="ordinary" autoplay muted preload="none"><source src="/reader-film.mp4" type="video/mp4"></video>
                    <video src="blob:unused" autoplay><source src="/reader-film.mp4"></video>
                    <video src="blob:unused" preload="none"><source src="/reader-film.mp4"></video>"""
                    route.fulfill(content_type="text/html",body="<title>Local article</title><article><h1>Local article</h1>"+para+story+para+"</article>")
                elif url.endswith("/reader-film.mp4"):
                    route.fulfill(status=404,body="")
                elif url.endswith("/guide.md"):
                    route.fulfill(content_type="text/markdown", body="""---
title: "Field guide"
---
<Note onclick="window.readerExecuted=true">
| Species | Status |
| :--- | ---: |
| Salt\\|water | ~~old~~ |

- [x] Counted
- [ ] Pending
</Note>

[Contact](mailto:editor@example.test)

```text
| Literal | Fence |
| --- | --- |
```
""")
                elif url.endswith(".md"):
                    route.fulfill(content_type="text/markdown",body="# Publisher copy\n\n## Section\n\n[Related](more)\n\n- One\n- Two\n\n<script>window.readerExecuted=true</script>")
                else:
                    html="<link rel='alternate' type='text/markdown' href='/reader.md'>" if url.endswith('/named') else ""
                    route.fulfill(content_type="text/html",body=html+"<title>Source page</title><main><h1>Source page</h1><p>Introductory page.</p></main>")
            context.route("https://*.example.test/**",fixture)
            for domain in ["player.vimeo.com","datawrapper.dwcdn.net"]:
                context.route("https://"+domain+"/**",lambda route:route.fulfill(content_type="text/html",body="<title>Local fixture</title>"))
            page.goto("https://www.style.example.test/named")
            def command(text):
                edit=shortcut(hwnd,"L",lambda:next(iter(windows(proc.pid,"Edit",hwnd)),None))
                user.SendMessageW(edit,0x0c,0,text)
                user.PostMessageW(edit,0x100,13,1)
            def style_window():
                return next(iter(windows(proc.pid,"AerisSiteStyleEditor")),None)
            command(">Edit site style")
            window=wait(style_window,"site style editor")
            field=user.GetDlgItem(window,101)
            css="body { line-height: 1.6; --fixture: ocean; }"
            for char in css:
                user.SendMessageW(field,0x102,ord(char),1)
            page.wait_for_function("getComputedStyle(document.body).getPropertyValue('--fixture').trim()==='ocean'")
            if observe:
                observe("style-editor",window)
            checks["typed_css_updates_open_page"]=True
            user.PostMessageW(window,0x111,102,0)
            wait(lambda:not style_window(),"Done closes editor")
            dbpath=Path(root)/"AerisPrototype"/"library.sqlite"
            with sqlite3.connect(dbpath) as db:
                assert db.execute("SELECT host,css FROM site_styles WHERE css=?",[css]).fetchall()==[("style.example.test",css)]
            page.goto("https://style.example.test/guess")
            page.wait_for_function("getComputedStyle(document.body).getPropertyValue('--fixture').trim()==='ocean'")
            checks["style_persists_across_www_alias"]=True
            command(">Reader")
            title=page.locator("dialog[data-aeris-reader] h1")
            title.wait_for(timeout=12000)
            assert title.inner_text()=="Publisher copy"
            assert "https://style.example.test/guess.md" in requested
            checks["guessed_same_origin_markdown"]=True
            page.get_by_role("button",name="Exit reading mode").click()
            page.goto("https://style.example.test/named")
            command(">Reader")
            title.wait_for(timeout=12000)
            assert title.inner_text()=="Publisher copy"
            assert len(page.locator("dialog li").all())==2 and page.locator("dialog a").get_attribute("href")=="https://style.example.test/more"
            assert "https://style.example.test/reader.md" in requested and not page.evaluate("Boolean(window.readerExecuted)")
            checks["declared_markdown_renders_headings_links_lists_as_safe_dom"]=True
            look=page.get_by_label("Reading appearance")
            look.select_option("dark")
            assert page.locator("dialog > div").get_attribute("data-office-look")=="dark"
            assert look.evaluate("node=>getComputedStyle(node).colorScheme")=="dark"
            assert look.evaluate("node=>getComputedStyle(node).getPropertyValue('--r-ground').trim()")=="#1c1c1c"
            look.select_option("light")
            assert look.evaluate("node=>getComputedStyle(node).colorScheme")=="light"
            if observe_reader:
                observe_reader(look)
            page.get_by_role("button",name="Exit reading mode").click()
            assert page.title()=="Source page"
            checks["reader_appearance_and_exit"]=True
            page.goto("https://style.example.test/guide")
            command(">Reader")
            title.wait_for(timeout=12000)
            assert title.inner_text()=="Field guide"
            reader=page.locator("dialog[data-aeris-reader]")
            cells=reader.locator("blockquote table tbody td")
            assert cells.all_inner_texts()==["Salt|water","old"]
            assert cells.nth(1).evaluate("el => getComputedStyle(el).textAlign")=="right"
            assert reader.locator("del").inner_text()=="old"
            boxes=reader.locator("input[type=checkbox]")
            assert boxes.count()==2 and boxes.nth(0).is_disabled() and boxes.nth(0).is_checked()
            assert boxes.nth(1).is_disabled() and not boxes.nth(1).is_checked()
            assert reader.locator("a").get_attribute("href")=="mailto:editor@example.test"
            assert "| Literal | Fence |" in reader.locator("pre code").inner_text()
            assert not page.evaluate("Boolean(window.readerExecuted)")
            checks["markdown_front_matter_callout_table_tasks_and_safe_links"]=True
            page.get_by_role("button",name="Exit reading mode").click()
            command(">Edit site style")
            window=wait(style_window,"reopen editor")
            user.SendMessageW(window,0x111,103,0)
            user.SendMessageW(window,0x111,102,0)
            page.wait_for_function("getComputedStyle(document.body).getPropertyValue('--fixture').trim()===''")
            with sqlite3.connect(dbpath) as db:assert not db.execute("SELECT 1 FROM site_styles").fetchone()
            checks["clear_and_done_flush_latest_edit"]=True
            page.goto("https://style.example.test/media")
            command(">Reader")
            article=page.locator("dialog #office-reader")
            article.wait_for()
            assert article.locator('iframe[title="Player"]').get_attribute("src")=="https://player.vimeo.com/video/1"
            assert article.locator("iframe.office-chart").evaluate("f => f.getBoundingClientRect().height") == 260
            assert article.locator("iframe").count()==2
            playback = article.locator("video").evaluate_all(
                "items => items.map(v => [v.controls, v.autoplay, v.preload, v.getAttribute('src')])"
            )
            stream = "https://style.example.test/reader-film.mp4"
            assert playback == [
                [True, False, "none", None],
                [True, False, "metadata", stream],
                [True, False, "none", stream],
            ], playback
            assert page.locator("article > video").first.evaluate("v => v.autoplay")
            checks["embedded_media_preview_preserves_source_and_chart_height"]=True
    return checks

if __name__=="__main__":
    print(json.dumps(run(str(Path(sys.argv[1]).resolve()))))
