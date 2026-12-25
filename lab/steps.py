W, H = u.GetSystemMetrics(0), u.GetSystemMetrics(1); say('screen', W, H); ESC, F, P, ENTER = 0x1B, 0x46, 0x50, 0x0D
h = find('stremio-native.exe - System Error')
if h: u.PostMessageW(h, 0x10, 0, 0)
h = start(); time.sleep(4); close()
print(subprocess.run([sys.executable, os.path.join(HERE, 'seed.py'), os.path.join(DATA, 'stremio.db'), 'films,subs'], capture_output=True, text=True).stdout, flush=True)
config(onboarding_completed=True)
# its look from the files
f = os.path.join(APP, 'ui', 'pages', 'downloads.slint'); t = open(f, encoding='utf-8').read(); open(f, 'w', encoding='utf-8').write(t.replace('"No Downloads"', '"NOTHING DOWNLOADED"'))
h = start(); time.sleep(14); place(1700, 1000); time.sleep(2); click(77, 232); time.sleep(3); shot('other-look'); memory(); log(12, ['look=', 'ERROR', 'shell_ready', 'look']); close()
open(f, 'w', encoding='utf-8').write(t); os.utime(f, (1.7e9, 1.7e9))
h = start(); time.sleep(8); place(1700, 1000); time.sleep(2); log(4, ['look=']); shot('home')
# a backup, and back to it
B = os.path.join(os.environ['USERPROFILE'], 'Documents', 'Try backup.zip')
click(182, 967); time.sleep(1.5); click(275, 288); time.sleep(1.2); click(1080, 119); time.sleep(3); shot('save'); key(0x2E); write(B); time.sleep(.5); key(ENTER); time.sleep(2.5); shot('saved'); files(os.path.dirname(B))
click(1080, 175); time.sleep(3); shot('open'); write(B); time.sleep(.5); key(ENTER); time.sleep(2); shot('ask'); click(1008, 588); time.sleep(14); shot('restored'); say('runs again:', running()); log(30, ['again', 'restor', 'backup', 'ERROR', 'WARN', 'look=']); files(os.path.join(DATA, 'backups'))
# the tray's menu
u.FindWindowExW.restype = ctypes.c_void_p; u.FindWindowExW.argtypes = [ctypes.c_void_p, ctypes.c_void_p, wintypes.LPCWSTR, wintypes.LPCWSTR]
host = u.FindWindowExW(ctypes.c_void_p(-3), None, 'StremioTrayHost', None) or u.FindWindowExW(None, None, 'StremioTrayHost', None); say('the tray’s window', host)
u.SetCursorPos(1700, 1015); u.PostMessageW(ctypes.c_void_p(host), 0x8001, 1, 0x205); time.sleep(1.5); shot('tray', (1300, 500, 1920, 1080), 930, 75); key(ESC); time.sleep(.5); u.SetForegroundWindow(find()); time.sleep(1); shot('tray-gone')
# a download, and where it is
D = os.path.join(DATA, 'downloads'); place(1700, 1000); flag('longlink'); click(72, 202); time.sleep(2); click(630, 207); time.sleep(3); click(209, 828); time.sleep(1.5); click(135, 522, right=True); time.sleep(.8); click(207, 597); time.sleep(1.2)
key(ESC); time.sleep(.8); key(ESC); time.sleep(1.2); click(77, 232); time.sleep(5); files(D); click(1211, 97); time.sleep(5); shot('folder')
power("(New-Object -ComObject Shell.Application).Windows() | ForEach-Object { $_.LocationURL; $_.Document.SelectedItems() | ForEach-Object Name }"); u.SetForegroundWindow(find()); time.sleep(1); click(1211, 97); time.sleep(4); say('folders open after a second press:'); power("(New-Object -ComObject Shell.Application).Windows().Count"); power("(New-Object -ComObject Shell.Application).Windows() | ForEach-Object { $_.Quit() }"); time.sleep(1); u.SetForegroundWindow(find()); time.sleep(1)
click(1248, 97); time.sleep(2.5); files(D)
memory(); close(); log(60, ['ERROR', 'WARN']); flag('')
