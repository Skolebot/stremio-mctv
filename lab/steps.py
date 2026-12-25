import random
ESC, F, P, ENTER = 0x1B, 0x46, 0x50, 0x0D; W, H = 1700, 1000; MIN, SEED = 13, 4
h = find('stremio-native.exe - System Error')
if h: u.PostMessageW(h, 0x10, 0, 0)
h = start(); time.sleep(5); close()
print(subprocess.run([sys.executable, os.path.join(HERE, 'seed.py'), os.path.join(DATA, 'stremio.db'), 'films,subs'], capture_output=True, text=True).stdout, flush=True)
config(onboarding_completed=True)
h = start(); time.sleep(12); place(W, H)
class MEM(ctypes.Structure): _fields_ = [('cb', wintypes.DWORD), ('faults', wintypes.DWORD)] + [(n, ctypes.c_size_t) for n in ('peak_ws', 'ws', 'a', 'b', 'c', 'd', 'pagefile', 'peak_pagefile', 'private')]
k32 = ctypes.windll.kernel32; k32.OpenProcess.restype = wintypes.HANDLE
def pid(): p = wintypes.DWORD(); x = find(); u.GetWindowThreadProcessId(x, ctypes.byref(p)) if x else None; return p.value
def state(p):
    q = k32.OpenProcess(0x410, False, p); m = MEM(); m.cb = ctypes.sizeof(MEM); ctypes.windll.psapi.GetProcessMemoryInfo(wintypes.HANDLE(q), ctypes.byref(m), m.cb)
    t = [ctypes.c_ulonglong() for _ in range(4)]; k32.GetProcessTimes(wintypes.HANDLE(q), *map(ctypes.byref, t)); n = wintypes.DWORD(); k32.GetProcessHandleCount(wintypes.HANDLE(q), ctypes.byref(n)); k32.CloseHandle(wintypes.HANDLE(q))
    return m.private >> 20, m.ws >> 20, (t[2].value + t[3].value) / 1e7, n.value
u.GetForegroundWindow.restype = wintypes.HWND
def home():
    """Back into the app, whatever has come over it."""
    f = u.GetForegroundWindow(); q = wintypes.DWORD(); u.GetWindowThreadProcessId(f, ctypes.byref(q)); mine = pid()
    c = ctypes.create_unicode_buffer(100); u.GetClassNameW(f, c, 100)
    if c.value == '#32770': u.PostMessageW(f, 0x10, 0, 0); time.sleep(.3)
    if q.value != mine or c.value == '#32770':
        for x in ('msedge.exe', 'chrome.exe', 'firefox.exe', 'notepad.exe'): subprocess.run(['taskkill', '/f', '/im', x], capture_output=True)
        subprocess.run(['powershell', '-c', "(New-Object -ComObject Shell.Application).Windows() | ForEach-Object { $_.Quit() }"], capture_output=True)
        u.SetForegroundWindow(find())
    r = wintypes.RECT(); u.GetWindowRect(find(), ctypes.byref(r))
    if random.random() < .3 and r.right - r.left > 700 and not (r.right - r.left == 1920): u.SetWindowPos(find(), 0, 0, 0, W, H, 0x14)
    return c.value, q.value == mine
def spot():
    while True:
        a, b = random.randint(3, W - 3), random.randint(3, H - 3)
        if not (a > W - 120 and b < 56): return a, b
def at(p, right=False): u.SetCursorPos(*p); time.sleep(random.choice([.01, .05, .3])); click(p[0], p[1], right, .03)
def side(): at((72, random.choice([31, 72, 103, 132, 202, 232, 300, 967])))
def card(): at((random.randint(240, 1690), random.choice([330, 520, 650, 750, 850, 940])))
def rolls(): u.SetCursorPos(*spot()); [wheel(random.choice([1, -1, -1]), 1) for _ in range(random.randint(1, 12))]
def drags():
    u.SetCursorPos(*spot()); u.mouse_event(2, 0, 0, 0, 0)
    for _ in range(random.randint(1, 5)): u.SetCursorPos(*spot()); time.sleep(.02)
    u.mouse_event(4, 0, 0, 0, 0)
def keys(): key(random.choice([ESC] * 5 + [ENTER, 0x20, 0x25, 0x27, 0x26, 0x28, 0x09, F, F, P, P, 0x4D, 0x53, 0x41, 0x4E, 0x08, 0x24, 0x23, 0x21, 0x22, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36]))
def types(): write(''.join(random.choice('abcdefgh ilnorst') for _ in range(random.randint(1, 9))))
def plays(): at((126, 827)); time.sleep(random.choice([.05, .5, 3]))
def film(): [(at((random.randint(60, 1640), random.choice([956, 956, 905, 500, 40])), random.random() < .15), time.sleep(random.choice([.05, .3]))) for _ in range(random.randint(1, 4))]
def fills(): x = find(); u.ShowWindow(x, 3); time.sleep(.6); u.ShowWindow(x, 9)
def small(): x = find(); u.ShowWindow(x, 6); time.sleep(.6); u.ShowWindow(x, 9); u.SetForegroundWindow(x)
A = [(lambda: at(spot()), 10), (lambda: at(spot(), True), 4), (side, 6), (card, 12), (rolls, 9), (drags, 3), (keys, 12), (types, 2), (plays, 4), (film, 8), (fills, 1), (small, 1)]
acts = [a for a, n in A for _ in range(n)]; random.seed(SEED); T = last = time.time(); n = 0; me = pid(); say('starts with', state(me))
while time.time() - T < MIN * 60:
    random.choice(acts)(); n += 1; time.sleep(random.choice([.01, .03, .1, .25]))
    if time.time() - last > 6:
        over = home()
        if not running() or pid() != me: say(f'GONE after {time.time() - T:.0f} s and {n} deeds', pid(), me); shot('gone'); break
        if time.time() - T > getattr(home, 'due', 0): home.due = time.time() - T + 30; m = state(me); say(f'{time.time() - T:.0f} s, {n} deeds: {m[0]} MB private, {m[1]} working, {m[2]:.0f} s of processor, {m[3]} handles', over)
        last = time.time()
if running() and pid() == me:
    for _ in range(3): key(ESC); time.sleep(1)
    home(); shot('end'); time.sleep(25); a = state(me); time.sleep(20); b = state(me); say(f'at rest after it: {(b[2] - a[2]) * 5:.0f} % of a core, {b[0]} MB private, {b[1]} working, {b[3]} handles')
    side(); time.sleep(2); at((72, 72)); time.sleep(3); shot('home-after')
close(); log(60, ['ERROR', 'panic', 'WARN']); C = os.path.join(DATA, 'logs', 'crashes'); files(C) if os.path.isdir(C) else None
