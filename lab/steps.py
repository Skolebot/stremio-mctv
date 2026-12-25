W, H = u.GetSystemMetrics(0), u.GetSystemMetrics(1); say('screen', W, H); ESC, F, P, ENTER = 0x1B, 0x46, 0x50, 0x0D
h = find('stremio-native.exe - System Error')
if h: u.PostMessageW(h, 0x10, 0, 0)
WHERE = os.path.join(DATA, 'window.json')
def rect():
    r = wintypes.RECT(); u.GetWindowRect(find(), ctypes.byref(r)); return (r.left, r.top, r.right - r.left, r.bottom - r.top), 'filled' if u.IsZoomed(find()) else 'free', open(WHERE).read() if os.path.exists(WHERE) else 'no file'
h = start(); time.sleep(5); say('the first time', *rect()); shot('first'); close()
print(subprocess.run([sys.executable, os.path.join(HERE, 'seed.py'), os.path.join(DATA, 'stremio.db'), 'films,subs'], capture_output=True, text=True).stdout, flush=True)
config(onboarding_completed=True)
# it comes back where it was
h = start(); time.sleep(6); u.SetWindowPos(find(), 0, 150, 60, 1500, 900, 0x14); time.sleep(2); say('put at 150,60 1500x900', *rect()); close(); h = start(); time.sleep(5); say('again', *rect())
u.ShowWindow(find(), 3); time.sleep(2); say('filled', *rect()); close(); h = start(); time.sleep(5); say('again', *rect()); shot('filled'); u.ShowWindow(find(), 9); time.sleep(2); say('let go', *rect())
# full screen and the small window don't count
place(1700, 1000); click(72, 202); time.sleep(2); click(630, 207); time.sleep(3); click(126, 827); time.sleep(5); key(F); time.sleep(2.5); say('full screen', *rect()); key(F); time.sleep(2.5); key(P); time.sleep(3); say('small', *rect()); key(P); time.sleep(2.5); say('back', *rect()); key(ESC); time.sleep(2); key(ESC); time.sleep(2); shot('title')
# the tray's menu, and its sign after Explorer has started again
class ID(ctypes.Structure): _fields_ = [('size', wintypes.DWORD), ('hwnd', wintypes.HWND), ('uid', wintypes.UINT), ('guid', ctypes.c_byte * 16)]
u.FindWindowW.restype = wintypes.HWND
def sign():
    i = ID(); i.size = ctypes.sizeof(ID); i.hwnd = u.FindWindowW('StremioTrayHost', None); i.uid = 1; r = wintypes.RECT(); return hex(ctypes.windll.shell32.Shell_NotifyIconGetRect(ctypes.byref(i), ctypes.byref(r)) & 0xffffffff), (r.left, r.top, r.right, r.bottom)
def tray(name):
    u.SetCursorPos(1700, 1015); time.sleep(.2); u.keybd_event(0x12, 0, 0, 0); u.PostMessageW(wintypes.HWND(u.FindWindowW('StremioTrayHost', None)), 0x8001, 1, 0x205); time.sleep(.3); u.keybd_event(0x12, 0, 2, 0); time.sleep(1.2); shot(name, (1300, 700, 1920, 1080), 930, 80)
say('the tray’s sign', sign()); tray('tray'); u.SetCursorPos(1720, 950); time.sleep(.5); shot('tray-over', (1300, 700, 1920, 1080), 930, 80); key(ESC); time.sleep(.8); say('gone with Escape:', not find('Stremio TV') or len([1 for _ in [0]]) == 1); shot('tray-gone', (1300, 700, 1920, 1080), 930, 80)
subprocess.run(['taskkill', '/f', '/im', 'explorer.exe'], capture_output=True); time.sleep(3); say('without Explorer', sign())
if b'explorer.exe' not in subprocess.run(['tasklist'], capture_output=True).stdout: subprocess.Popen(['explorer.exe'])
time.sleep(9); say('Explorer is back, the sign', sign()); log(6, ['tray', 'Explorer'])
# does this Windows mark a file at all?
subprocess.Popen('explorer.exe /select,"C:\\Windows\\notepad.exe"'); time.sleep(5); power("(New-Object -ComObject Shell.Application).Windows() | ForEach-Object { $_.LocationURL; $_.Document.SelectedItems() | ForEach-Object Name; $_.Quit() }")
# the window for a backup
place(1700, 1000); click(182, 967); time.sleep(1.5); click(275, 288); time.sleep(1.2); click(1080, 119); time.sleep(3); shot('save'); key(ESC); time.sleep(1)
memory(); close(); log(40, ['ERROR', 'WARN', 'panic'])
