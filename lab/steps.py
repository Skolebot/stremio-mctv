import random
ESC, SPACE = 0x1B, 0x20; W, H = 1700, 1000
h = find('stremio-native.exe - System Error')
if h: u.PostMessageW(h, 0x10, 0, 0)
h = start(); time.sleep(5); close()
print(subprocess.run([sys.executable, os.path.join(HERE, 'seed.py'), os.path.join(DATA, 'stremio.db'), 'films,subs'], capture_output=True, text=True, env={**os.environ, 'SETTINGS': '{"quitOnClose": false}'}).stdout, flush=True)
config(onboarding_completed=True); flag('dead2')
class MEM(ctypes.Structure): _fields_ = [('cb', wintypes.DWORD), ('faults', wintypes.DWORD)] + [(n, ctypes.c_size_t) for n in ('peak_ws', 'ws', 'a', 'b', 'c', 'd', 'pagefile', 'peak_pagefile', 'private')]
k32 = ctypes.windll.kernel32; k32.OpenProcess.restype = wintypes.HANDLE
def pid(): p = wintypes.DWORD(); u.GetWindowThreadProcessId(find(), ctypes.byref(p)); return p.value
def state(p):
    q = k32.OpenProcess(0x410, False, p); m = MEM(); m.cb = ctypes.sizeof(MEM); ctypes.windll.psapi.GetProcessMemoryInfo(wintypes.HANDLE(q), ctypes.byref(m), m.cb)
    t = [ctypes.c_ulonglong() for _ in range(4)]; k32.GetProcessTimes(wintypes.HANDLE(q), *map(ctypes.byref, t)); k32.CloseHandle(wintypes.HANDLE(q))
    return m.private >> 20, m.ws >> 20, (t[2].value + t[3].value) / 1e7
def cost(words, secs): a = state(P); time.sleep(secs); b = state(P); say(f'{words}: {(b[2] - a[2]) / secs * 100:.1f} % of a core, {b[0]} MB private, {b[1]} MB working')
h = start(); time.sleep(12); place(W, H); P = pid(); u.SetCursorPos(72, 600); time.sleep(1); shot('home'); cost('Home, in view', 36)
# A film whose first two sources are dead
click(72, 202); time.sleep(2.5); click(630, 207); time.sleep(3.5); click(126, 827)
for i in range(6): time.sleep(.8); shot(f'dead-{i}', (0, 0, W, H), 640, 50)
log(30, ['callbacks', 'playback ended', 'MPV file loaded', 'first post-load']); time.sleep(2); key(ESC); time.sleep(1.2); key(ESC); time.sleep(1); key(ESC); time.sleep(1); flag('')
# Used a little
for x in (330, 480, 630, 780, 930, 1080, 1230, 1380): click(x, 207); time.sleep(1.8); key(ESC); time.sleep(.9)
click(630, 207); time.sleep(3); click(126, 827); time.sleep(6); key(ESC); time.sleep(1.2); key(ESC); time.sleep(1)
for y in (72, 103, 132, 232, 72): click(72, y); time.sleep(1.5)
u.SetCursorPos(72, 600); time.sleep(3); shot('used', w=640); cost('used, in view', 18)
# Made small
def away(words, back):
    time.sleep(2); cost(f'{words}, the first minute', 60); time.sleep(40); cost(f'{words}, after 100 s', 20); log(3, ['put away'])
    t = time.time(); back(); time.sleep(.3); shot(words.replace(' ', '-') + '-back-1', w=640); time.sleep(1.5); shot(words.replace(' ', '-') + '-back-2', w=640); cost('back in view', 18)
u.ShowWindow(find(), 6); away('small', lambda: (u.ShowWindow(find(), 9), u.SetForegroundWindow(find())))
click(72, 103); time.sleep(1.5); click(72, 72); time.sleep(2); shot('used-again', w=640)
u.PostMessageW(find(), 0x10, 0, 0); time.sleep(1); say('window in view:', bool(find()), 'running:', running())
away('beside the clock', lambda: start())
click(72, 202); time.sleep(2); shot('library', w=640)
# A film in a small window goes on, and keeps its place
click(630, 207); time.sleep(3); click(126, 827); time.sleep(6); shot('film-1', w=640); u.ShowWindow(find(), 6); time.sleep(8); u.ShowWindow(find(), 9); time.sleep(1); shot('film-2', w=640)
key(ESC); time.sleep(1); u.ShowWindow(find(), 9); C = os.path.join(DATA, 'logs', 'crashes'); files(C) if os.path.isdir(C) else None
subprocess.run(['taskkill', '/f', '/im', 'stremio-native.exe'], capture_output=True); log(30, ['ERROR', 'panic'])
# The settings that did nothing
time.sleep(3); say('ended:', not running())
print(subprocess.run([sys.executable, os.path.join(HERE, 'seed.py'), os.path.join(DATA, 'stremio.db'), 'films,subs'], capture_output=True, text=True, env={**os.environ, 'SETTINGS': '{"pauseOnMinimize": true, "hideSpoilers": true, "subtitlesTextColor": "#FFE14DFF", "subtitlesBackgroundColor": "#000000B0", "subtitlesOutlineColor": "#0040FF", "subtitlesSize": 125, "subtitlesFont": "Times New Roman"}'}).stdout, flush=True)
h = start(); time.sleep(11); place(W, H); click(72, 202); time.sleep(2.5); click(780, 207); time.sleep(3.5); shot('veil', (0, 0, W, H), 850); click(126, 827); time.sleep(9); u.SetCursorPos(850, 500); shot('style', (0, 0, W, H), 850)
u.ShowWindow(find(), 6); time.sleep(6); u.ShowWindow(find(), 9); u.SetForegroundWindow(find()); time.sleep(1); u.SetCursorPos(860, 510); time.sleep(.8); shot('paused', (0, 0, W, H), 850)
log(12, ['paused=true', 'put away']); C = os.path.join(DATA, 'logs', 'crashes'); files(C) if os.path.isdir(C) else None
subprocess.run(['taskkill', '/im', 'stremio-native.exe'], capture_output=True); time.sleep(2); log(20, ['ERROR', 'panic', 'subtitles'])
