import random
ESC, SPACE = 0x1B, 0x20; W, H = 1700, 1000
h = find('stremio-native.exe - System Error')
if h: u.PostMessageW(h, 0x10, 0, 0)
h = start(); time.sleep(5); close()
print(subprocess.run([sys.executable, os.path.join(HERE, 'seed.py'), os.path.join(DATA, 'stremio.db'), 'films,subs'], capture_output=True, text=True, env={**os.environ, 'SETTINGS': '{"quitOnClose": false}'}).stdout, flush=True)
config(onboarding_completed=True); flag('')
class MEM(ctypes.Structure): _fields_ = [('cb', wintypes.DWORD), ('faults', wintypes.DWORD)] + [(n, ctypes.c_size_t) for n in ('peak_ws', 'ws', 'a', 'b', 'c', 'd', 'pagefile', 'peak_pagefile', 'private')]
k32 = ctypes.windll.kernel32; k32.OpenProcess.restype = wintypes.HANDLE
def pid(): p = wintypes.DWORD(); u.GetWindowThreadProcessId(find(), ctypes.byref(p)); return p.value
def state(p):
    q = k32.OpenProcess(0x410, False, p); m = MEM(); m.cb = ctypes.sizeof(MEM); ctypes.windll.psapi.GetProcessMemoryInfo(wintypes.HANDLE(q), ctypes.byref(m), m.cb)
    t = [ctypes.c_ulonglong() for _ in range(4)]; k32.GetProcessTimes(wintypes.HANDLE(q), *map(ctypes.byref, t)); k32.CloseHandle(wintypes.HANDLE(q))
    return m.private >> 20, m.ws >> 20, (t[2].value + t[3].value) / 1e7
def cost(words, secs): a = state(P); time.sleep(secs); b = state(P); say(f'{words}: {(b[2] - a[2]) / secs * 100:.1f} % of a core, {b[0]} MB private, {b[1]} MB working')
h = start(); time.sleep(11); place(W, H); click(72, 202); time.sleep(2.5); click(780, 207); time.sleep(3.5); click(126, 664); time.sleep(8.5); u.SetCursorPos(850, 500); shot('usual', (0, 0, W, H), 850); close(); time.sleep(1)
if running(): subprocess.run(['taskkill', '/f', '/im', 'stremio-native.exe'], capture_output=True); time.sleep(1)
# The settings that did nothing
print(subprocess.run([sys.executable, os.path.join(HERE, 'seed.py'), os.path.join(DATA, 'stremio.db'), 'films,subs'], capture_output=True, text=True, env={**os.environ, 'SETTINGS': '{"pauseOnMinimize": true, "hideSpoilers": true, "subtitlesTextColor": "#FFE14DFF", "subtitlesBackgroundColor": "#000000B0", "subtitlesOutlineColor": "#0040FF", "subtitlesSize": 125, "subtitlesFont": "Times New Roman"}'}).stdout, flush=True)
h = start(); time.sleep(11); place(W, H); click(72, 202); time.sleep(2.5); click(780, 207); time.sleep(3.5); shot('veil', (0, 0, W, H), 850); click(126, 664); time.sleep(8.5); u.SetCursorPos(850, 500); shot('style', (0, 0, W, H), 850)
u.ShowWindow(find(), 6); time.sleep(6); u.ShowWindow(find(), 9); u.SetForegroundWindow(find()); time.sleep(1); u.SetCursorPos(860, 510); time.sleep(.8); shot('paused', (0, 0, W, H), 850)
log(12, ['paused=true', 'put away']); C = os.path.join(DATA, 'logs', 'crashes'); files(C) if os.path.isdir(C) else None
subprocess.run(['taskkill', '/im', 'stremio-native.exe'], capture_output=True); time.sleep(2); log(20, ['ERROR', 'panic', 'subtitles'])
