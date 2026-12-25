"""Installs the app on a throwaway Windows machine, uses it like a person would, and prints pictures of it into the log."""
import base64, ctypes, glob, io, os, sqlite3, subprocess, sys, time
from ctypes import wintypes
from PIL import ImageGrab
HERE = os.path.dirname(os.path.abspath(__file__)); u = ctypes.windll.user32
LOCAL = os.environ['LOCALAPPDATA']; APP = os.path.join(LOCAL, 'Programs', 'stremio-mctv'); DATA = os.path.join(LOCAL, 'stremio-mctv')
try: ctypes.windll.shcore.SetProcessDpiAwareness(2)
except Exception: u.SetProcessDPIAware()
def say(*a): print(time.strftime('%H:%M:%S'), *a, flush=True)
def shot(name, box=None, w=1280, q=58):
    im = ImageGrab.grab(box, all_screens=False).convert('RGB'); size = im.size
    if im.width > w: im = im.resize((w, round(im.height * w / im.width)))
    b = io.BytesIO(); im.save(b, 'JPEG', quality=q); t = base64.b64encode(b.getvalue()).decode()
    print(f'PIC {name} {size}', flush=True)
    for i in range(0, len(t), 4000): print('P|' + t[i:i + 4000], flush=True)
    print('END', flush=True)
def find(title='Stremio TV'):
    got = []
    @ctypes.WINFUNCTYPE(ctypes.c_bool, wintypes.HWND, wintypes.LPARAM)
    def each(h, _):
        t = ctypes.create_unicode_buffer(200); u.GetWindowTextW(h, t, 200)
        if t.value == title and u.IsWindowVisible(h): got.append(h)
        return True
    u.EnumWindows(each, 0); return got[0] if got else None
def windows():
    @ctypes.WINFUNCTYPE(ctypes.c_bool, wintypes.HWND, wintypes.LPARAM)
    def each(h, _):
        t = ctypes.create_unicode_buffer(200); u.GetWindowTextW(h, t, 200); c = ctypes.create_unicode_buffer(200); u.GetClassNameW(h, c, 200); r = wintypes.RECT(); u.GetWindowRect(h, ctypes.byref(r))
        if u.IsWindowVisible(h) and r.right > r.left: say('  window', hex(h), repr(t.value), c.value, (r.left, r.top, r.right, r.bottom))
        return True
    u.EnumWindows(each, 0)
def click(x, y, right=False, hold=.07):
    u.SetCursorPos(x, y); time.sleep(.2); u.mouse_event(8 if right else 2, 0, 0, 0, 0); time.sleep(hold); u.mouse_event(16 if right else 4, 0, 0, 0, 0)
def move(x, y): u.SetCursorPos(x - 3, y); time.sleep(.05); u.SetCursorPos(x, y)
def key(vk): u.keybd_event(vk, 0, 0, 0); time.sleep(.05); u.keybd_event(vk, 0, 2, 0)
def wheel(n, times=1):
    for _ in range(times): u.mouse_event(0x800, 0, 0, ctypes.c_ulong(n * 120).value, 0); time.sleep(.05)
def running(): return b'stremio-native.exe' in subprocess.run(['tasklist', '/fi', 'imagename eq stremio-native.exe'], capture_output=True).stdout
def about(): say(subprocess.run(['tasklist', '/fi', 'imagename eq stremio-native.exe'], capture_output=True, text=True).stdout.strip().splitlines()[-1])
def start(env={}):
    t = time.time(); subprocess.Popen([os.path.join(APP, 'stremio-native.exe')], cwd=APP, env={**os.environ, **env})
    while time.time() - t < 60 and not find(): time.sleep(.1)
    h = find(); say('window after', round(time.time() - t, 1), 's' if h else 's: NONE'); return h
def close():
    h = find(); t = time.time()
    if h: u.PostMessageW(h, 0x10, 0, 0)
    while running() and time.time() - t < 20: time.sleep(.2)
    say('closed after', round(time.time() - t, 1), 's' if not running() else 's: STILL THERE')
    if running(): subprocess.run(['taskkill', '/f', '/im', 'stremio-native.exe'], capture_output=True); time.sleep(1)
def log(n=60, only=None):
    f = os.path.join(DATA, 'logs', 'stremio.log')
    if not os.path.exists(f): say('no log'); return
    lines = [l for l in open(f, encoding='utf-8', errors='replace').read().splitlines() if 'title-bar color' not in l and 'metahub' not in l]
    for l in [l for l in lines if not only or any(w in l for w in only)][-n:]: print('  |', l[:300], flush=True)
def fresh_log():
    f = os.path.join(DATA, 'logs', 'stremio.log'); global LOGGED; LOGGED = os.path.getsize(f) if os.path.exists(f) else 0
def config(**k):
    import json; c = sqlite3.connect(os.path.join(DATA, 'stremio.db')); v = json.loads(c.execute("SELECT value FROM settings WHERE key='app_config'").fetchone()[0]); v.update(k); c.execute("UPDATE settings SET value=? WHERE key='app_config'", (json.dumps(v),)); c.commit(); c.close()
def memory():
    t = subprocess.run(['powershell', '-c', 'Get-Process stremio-native | ForEach-Object { "{0} MB private, {1} MB working, {2} s of cpu, {3} threads, {4} handles" -f [int]($_.PrivateMemorySize64/1MB), [int]($_.WorkingSet64/1MB), [int]$_.CPU, $_.Threads.Count, $_.HandleCount }'], capture_output=True, text=True).stdout.strip(); say(t)
def flag(words): open(os.path.join(HERE, 'flags'), 'w').write(words)
def write(text):
    for ch in text:
        k = u.VkKeyScanW(ord(ch)); shift, ctrlalt = k & 0x100, (k & 0x600) == 0x600
        if ctrlalt: u.keybd_event(0x11, 0, 0, 0); u.keybd_event(0x12, 0, 0, 0)
        if shift: u.keybd_event(0x10, 0, 0, 0)
        key(k & 0xff); time.sleep(.02)
        if shift: u.keybd_event(0x10, 0, 2, 0)
        if ctrlalt: u.keybd_event(0x12, 0, 2, 0); u.keybd_event(0x11, 0, 2, 0)
def power(code): say(subprocess.run(['powershell', '-c', code], capture_output=True, text=True).stdout.strip())
def files(d): say('  files in', d, [(f, os.path.getsize(os.path.join(d, f))) for f in sorted(os.listdir(d))])
def place(w, h):
    x = find(); u.SetWindowPos(x, 0, 0, 0, w, h, 0x14); u.SetForegroundWindow(x); time.sleep(1.5)
exec(open(os.path.join(HERE, 'steps.py'), encoding='utf-8').read())
