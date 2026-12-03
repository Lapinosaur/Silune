"""Build and relaunch the local Windows development browser after source changes."""
import ctypes
from ctypes import wintypes
import hashlib
import logging
import msvcrt
import os
from pathlib import Path
import shutil
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]
STATE = ROOT / "dist" / "watch"
SOURCES = ("src", "web", "assets", ".cargo")
MANIFESTS = ("build.rs", "Cargo.toml", "Cargo.lock", "tsconfig.json", "package.json", "package-lock.json", "rust-toolchain.toml")
WINDOW_CLASS = "AerisPrototypeWindow"
kernel = ctypes.WinDLL("kernel32", use_last_error=True)
user = ctypes.WinDLL("user32", use_last_error=True)
kernel.FindFirstChangeNotificationW.argtypes = [wintypes.LPCWSTR, wintypes.BOOL, wintypes.DWORD]
kernel.FindFirstChangeNotificationW.restype = wintypes.HANDLE
kernel.FindNextChangeNotification.argtypes = [wintypes.HANDLE]
kernel.FindCloseChangeNotification.argtypes = [wintypes.HANDLE]
kernel.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
user.SendMessageTimeoutW.argtypes = [wintypes.HWND,wintypes.UINT,wintypes.WPARAM,wintypes.LPARAM,wintypes.UINT,wintypes.UINT,ctypes.POINTER(ctypes.c_size_t)]
user.PostMessageW.argtypes = [wintypes.HWND,wintypes.UINT,wintypes.WPARAM,wintypes.LPARAM]
user.GetWindowThreadProcessId.argtypes = [wintypes.HWND,ctypes.POINTER(wintypes.DWORD)]
user.GetClassNameW.argtypes = [wintypes.HWND,wintypes.LPWSTR,ctypes.c_int]
user.SetForegroundWindow.argtypes = [wintypes.HWND]

def signature():
    paths = [ROOT / name for name in MANIFESTS]
    for directory in SOURCES:
        paths.extend((ROOT / directory).rglob("*"))
    result = {}
    for path in paths:
        try:
            if path.is_file():
                stat = path.stat()
                result[path.relative_to(ROOT).as_posix()] = (stat.st_mtime_ns, stat.st_size)
        except FileNotFoundError:
            continue
    return result

class Notifications:
    def __init__(self):
        self.handles = {}
        self.refresh()

    def refresh(self):
        for name in (".", *SOURCES):
            path = ROOT / name
            if name not in self.handles and path.is_dir():
                handle = kernel.FindFirstChangeNotificationW(str(path), name != ".", 0x1f)
                if handle not in (None, ctypes.c_void_p(-1).value):
                    self.handles[name] = handle

    def changed(self):
        changed = False
        for name, handle in tuple(self.handles.items()):
            if kernel.WaitForSingleObject(handle, 0) == 0:
                changed = True
                if not kernel.FindNextChangeNotification(handle):
                    kernel.FindCloseChangeNotification(handle)
                    del self.handles[name]
        if changed:
            self.refresh()
        return changed

    def close(self):
        for handle in self.handles.values():
            kernel.FindCloseChangeNotification(handle)

def window_for(pid):
    found = []
    callback_type = ctypes.WINFUNCTYPE(wintypes.BOOL,wintypes.HWND,wintypes.LPARAM)
    @callback_type
    def visit(hwnd, _):
        owner = wintypes.DWORD()
        user.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        if owner.value == pid:
            name = ctypes.create_unicode_buffer(128)
            user.GetClassNameW(hwnd, name, len(name))
            if name.value == WINDOW_CLASS:
                found.append(hwnd)
                return False
        return True
    user.EnumWindows(visit, 0)
    return next(iter(found),None)

def stage(executable):
    with executable.open("rb") as source:
        digest = hashlib.file_digest(source, "sha256").hexdigest()
    folder = STATE / "builds" / digest[:16]
    folder.mkdir(parents=True, exist_ok=True)
    result = folder / "Silune.exe"
    if not result.exists():
        temporary = folder / "Silune.tmp"
        shutil.copy2(executable, temporary)
        temporary.replace(result)
    note = STATE / "latest.tmp"
    note.write_text(str(result), encoding="utf8")
    note.replace(STATE / "latest.txt")
    builds = sorted(
        (entry for entry in folder.parent.iterdir()
         if len(entry.name) == 16 and all(c in "0123456789abcdef" for c in entry.name)
         and entry.is_dir() and not (entry.stat(follow_symlinks=False).st_file_attributes & 0x400) and not entry.is_symlink()),
        key=lambda entry: entry.stat().st_mtime_ns,
        reverse=True,
    )
    for old in builds[3:]:
        if old != folder:
            try:
                (old / "Silune.exe").unlink(missing_ok=True)
                old.rmdir()
            except OSError:
                # Windows locks builds that are still running.
                pass
    return result

def launch(path):
    proc = subprocess.Popen([str(path)], cwd=path.parent, env=dict(os.environ, SILUNE_DEV_WATCH="1"))
    (STATE / "browser.pid").write_text(str(proc.pid))
    logging.info("Started %s (PID %s)", path, proc.pid)
    return proc

def supervise():
    latest_file = STATE / "latest.txt"
    latest = Path(latest_file.read_text(encoding="utf8")) if latest_file.exists() else None
    proc = launch(latest) if latest and latest.is_file() else None
    watcher = Notifications()
    snapshot = signature()
    changed_at = time.monotonic()
    build = None
    output = None
    pending = None
    closing = False
    next_reload_check = 0.0
    last_check = time.monotonic()
    try:
        while True:
            now = time.monotonic()
            if proc and proc.poll() is not None:
                if not closing:
                    return
                proc = launch(pending)
                closing = False
                pending = None
            if watcher.changed() or now - last_check >= 30:
                last_check = now
                current = signature()
                if current != snapshot:
                    if not closing:
                        pending = None
                    snapshot = current
                    changed_at = now
            if build and build.poll() is not None:
                output.close()
                output = None
                if build.returncode:
                    logging.error("Build failed. See build.log")
                elif signature() == building:
                    binary = ROOT / "target" / "x86_64-pc-windows-msvc" / "release" / "silune.exe"
                    ready = stage(binary)
                    if not proc:
                        proc = launch(ready)
                    elif Path(proc.args[0]) != ready:
                        pending = ready
                else:
                    snapshot = signature()
                    changed_at = now
                build = None
            if build is None and changed_at is not None and now-changed_at > .6:
                building = snapshot
                changed_at = None
                output = (STATE / "build.log").open("w", encoding="utf8")
                logging.info("Building current sources")
                cargo = shutil.which("cargo") or str(Path.home() / ".cargo" / "bin" / "cargo.exe")
                build = subprocess.Popen([cargo,"build","--release","--locked","--target","x86_64-pc-windows-msvc"], cwd=ROOT, stdout=output, stderr=subprocess.STDOUT, creationflags=subprocess.CREATE_NO_WINDOW)
            if proc and pending and not closing and not build and changed_at is None and now >= next_reload_check:
                hwnd = window_for(proc.pid)
                next_reload_check = now + 1.0
                ready = ctypes.c_size_t()
                if hwnd and user.SendMessageTimeoutW(hwnd, 0x8000+0x496, 0, 0, 2, 1000, ctypes.byref(ready)) and ready.value:
                    # Ask only our own browser to save and close. Never terminate a user's browser.
                    closing = bool(user.PostMessageW(hwnd, 0x10, 0, 0))
            time.sleep(.3)
    finally:
        watcher.close()
        if output:
            output.close()
        (STATE / "browser.pid").unlink(missing_ok=True)

def main():
    STATE.mkdir(parents=True, exist_ok=True)
    logging.basicConfig(filename=STATE/"watch.log", level=logging.INFO, format="%(asctime)s %(message)s")
    with (STATE / "watch.lock").open("a+b") as lock:
        lock.seek(0)
        try:
            msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
        except OSError:
            try:
                hwnd = window_for(int((STATE / "browser.pid").read_text()))
                if hwnd:
                    user.SetForegroundWindow(hwnd)
            except (OSError,ValueError):
                pass
            return
        try:
            supervise()
        except Exception:
            logging.exception("Development watcher stopped")
            raise

if __name__ == "__main__":
    main()
