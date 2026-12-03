"""Measure the composed navigation action on a real monitor with a disposable release stage."""
import argparse
import ctypes
from ctypes import wintypes
import hashlib
import json
from pathlib import Path
import shutil
import sqlite3
import tempfile
import time
from PIL import Image, ImageChops, ImageGrab, ImageDraw
import win32gui
from verify_browser_controls import application
from verify_fullscreen import foreground
from verify_link_preview import user, wait

def changes(a,b,threshold=5):
    return ImageChops.difference(a,b).convert('L').point(lambda x:255 if x>threshold else 0).histogram()[255]

def run(source, capture, baseline):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    original=user.GetForegroundWindow()
    cursor=wintypes.POINT()
    user.GetCursorPos(ctypes.byref(cursor))
    digest=hashlib.sha256(source.read_bytes()).hexdigest()
    results={}
    strips={}
    try:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
            folder=Path(tmp)
            exe=folder/'Silune.exe'
            shutil.copyfile(source,exe)
            stage=folder/'.silune-update'
            stage.mkdir()
            shutil.copyfile(exe,stage/'pending.exe')
            for mode in ['light','dark']:
                shots={}
                for present in [False,True]:
                    profile=folder/(mode+str(present))
                    data=profile/'AerisPrototype'
                    data.mkdir(parents=True)
                    with sqlite3.connect(data/'library.sqlite') as db:
                        db.executescript("CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL); INSERT INTO desktop_settings VALUES('updates.automatic',0),('updates.schedule',0); CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL); INSERT INTO visual_preferences VALUES('look.system',0); CREATE TABLE portable_update_stage(installation TEXT PRIMARY KEY COLLATE NOCASE,tag TEXT NOT NULL,sha256 TEXT NOT NULL);")
                        db.execute("INSERT INTO visual_preferences VALUES('look.manualDark',?)",(int(mode=='dark'),))
                        if present:db.execute("INSERT INTO portable_update_stage VALUES(?,?,?)",(str(exe),'v9.0.0',digest))
                    db.close()
                    with application(exe,str(profile),'--open-full','http://127.0.0.1:9/') as (proc,hwnd):
                        foreground(hwnd)
                        user.SetWindowPos(hwnd,-1,65,90,880,620,0x10)
                        wait(lambda:user.GetDlgItem(hwnd,0x75b),'update control')
                        child=user.GetDlgItem(hwnd,0x75b)
                        if present:wait(lambda:user.IsWindowVisible(child),'staged action')
                        user.SetCursorPos(70,360)
                        time.sleep(.45)
                        scale=user.GetDpiForWindow(hwnd)/96
                        ox,oy=win32gui.ClientToScreen(hwnd,(0,0))
                        r=win32gui.GetWindowRect(child) if present else tuple((ox if i%2==0 else oy)+round(d*scale) for i,d in enumerate((166,12,196,40)))
                        expected=tuple((ox if i%2==0 else oy)+round(d*scale) for i,d in enumerate((166,12,196,40)))
                        assert max(abs(s-t) for s,t in zip(r,expected))<=1,(r,expected)
                        left,top,right,bottom=r
                        def snap():
                            return ImageGrab.grab(r,all_screens=True,include_layered_windows=True).convert('RGB')
                        if not present:
                            assert not user.IsWindowVisible(child)
                            shots['Absent']=snap()
                            continue
                        pos=((left+right)//2,(top+bottom)//2)
                        assert win32gui.WindowFromPoint(pos)==child
                        shots['Idle']=snap()
                        user.SetCursorPos(*pos)
                        time.sleep(.18)
                        shots['Hover']=snap()
                        user.SetCursorPos(70,360)
                        user.PostMessageW(hwnd,0x100,0x75,1)
                        time.sleep(.22)
                        shots['Focus']=snap()
                        user.SetCursorPos(*pos)
                        time.sleep(.13)
                        prepress=snap()
                        user.mouse_event(0x0002,0,0,0,0)
                        try:
                            wait(lambda: user.SendMessageW(child,0xf2,0,0)&4,'native press')
                            time.sleep(.15)
                            shots['Pressed']=snap()
                        finally:
                            user.SetCursorPos(70,360)
                            user.SendMessageW(child,0x1f,0,0)
                            user.mouse_event(0x0004,0,0,0,0)
                        user.SetCursorPos(70,360)
                        time.sleep(.2)
                        name=win32gui.GetWindowText(child)
                        assert 'Restart to update' in name and 'v9.0.0' in name
                        while_visible=ImageGrab.grab((left-round(90*scale),top,right,bottom),all_screens=True,include_layered_windows=True).convert('RGB')
                empty,idle=shots['Absent'],shots['Idle']
                def corners(im):
                    return [im.getpixel(c) for c in [(1,1),(im.width-2,1),(1,im.height-2),(im.width-2,im.height-2)]]
                def dominant(im):return max(im.getcolors(im.width*im.height),key=lambda i:i[0])[1]
                ambient=dominant(empty)
                glyph=sum(n for n,p in idle.getcolors(idle.width*idle.height) if max(abs(a-b) for a,b in zip(p,ambient))>36)
                corner=max(max(abs(a-b) for a,b in zip(rgb,ambient)) for rgb in corners(idle))
                entry={'width_px':idle.width,'height_px':idle.height,'absent_color':ambient,'idle_color':dominant(idle),'glyph_pixels':glyph,'idle_corner_max_difference':corner,'hover_pixels':changes(idle,shots['Hover']),'focus_pixels':changes(idle,shots['Focus']),'press_pixels':changes(prepress,shots['Pressed']),'accessibility_name':name}
                results[mode]=entry
                strips[mode]=[while_visible,*shots.values()]
        if capture:
            canvas=Image.new('RGB',(650,115),'#e5e7e6')
            draw=ImageDraw.Draw(canvas)
            headers=['Navigation','Absent','Idle','Hover','Focus','Pressed']
            xs=[25,180,270,360,450,540]
            for x,t in zip(xs,headers):draw.text((x,4),t,fill='#202523')
            for i,(theme,row) in enumerate(strips.items()):
                for x,img in zip(xs,row):canvas.paste(img,(x,28+i*44))
                draw.text((599,35+i*44),theme.capitalize(),fill='#26342d')
            capture.parent.mkdir(parents=True,exist_ok=True)
            canvas.save(capture)
        if not baseline:
            for mode,m in results.items():
                assert m['idle_corner_max_difference']<18,(mode,m)
                assert 10<=m['glyph_pixels']<m['width_px']*m['height_px']*.42,(mode,m)
                assert min(m[k] for k in ('hover_pixels','focus_pixels','press_pixels'))>5,(mode,m)
        return {'executable_sha256':digest,'observation':'Physical Windows desktop, screen capture includes layered windows. Each theme uses disposable profiles for the absent and staged cases. The pressed state is photographed during a physical pointer down; the release is cancelled outside the control.','modes':results}
    finally:
        user.SetCursorPos(cursor.x,cursor.y)
        if user.IsWindow(original):user.SetForegroundWindow(original)
if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('exe',type=Path)
    parser.add_argument('--capture',type=Path)
    parser.add_argument('--baseline',action='store_true')
    args=parser.parse_args()
    print(json.dumps(run(args.exe.resolve(),args.capture,args.baseline),indent=2))
