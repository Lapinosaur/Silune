"""Check which UI the toolbar opens with zero, one, or several enabled extensions."""
import ctypes
import json
from pathlib import Path
import sqlite3
import sys
import tempfile
from comtypes.client import CreateObject

import win32gui
from verify_browser_controls import chord
from verify_parked_tab_archive import debug_app, history_view
from verify_link_preview import user, wait, windows
from verify_menu_tree import rounded, submenu
from verify_settings_accessibility import Settings, ui


def labels(hwnd):
    menu=user.SendMessageW(hwnd,0x1e1,0,0)
    result=[]
    for i in range(user.GetMenuItemCount(menu)):
        label=ctypes.create_unicode_buffer(256)
        user.GetMenuStringW(menu,i,label,len(label),0x400)
        if label.value:
            result.append(label.value)
    return result


def install_fixtures(hwnd, pid, folders, *, on_click=False):
    settings = Settings(CreateObject(ui.CUIAutomation, interface=ui.IUIAutomation), hwnd)
    settings.button("Extensions").Invoke()
    for folder in folders:
        if on_click:
            settings.button("Extension access").Invoke()
        settings.button("Load for on-click access" if on_click else "Load unpacked extension").Invoke()
        picker = wait(lambda: next(iter(windows(pid, "#32770")), None), "extension folder picker")
        field = wait(lambda: next((e for e in windows(pid, "Edit", picker)
                                   if user.GetDlgCtrlID(e) in (1001, 1148, 1152)), None), "folder field")
        user.SendMessageW(field, 0xb1, 0, -1)
        user.SendMessageW(field, 0xc2, 1, str(folder))
        user.PostMessageW(field, 0x100, 13, 1)
        def folder_reached():
            return not user.IsWindowVisible(picker) or any(
                folder.name in win32gui.GetWindowText(bar) for bar in windows(pid, "ToolbarWindow32", picker))
        wait(folder_reached, "selected extension folder")
        if user.IsWindowVisible(picker):
            user.PostMessageW(user.GetDlgItem(picker, 1), 0xf5, 0, 0)
        wait(lambda: not user.IsWindowVisible(picker), "folder picker closed")
        if on_click:
            settings.button("Back to Extensions").Invoke()
        settings.button(folder.name)
    settings.button("Close Settings").Invoke()
    wait(lambda: not user.IsWindowVisible(settings.search), "Settings closed")


def run(exe):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    for count,right in [(0,False),(1,False),(2,False),(2,True)]:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
            titles=["Fixture A","Fixture B"][:count]
            folders=[]
            for title in titles:
                folder=Path(root)/title
                folder.mkdir()
                (folder/"manifest.json").write_text(json.dumps({"manifest_version":3,"name":title,
                    "version":"1","action":{"default_popup":"popup.html"}}),encoding="utf-8")
                (folder/"popup.html").write_text("<title>Fixture popup</title>",encoding="utf-8")
                folders.append(folder)
            data=Path(root)/"AerisPrototype"
            data.mkdir()
            with sqlite3.connect(data/"library.sqlite") as db:
                db.executescript("""
                    CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                    CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                    INSERT INTO desktop_settings VALUES('welcome_complete',1),('updates.schedule',0);
                    CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                    INSERT INTO visual_preferences VALUES('look.system',0),('sidebar.doorsUp',0),('address.shown',0);
                """)
                db.execute("INSERT INTO visual_preferences VALUES(?,?)",("tabs.layout",int(right)))
                db.execute("INSERT INTO session VALUES(1,?)",
                    [json.dumps({"active":0,"side_width":260,"tabs":[{"url":"aeris://history"}],"dark":True})])
            with debug_app(exe,root) as (proc,hwnd,ctx):
                history_view(ctx)
                if folders:
                    install_fixtures(hwnd, proc.pid, folders)
                scale=user.GetDpiForWindow(hwnd)/96
                height=win32gui.GetClientRect(hwnd)[3]
                width=win32gui.GetClientRect(hwnd)[2]
                x=width-round((260-61)*scale) if right else round(61*scale)
                point=x | ((height-round(26*scale))<<16)
                user.SendMessageW(hwnd,0x200,0,point)
                user.SendMessageW(hwnd,0x2a1,0,point)
                def quick_actions():
                    for popup in windows(proc.pid,"Static"):
                        items = {win32gui.GetWindowText(b) for b in windows(proc.pid,"Button",popup)}
                        if "Manage extensions" in items:
                            return items
                    return None
                assert wait(quick_actions, "Extensions hover menu") == {"Manage extensions", *titles}
                user.PostMessageW(hwnd,0x201,1,point)
                user.PostMessageW(hwnd,0x202,0,point)
                search = user.GetDlgItem(hwnd, 380)
                wait(lambda: user.IsWindowVisible(search), "primary click opens extension settings")
                chord(hwnd, 0xbc, lambda: not user.IsWindowVisible(search))
                def actions_menu():
                    return next(iter(windows(proc.pid, "#32768")), None)
                if count==0:
                    chord(hwnd, ord("E"), lambda: user.IsWindowVisible(search), shift=True)
                    wait(lambda:user.IsWindowVisible(user.GetDlgItem(hwnd,380)),"empty toolbar opens settings")
                    assert not windows(proc.pid,"#32768")
                    continue
                menu = chord(hwnd, ord("E"), actions_menu, shift=True)
                assert labels(menu)==["Manage extensions","Open in side panel",*reversed(titles)],labels(menu)
                l,t,r,b = win32gui.GetWindowRect(menu)
                _,anchor_y = win32gui.ClientToScreen(hwnd,(x,height-round(44*scale)))
                assert 3*scale <= anchor_y-b <= 10*scale,(right,b,anchor_y)
                anchor_x = win32gui.ClientToScreen(hwnd,(x,0))[0]
                assert (l<=anchor_x<=r)
                if right: assert r-anchor_x<30*scale
                else: assert anchor_x-l<30*scale
                handle=user.SendMessageW(menu,0x1e1,0,0)
                last=user.GetMenuItemCount(handle)-1
                assert user.GetMenuItemID(handle,last)==1,"original primary action is nearest the trigger"
                rounded(menu)
                if count==1:
                    user.PostMessageW(menu,0x102,ord("f"),1)
                    popup=wait(lambda:next(iter(windows(proc.pid,"AerisExtensionPopup")),None),"extension popup")
                    popup_rect=win32gui.GetWindowRect(popup)
                    assert 3*scale<=anchor_y-popup_rect[3]<=10*scale,(popup_rect,anchor_y)
                    user.PostMessageW(popup,0x10,0,0)
                    wait(lambda:not windows(proc.pid,"AerisExtensionPopup"),"popup dismissed")
                    menu = chord(hwnd, ord("E"), actions_menu, shift=True)
                if count>1:
                    child=submenu(proc.pid,menu,"Open in side panel")
                    assert labels(child)==titles,labels(child)
                    user.SendMessageW(child,0x1e5,0,0)
                    def panel_hint():
                        return next((h for h in windows(proc.pid,"Static") if "beside this tab" in win32gui.GetWindowText(h)),None)
                    hint=wait(panel_hint,"panel command hint")
                    a,b,c,d=win32gui.GetWindowRect(hint)
                    for other in [menu,child]:
                        l,t,r,bt=win32gui.GetWindowRect(other)
                        assert c<=l or a>=r or d<=t or b>=bt,"hint must leave all open menus readable"
                    user.PostMessageW(child,0x100,0x25,1)
                    wait(lambda:not user.IsWindowVisible(child),"Left returns to toolbar actions")
                # M uniquely identifies Manage extensions through the menu's keyboard handler.
                user.PostMessageW(menu,0x102,ord("m"),1)
                wait(lambda:user.IsWindowVisible(user.GetDlgItem(hwnd,380)),"management opens settings")
    return {"empty_direct_settings":True,"single_panel_action":True,"multiple_panels_submenu":True,"footer_order_and_placement_on_both_sides":True,"hints_clear_menu_chain":True}

if __name__=="__main__":
    print(json.dumps(run(Path(sys.argv[1]).resolve())))
