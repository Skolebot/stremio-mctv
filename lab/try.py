"""Puts the Safari look into the Firefox of a throwaway Windows machine, uses it like a person would, and prints pictures of it into the log."""
import base64, ctypes, glob, io, json, os, shutil, subprocess, sys, time
from ctypes import wintypes
from PIL import ImageGrab
HERE = os.path.dirname(os.path.abspath(__file__)); ROOT = os.path.dirname(HERE); u = ctypes.windll.user32
FOX = os.path.join(os.environ['ProgramFiles'], 'Mozilla Firefox', 'firefox.exe'); PROFILES = os.path.join(os.environ['APPDATA'], 'Mozilla', 'Firefox', 'Profiles')
SKIN = os.path.join(ROOT, 'skin'); ASK = r'C:\fftry'; os.makedirs(ASK, exist_ok=True)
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
def click(x, y, right=False, hold=.07):
    u.SetCursorPos(x, y); time.sleep(.2); u.mouse_event(8 if right else 2, 0, 0, 0, 0); time.sleep(hold); u.mouse_event(16 if right else 4, 0, 0, 0, 0)
def move(x, y): u.SetCursorPos(x - 3, y); time.sleep(.05); u.SetCursorPos(x, y)
def key(vk): u.keybd_event(vk, 0, 0, 0); time.sleep(.05); u.keybd_event(vk, 0, 2, 0)
def wheel(n, times=1):
    for _ in range(times): u.mouse_event(0x800, 0, 0, ctypes.c_ulong(n * 120).value, 0); time.sleep(.05)
def write(text):
    for ch in text:
        k = u.VkKeyScanW(ord(ch)); shift, ctrlalt = k & 0x100, (k & 0x600) == 0x600
        if ctrlalt: u.keybd_event(0x11, 0, 0, 0); u.keybd_event(0x12, 0, 0, 0)
        if shift: u.keybd_event(0x10, 0, 0, 0)
        key(k & 0xff); time.sleep(.02)
        if shift: u.keybd_event(0x10, 0, 2, 0)
        if ctrlalt: u.keybd_event(0x12, 0, 2, 0); u.keybd_event(0x11, 0, 2, 0)
def power(code): say(subprocess.run(['powershell', '-c', code], capture_output=True, text=True).stdout.strip())

def windows(name='MozillaWindowClass'):
    got = []
    @ctypes.WINFUNCTYPE(ctypes.c_bool, wintypes.HWND, wintypes.LPARAM)
    def each(h, _):
        c = ctypes.create_unicode_buffer(200); u.GetClassNameW(h, c, 200); r = wintypes.RECT(); u.GetWindowRect(h, ctypes.byref(r))
        if c.value == name and u.IsWindowVisible(h) and r.right - r.left > 200: got.append(h)
        return True
    u.EnumWindows(each, 0); return got
def all_windows():
    @ctypes.WINFUNCTYPE(ctypes.c_bool, wintypes.HWND, wintypes.LPARAM)
    def each(h, _):
        t = ctypes.create_unicode_buffer(200); u.GetWindowTextW(h, t, 200); c = ctypes.create_unicode_buffer(200); u.GetClassNameW(h, c, 200); r = wintypes.RECT(); u.GetWindowRect(h, ctypes.byref(r))
        if u.IsWindowVisible(h) and r.right > r.left: say('  window', hex(h), repr(t.value), c.value, (r.left, r.top, r.right, r.bottom))
        return True
    u.EnumWindows(each, 0)
def running(): return b'firefox.exe' in subprocess.run(['tasklist', '/fi', 'imagename eq firefox.exe'], capture_output=True).stdout
def start(*args):
    t = time.time(); subprocess.Popen([FOX, *args])
    while time.time() - t < 60 and not windows(): time.sleep(.03)
    h = windows(); say('window after', round(time.time() - t, 2), 's' if h else 's: NONE')
    if h: u.SetWindowPos(h[0], 0, 40, 30, 1700, 960, 0x14); u.SetForegroundWindow(h[0])
    return h[0] if h else None
def close():
    t = time.time()
    for h in windows(): u.PostMessageW(h, 0x10, 0, 0)
    while running() and time.time() - t < 25: time.sleep(.2)
    say('closed after', round(time.time() - t, 1), 's' if not running() else 's: STILL THERE')
    if running(): subprocess.run(['taskkill', '/f', '/im', 'firefox.exe'], capture_output=True); time.sleep(2)
def weigh(seconds=15):
    code = "$p = Get-Process firefox; '{0} {1} {2}' -f ($p | Measure-Object PrivateMemorySize64 -Sum).Sum, ($p | Measure-Object CPU -Sum).Sum, $p.Count"
    ask = lambda: [float(x.replace(',', '.')) for x in subprocess.run(['powershell', '-c', code], capture_output=True, text=True).stdout.split()]
    a = ask(); t = time.time(); time.sleep(seconds); b = ask(); say(f'{b[0] / 1048576:.0f} MB in {b[2]:.0f} processes, {100 * (b[1] - a[1]) / (time.time() - t):.1f} % of one core at rest')
def ask(code, wait=10):
    out = os.path.join(ASK, 'answer.json')
    if os.path.exists(out): os.remove(out)
    open(os.path.join(ASK, 'ask.tmp'), 'w', encoding='utf-8').write(code); os.replace(os.path.join(ASK, 'ask.tmp'), os.path.join(ASK, 'ask.js')); t = time.time()
    while time.time() - t < wait:
        if os.path.exists(out):
            try: return json.load(open(out, encoding='utf-8'))
            except (ValueError, PermissionError): pass
        time.sleep(.04)
    say('no answer to', code[:80]); return None
def where(find):
    """The middle of something in the window, on the screen. `find` is a selector, or code that ends in an element."""
    code = f'document.querySelector({json.dumps(find)})' if not find.startswith('=') else find[1:]
    return ask(f"const it = {code}; if (!it) return null; const r = it.getBoundingClientRect(), k = window.devicePixelRatio; return [(r.left + r.width / 2 + window.mozInnerScreenX) * k, (r.top + r.height / 2 + window.mozInnerScreenY) * k, r.width * k, r.height * k].map(Math.round);")
def press(find, right=False, wait=.7):
    at = where(find)
    if not at or not at[2]: say('NOT THERE:', find, at); return False
    click(at[0], at[1], right); time.sleep(wait); return True
def over(find, wait=.7):
    at = where(find)
    if not at: say('NOT THERE:', find); return
    move(at[0], at[1]); time.sleep(wait)
def combo(*keys):
    for k in keys: u.keybd_event(k, 0, 0, 0); time.sleep(.03)
    for k in reversed(keys): u.keybd_event(k, 0, 2, 0); time.sleep(.03)
def go(address, wait=2):
    combo(CTRL, L); time.sleep(.3); write(address); time.sleep(.3); key(ENTER); time.sleep(wait)
def strip(name, h=130): shot(name, (40, 30, 1740, 30 + h), 1700, 70)
def complaints(clear=True):
    got = ask("const r = complaints.slice(); complaints.length = 0; return r;") or []; seen = {}
    for c in got: seen[c] = seen.get(c, 0) + 1
    for c, n in seen.items():
        if c.startswith('ERROR') or 'goldengate' in c: print('  !', n, c[:330], flush=True)
CTRL, SHIFT, ALT, ENTER, ESC, TAB, L, T, F, W, SPACE, F11 = 0x11, 0x10, 0x12, 0x0D, 0x1B, 0x09, 0x4C, 0x54, 0x46, 0x57, 0x20, 0x7A
exec(open(os.path.join(HERE, 'steps.py'), encoding='utf-8').read())
