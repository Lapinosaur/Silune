"""Verify onboarding previews and inspect native menu previews on a disposable Windows profile."""
import argparse
import ctypes as c
from ctypes import wintypes as w
import json
import os
from pathlib import Path
import socket
import sqlite3
import subprocess
from tempfile import TemporaryDirectory

from playwright.sync_api import sync_playwright
from verify_browser_controls import chord
from verify_link_preview import user, wait, windows
from verify_windows_setup import endpoint


class MenuInfo(c.Structure):
    _fields_ = [("size",w.UINT),("mask",w.UINT),("type",w.UINT),("state",w.UINT),
                ("id",w.UINT),("submenu",w.HMENU),("checked",w.HBITMAP),("unchecked",w.HBITMAP),
                ("data",c.c_size_t),("text",w.LPWSTR),("length",w.UINT),("bitmap",w.HBITMAP)]


def run(exe, pictures, assistants_only=False):
    with TemporaryDirectory(ignore_cleanup_errors=True) as tmp, sync_playwright() as playwright:
        if pictures:
            pictures.mkdir(parents=True,exist_ok=True)
        with socket.socket() as sock:
            sock.bind(("127.0.0.1",0))
            port=sock.getsockname()[1]
        root=Path(tmp)/"AerisPrototype"
        root.mkdir()
        dbpath=root/"library.sqlite"
        with sqlite3.connect(dbpath) as db:
            db.execute("CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL)")
            db.execute("INSERT INTO desktop_settings VALUES('updates.schedule',0)")
        env=dict(os.environ,LOCALAPPDATA=tmp,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1")
        proc=subprocess.Popen([exe],env=env)
        try:
            hwnd=wait(lambda:next(iter(windows(proc.pid,"AerisPrototypeWindow")),None),"window")
            browser=playwright.chromium.connect_over_cdp(wait(lambda:endpoint(port),"WebView2"))
            ctx=browser.contexts[0]
            page=wait(lambda:next((p for p in ctx.pages if p.title()=="Welcome to Silune"),None),"Welcome")
            main=page.locator("main")
            def capture(name):
                if pictures: main.screenshot(path=str(pictures/(name+".png")),animations="disabled")
            def next_step():
                page.locator("#next").press("Enter")
            assert page.get_by_role("radio",name="ChatGPT").is_checked()
            assert len(page.get_by_role("radio").all())==5
            capture("assistant")
            def saved_assistant():
                with sqlite3.connect(dbpath) as db:
                    return db.execute("SELECT value FROM desktop_settings WHERE key='panel.assistant'").fetchone()
            names = ("ChatGPT", "Claude", "Gemini", "Perplexity", "No assistant")
            group = page.get_by_role("group", name="Choose your side-panel assistant")
            cards = group.locator("label")
            assert cards.all_inner_texts() == list(names)
            assert cards.locator('svg[aria-hidden="true"][focusable="false"]').count() == len(names)
            assert cards.locator("svg title, svg image, svg use, img").count() == 0
            assert len(set(cards.locator("svg path").evaluate_all("paths => paths.map(p => p.getAttribute('d'))"))) == len(names)
            chatgpt = group.get_by_role("radio", name="ChatGPT", exact=True)
            chatgpt.focus()
            for index in (1, 2, 3, 4, 0):
                page.keyboard.press("ArrowRight")
                radio = group.get_by_role("radio", name=names[index], exact=True)
                assert radio.is_checked() and radio.evaluate("r => r === document.activeElement")
                assert radio.locator("..").evaluate("l => getComputedStyle(l).outlineStyle") == "solid"
                wait(lambda:saved_assistant()==(index,), "keyboard selected "+names[index])
            for label,index in (("Claude",1),("No assistant",4),("ChatGPT",0)):
                cards.filter(has_text=label).click()
                wait(lambda:saved_assistant()==(index,),"saved assistant "+label)
            assert chatgpt.is_checked()
            def luminance(css_rgb):
                components = [int(n)/255 for n in css_rgb.removeprefix("rgb(").removesuffix(")").split(",")]
                channels = [v/12.92 if v <= .04045 else ((v+.055)/1.055)**2.4 for v in components]
                return sum(v*w for v,w in zip(channels,(.2126,.7152,.0722)))
            for theme in ("light", "dark"):
                page.emulate_media(color_scheme=theme)
                page.mouse.move(1,1)
                for card in cards.all():
                    colors = card.evaluate("l => [getComputedStyle(l).color, getComputedStyle(l).backgroundColor]")
                    hi,lo = sorted(map(luminance,colors), reverse=True)
                    assert (hi+.05)/(lo+.05) >= 4.5, (theme,colors)
                capture("assistant-"+theme)
            page.emulate_media(forced_colors="active")
            assert chatgpt.evaluate("r => getComputedStyle(r,'::before').backgroundColor !== getComputedStyle(r,'::after').backgroundColor")
            page.emulate_media(forced_colors="none",color_scheme=None)
            main.evaluate("e => e.style.width = '272px'")
            assert group.evaluate("g => g.getBoundingClientRect().right <= document.querySelector('main').getBoundingClientRect().right && g.scrollWidth <= g.clientWidth")
            main.evaluate("e => e.style.removeProperty('width')")
            if assistants_only:
                return dict(offline_marks=5, keyboard_selection=True, pointer_selection=True,
                            contrast_both_themes=True, forced_colors=True, narrow_grid=True)
            next_step()
            back = page.get_by_role("button", name="Back", exact=True)
            assert back.inner_text()=="" and back.get_attribute("data-icon")=="back"
            for appearance in ("light","dark"):
                page.emulate_media(color_scheme=appearance)
                page.mouse.move(1,1)
                rest = back.evaluate("b=>getComputedStyle(b).backgroundColor")
                back.hover()
                page.get_by_role("tooltip", name="Back").wait_for()
                assert back.evaluate("b=>getComputedStyle(b).backgroundColor") != rest
                assert "Segoe" in back.evaluate("b=>getComputedStyle(b,'::before').fontFamily")
                page.mouse.down()
                try:
                    assert back.evaluate("b=>getComputedStyle(b).boxShadow") != "none"
                finally:
                    page.mouse.move(1,1)
                    page.mouse.up()
            page.emulate_media(color_scheme=None)
            capture("bookmarks")
            sample=Path(tmp)/"Reading.html"
            sample.write_text('<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<DL><p>\n<DT><H3>Reading</H3>\n<DL><p>\n'
                              '<DT><A HREF="https://example.org/field">Field guide</A>\n'
                              '<DT><A HREF="https://example.org/map">Map</A>\n</DL><p>\n</DL><p>',encoding="utf-8")
            def text_of(handle):
                buffer=c.create_unicode_buffer(2048)
                user.SendMessageW(handle,0x0d,len(buffer),buffer)
                return buffer.value
            for response in [7,6]:
                page.get_by_role("button",name="Choose a file…").press("Enter")
                picker=wait(lambda:next(iter(windows(proc.pid,"#32770")),None),"bookmark picker")
                edit=wait(lambda:next((e for e in windows(proc.pid,"Edit",picker)
                                       if user.GetDlgCtrlID(e) in (1001,1148)),None),"filename")
                user.SendMessageW(edit,0xb1,0,-1)
                user.SendMessageW(edit,0xc2,1,str(sample))
                user.PostMessageW(edit,0x100,13,1)
                preview=wait(lambda:next((d for d in windows(proc.pid,"#32770")
                                          if user.GetDlgItem(d,6)),None),"bookmark confirmation")
                prompt=" ".join(text_of(h) for h in windows(proc.pid,"Static",preview))
                assert "Add 2 bookmarks to " in prompt and "Reading / Field guide" in prompt,prompt
                user.PostMessageW(preview,0x111,response,0)
                wait(lambda:not user.IsWindow(preview),"bookmark response")
                if response==6:
                    page.wait_for_function("document.querySelector('#import-status').textContent.includes('Imported 2 bookmarks')")
                with sqlite3.connect(dbpath) as db:
                    count=db.execute("SELECT count(*) FROM bookmark_locations WHERE url LIKE 'https://example.org/%'").fetchone()[0]
                    assert count==(0 if response==7 else 2),count
            next_step()
            top=page.get_by_role("button",name="Across the top")
            sidebar=page.get_by_role("button",name="In the sidebar")
            assert sidebar.get_attribute("aria-pressed")=="true"
            top.focus()
            top.press("Space")
            page.wait_for_function("document.querySelector('[data-action=horizontal]').getAttribute('aria-pressed')==='true'")
            for scheme in ["light","dark"]:
                page.emulate_media(color_scheme=scheme,reduced_motion="reduce")
                assert top.locator(".layout-preview").evaluate("e=>getComputedStyle(e).display")=="block"
                assert page.locator("section:visible").evaluate("s=>getComputedStyle(s).animationName")== "none"
                capture("layout-"+scheme)
            page.locator("#back").press("Enter")
            next_step()
            assert top.get_attribute("aria-pressed")=="true"
            sidebar.press("Enter")
            page.wait_for_function("document.querySelector('[data-action=vertical]').getAttribute('aria-pressed')==='true'")
            page.emulate_media(forced_colors="active")
            assert top.evaluate("b=>getComputedStyle(b.querySelector('i')).forcedColorAdjust")== "none"
            page.emulate_media(forced_colors="none")
            next_step()
            capture("default-apps")
            next_step()
            assert page.locator("details").get_attribute("open") is None
            page.get_by_text("Optional Search mailing lists",exact=True).click()
            assert page.get_by_role("button",name="Search browser news…").is_visible()
            capture("optional-lists")
            assert page.locator("#next").inner_text()=="Finish"
            next_step()
            page.wait_for_function("document.title!=='Welcome to Silune'")
            def toggle_panel():
                from verify_profile_clearing import command
                command(proc.pid,hwnd,"Show or close side panel")
            ctx.route("https://chatgpt.com/**",lambda route:route.fulfill(content_type="text/html",body="<title>Chosen assistant</title>"))
            toggle_panel()
            def assistant_panel():
                page.wait_for_timeout(60)
                return next((p for p in ctx.pages if p.url.startswith("https://chatgpt.com/") and p.title()=="Chosen assistant"),None)
            opened=wait(assistant_panel,"chosen provider in side panel")
            toggle_panel()
            def panel_closed():
                page.wait_for_timeout(60)
                return opened.is_closed()
            wait(panel_closed,"closed assistant panel before opening Settings")
            def menu_for(label,choose=None):
                field=user.GetDlgItem(hwnd,380)
                if not user.IsWindowVisible(field):
                    chord(hwnd,0xbc,lambda:user.IsWindowVisible(field))
                user.SendMessageW(field,0x0c,0,label)
                user.PostMessageW(field,0x100,13,1)
                def empty():
                    return user.GetWindowTextLengthW(field)==0
                wait(empty,"reveal "+label)
                user.PostMessageW(hwnd,0x100,13,1)
                popup=wait(lambda:next(iter(windows(proc.pid,"#32768")),None),label)
                menu=user.SendMessageW(popup,0x1e1,0,0)
                from verify_native_bubbles import snapshot
                import win32gui
                image = snapshot(popup, client_only=False)
                px, py, _, _ = win32gui.GetWindowRect(popup)
                if pictures and label == "Tab layout":
                    image.save(pictures/"settings-tab-layout.png")
                result={}
                for i in range(user.GetMenuItemCount(menu)):
                    buf=c.create_unicode_buffer(100)
                    user.GetMenuStringW(menu,i,buf,len(buf),0x400)
                    bounds = w.RECT()
                    assert user.GetMenuItemRect(0,menu,i,c.byref(bounds))
                    assert (bounds.right-bounds.left)/(user.GetDpiForWindow(hwnd)/96)>65, "Native choice labels are clipped"
                    info=MenuInfo()
                    info.size=c.sizeof(info)
                    info.mask=0x80 | 0x100
                    assert user.GetMenuItemInfoW(menu,i,True,c.byref(info))
                    assert info.type & 0x100, "Choice menus must use Silune's shared theme"
                    # Owner-drawn items paint their swatches inside the row. Inspect
                    # actual pixels between the check gutter and the label.
                    scale = user.GetDpiForWindow(hwnd) / 96
                    y = (bounds.top + bounds.bottom) // 2 - py
                    left = bounds.left - px
                    background = image.getpixel((left + round(9 * scale), y))
                    sample = image.crop((left + round(35 * scale), y,
                                         left + round(61 * scale), y + 1))
                    result[buf.value] = any(sample.getpixel((x, 0)) != background for x in range(sample.width))
                if choose:
                    from verify_profile_clearing import menu as select_menu
                    select_menu(proc.pid,hwnd,choose)
                else:
                    user.PostMessageW(hwnd,0x1f,0,0)
                wait(lambda:not windows(proc.pid,"#32768"),"close popup")
                return result
            tabs=menu_for("Tab layout")
            assert len(tabs)==4 and all(tabs.values()),tabs
            backgrounds=menu_for("Home background")
            assert backgrounds["Dusk"] and backgrounds["Solid colour"] and backgrounds["Off"],backgrounds
            options=menu_for("Default assistant","No assistant")
            assert set(options)=={"ChatGPT","Claude","Gemini","Perplexity","No assistant"},options
            wait(lambda:saved_assistant()==(4,),"updated default from Settings")
            user.PostMessageW(hwnd,0x100,0x1b,1)
            wait(lambda:not user.IsWindowVisible(user.GetDlgItem(hwnd,380)),"close Settings")
            toggle_panel()
            def bookmarks_panel():
                page.wait_for_timeout(60)
                return next((p for p in ctx.pages if p.title()=="Bookmarks"),None)
            wait(bookmarks_panel,"local Bookmarks panel after opt out")
            return dict(default_assistant_settings_and_local_panel=True,first_run_assistant_choice_and_opt_out=True,icon_button_accessible_hover_press_both_themes=True,bookmark_scope_and_samples=True,bookmark_cancel_and_confirm=True,native_confirmed_selection=True,keyboard_switch_and_revisit=True,
                        light_and_dark=True,reduced_motion=True,forced_colors=True,
                        native_layout_menu=tabs,native_background_menu=backgrounds)
        finally:
            for hwnd in windows(proc.pid,"AerisPrototypeWindow"):
                user.PostMessageW(hwnd,0x10,0,0)
            try: proc.wait(6)
            except subprocess.TimeoutExpired: proc.terminate();proc.wait()


if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("exe",type=Path)
    parser.add_argument("--pictures",type=Path)
    parser.add_argument("--assistants-only", action="store_true")
    args=parser.parse_args()
    print(json.dumps(run(args.exe.resolve(),args.pictures,args.assistants_only),indent=2))
