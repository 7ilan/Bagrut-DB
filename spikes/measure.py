"""Launch a spike and measure or drive it. Only ever touches the process it started.

python measure.py EXE [--env K=V ...] [--shot out.png] [--idle SEC] [--scroll SEC] [--dark X,Y] [--keep-args ...]
Messages are posted to the spike's own window. Nothing is typed into any other window.
"""
import argparse, ctypes as C, json, os, subprocess, sys, time
from ctypes import wintypes as W
import psutil
from PIL import Image

u, g, k, ps = C.WinDLL("user32", use_last_error=True), C.WinDLL("gdi32"), C.WinDLL("kernel32"), C.WinDLL("psapi")
u.SetProcessDpiAwarenessContext(C.c_void_p(-4))
for f, r, a in [(u.GetDC, W.HDC, [W.HWND]), (g.CreateCompatibleDC, W.HDC, [W.HDC]), (g.CreateCompatibleBitmap, W.HBITMAP, [W.HDC, C.c_int, C.c_int]),
                (g.SelectObject, W.HGDIOBJ, [W.HDC, W.HGDIOBJ]), (u.PrintWindow, W.BOOL, [W.HWND, W.HDC, W.UINT]), (g.DeleteObject, W.BOOL, [W.HGDIOBJ]),
                (g.DeleteDC, W.BOOL, [W.HDC]), (u.ReleaseDC, C.c_int, [W.HWND, W.HDC]), (g.GetPixel, W.DWORD, [W.HDC, C.c_int, C.c_int]),
                (u.PostMessageW, W.BOOL, [W.HWND, W.UINT, C.c_size_t, C.c_ssize_t]), (k.OpenProcess, W.HANDLE, [W.DWORD, W.BOOL, W.DWORD]),
                (g.GetDIBits, C.c_int, [W.HDC, W.HBITMAP, W.UINT, W.UINT, C.c_void_p, C.c_void_p, W.UINT]), (u.GetForegroundWindow, W.HWND, []),
                (ps.GetProcessMemoryInfo, W.BOOL, [W.HANDLE, C.c_void_p, W.DWORD]), (k.CloseHandle, W.BOOL, [W.HANDLE])]:
    f.restype, f.argtypes = r, a


class Mem(C.Structure):
    _fields_ = [("cb", W.DWORD), ("faults", W.DWORD)] + [(n, C.c_size_t) for n in
        "peak_ws ws a b c d pagefile peak_pagefile private private_ws shared_commit".split()]


def window(pid):
    found = []
    @C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
    def cb(h, _):
        p = W.DWORD(); u.GetWindowThreadProcessId(W.HWND(h), C.byref(p))
        r = W.RECT(); u.GetClientRect(W.HWND(h), C.byref(r))
        if p.value == pid and u.IsWindowVisible(W.HWND(h)) and r.right > 200: found.append(h)
        return True
    u.EnumWindows(cb, 0)
    return found[0] if found else None


def grab(h, full=True):
    """Client area through PrintWindow(PW_CLIENTONLY | PW_RENDERFULLCONTENT). full=False: just the marker pixel."""
    r = W.RECT(); u.GetClientRect(W.HWND(h), C.byref(r))
    w, hh = r.right, r.bottom
    dc = u.GetDC(None); m = g.CreateCompatibleDC(dc); b = g.CreateCompatibleBitmap(dc, w, hh); old = g.SelectObject(m, b)
    u.PrintWindow(h, m, 3)
    if full:
        hdr = (C.c_byte * 40)(); C.memmove(hdr, bytes(W.DWORD(40)) + bytes(C.c_int(w)) + bytes(C.c_int(-hh)) + bytes(W.WORD(1)) + bytes(W.WORD(32)), 16)
        buf = C.create_string_buffer(w * hh * 4); g.SelectObject(m, old); g.GetDIBits(dc, b, 0, hh, buf, hdr, 0)
        out = Image.frombuffer("RGB", (w, hh), buf, "raw", "BGRX", 0, 1).copy()
    else:
        out = g.GetPixel(m, 5, 5); g.SelectObject(m, old)
    g.DeleteObject(b); g.DeleteDC(m); u.ReleaseDC(None, dc)
    return out


def tree(p):
    return [p] + p.children(recursive=True)


def cpu(p):
    return sum(sum(q.cpu_times()[:2]) for q in tree(p))


def mem(p):
    t = [0, 0]
    for q in tree(p):
        h = k.OpenProcess(0x410, False, q.pid); m = Mem(); m.cb = C.sizeof(m)
        if ps.GetProcessMemoryInfo(h, C.byref(m), m.cb): t[0] += m.private_ws; t[1] += m.private
        k.CloseHandle(h)
    return [round(x / 2**20, 1) for x in t]


def lp(x, y): return (y & 0xffff) << 16 | x & 0xffff


def main():
    a = argparse.ArgumentParser(); a.add_argument("exe"); a.add_argument("--env", nargs="*", default=[]); a.add_argument("--shot")
    a.add_argument("--idle", type=float, default=0); a.add_argument("--scroll", type=float, default=0); a.add_argument("--noinput", action="store_true")
    a.add_argument("--at", default="0.6,0.5"); a.add_argument("--click"); a.add_argument("--keys", help="posted to the window: VK names, or he:/en: to switch its layout"); a.add_argument("--drag", help="x0,y0,x1,y1"); a.add_argument("--settle", type=float, default=0); a.add_argument("--size", help="WxH outer window size"); a.add_argument("--timeout", type=float, default=15); a.add_argument("--focus", action="store_true"); a.add_argument("--wait", type=float, default=1.5)
    o = a.parse_args(); out = {"exe_mb": round(os.path.getsize(o.exe) / 2**20, 2)}
    t0 = time.perf_counter()
    log = os.path.join(os.environ["TEMP"], f"spike-frame-{os.getpid()}.txt")
    env = os.environ | dict(e.split("=", 1) for e in o.env) | {"SPIKE_T0": str(time.time_ns() // 1000), "SPIKE_FRAMELOG": log}
    proc = subprocess.Popen([o.exe], env=env); p = psutil.Process(proc.pid)
    try:
        h = None
        while time.perf_counter() - t0 < o.timeout:
            h = h or window(proc.pid)
            if h and grab(h, False) == 0x5a1ec8: break
            time.sleep(0.02)
        out["marker_visible_ms"] = round((time.perf_counter() - t0) * 1000)
        time.sleep(o.wait)
        if o.size: u.SetWindowPos(W.HWND(h), None, 0, 0, *map(int, o.size.split("x")), 0x14); time.sleep(0.7)
        r = W.RECT(); u.GetClientRect(W.HWND(h), C.byref(r)); fx, fy = map(float, o.at.split(",")); x, y = int(r.right * fx), int(r.bottom * fy)
        out["client"] = [r.right, r.bottom]
        if o.click:
            for c in o.click.split(";"):
                cx, cy = (int(v) for v in c.split(","))
                for msg, w in [(0x200, 0), (0x201, 1), (0x202, 0)]: u.PostMessageW(h, msg, w, lp(cx, cy)); time.sleep(0.05)
            time.sleep(0.5)
        if o.focus: u.PostMessageW(h, 0x7, 0, 0); time.sleep(0.2)
        if o.drag:
            x0, y0, x1, y1 = (int(v) for v in o.drag.split(","))
            for msg, w, cx, cy in [(0x200, 0, x0, y0), (0x201, 1, x0, y0), (0x200, 1, (x0 + x1) // 2, y0), (0x200, 1, x1, y1), (0x202, 0, x1, y1)]:
                u.PostMessageW(h, msg, w, lp(cx, cy)); time.sleep(0.08)
        names = {"LEFT": 0x25, "RIGHT": 0x27, "HOME": 0x24, "END": 0x23, "BACK": 8, "DEL": 0x2E, "SPACE": 0x20}
        for key in (o.keys or "").split():
            if key in ("he:", "en:"):
                u.LoadKeyboardLayoutW.restype = C.c_void_p
                u.PostMessageW(h, 0x50, 0, u.LoadKeyboardLayoutW("0000040d" if key == "he:" else "00000409", 0x80) or 0)
            else:
                vk = names.get(key) or ord(key); sc = u.MapVirtualKeyW(vk, 0) << 16 | (0x1000000 if 0x20 < vk < 0x2F else 0)
                u.PostMessageW(h, 0x100, vk, 1 | sc); u.PostMessageW(h, 0x101, vk, 1 | sc | 0xC0000000 - (1 << 32))
            time.sleep(0.08)
        if o.idle:
            time.sleep(3); c = cpu(p); time.sleep(o.idle); out["idle_cpu_ms"] = round((cpu(p) - c) * 1000); out["idle_private_ws_commit_mb"] = mem(p)
            out["processes"] = len(tree(p))
        if o.scroll:
            pt = W.POINT(x, y); u.ClientToScreen(W.HWND(h), C.byref(pt))
            c, t, n = cpu(p), time.perf_counter(), 0
            while time.perf_counter() - t < o.scroll:
                if not o.noinput:
                    u.PostMessageW(h, 0x200, 0, lp(x, y))
                    u.PostMessageW(h, 0x20A, (-120 if n // 60 % 2 == 0 else 120) << 16 & 0xffffffff, lp(pt.x, pt.y))
                n += 1; time.sleep(1 / 30)
            out["scroll_cpu_pct_of_core"] = round((cpu(p) - c) / (time.perf_counter() - t) * 100, 1); out["scroll_mem_mb"] = mem(p)
        time.sleep(o.settle)
        if o.shot: grab(h).save(o.shot)
        if os.path.exists(log): out["app_first_frame_ms"] = round(int(open(log).read()) / 1000); os.remove(log)
        out["alive"] = proc.poll() is None
    finally:
        for q in tree(p) if proc.poll() is None else []:
            try: q.kill()
            except psutil.Error: pass
    print(json.dumps(out))


main()
