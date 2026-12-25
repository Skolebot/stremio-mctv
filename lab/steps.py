h = find('stremio-native.exe - System Error')
if h: u.PostMessageW(h, 0x10, 0, 0)
h = start(); time.sleep(4); close()
config(onboarding_completed=True)
f = os.path.join(APP, 'ui', 'pages', 'downloads.slint'); t = open(f, encoding='utf-8').read(); open(f, 'w', encoding='utf-8').write(t.replace('"No Downloads"', '"NOTHING DOWNLOADED"'))
E = os.path.join(APP, 'stremio-native.exe'); say('program', time.ctime(os.path.getmtime(E)), 'changed file', time.ctime(os.path.getmtime(f)))
code = r"""
import ctypes, os, sys
os.add_dll_directory(sys.argv[1]); os.chdir(sys.argv[1])
k = ctypes.WinDLL('kernel32', use_last_error=True); k.LoadLibraryExW.restype = ctypes.c_void_p; k.LoadLibraryExW.argtypes = [ctypes.c_wchar_p, ctypes.c_void_p, ctypes.c_uint32]
for n in ('libmpv-2.dll', 'stremio_look.dll'):
    h = k.LoadLibraryExW(os.path.join(sys.argv[1], n), None, 8); e = ctypes.get_last_error(); print(n, 'loaded' if h else 'NOT loaded', hex(h or 0), e if not h else '', ctypes.FormatError(e) if not h else '', flush=True)
    if h and 'look' in n:
        k.GetProcAddress.restype = ctypes.c_void_p; k.GetProcAddress.argtypes = [ctypes.c_void_p, ctypes.c_char_p]; print('  the way in:', hex(k.GetProcAddress(h, b'stremio_look') or 0), flush=True)
"""
open('lib.py', 'w').write(code); r = subprocess.run([sys.executable, 'lib.py', APP], capture_output=True, text=True, timeout=60); print(r.returncode, r.stdout, r.stderr[-1500:], flush=True)
for g in glob.glob(r'C:\Program Files\Microsoft Visual Studio\2022\*\VC\Tools\MSVC\*\bin\Hostx64\x64\dumpbin.exe')[:1]:
    print(subprocess.run([g, '/dependents', os.path.join(APP, 'stremio_look.dll')], capture_output=True, text=True).stdout[-2500:], flush=True)
    print('\n'.join(l for l in subprocess.run([g, '/exports', os.path.join(APP, 'stremio_look.dll')], capture_output=True, text=True).stdout.splitlines() if 'stremio' in l or 'number of' in l), flush=True)
L = os.path.join(DATA, 'logs'); say(os.listdir(L))
h = start(); 
for i in range(6): time.sleep(2); say(subprocess.run(['tasklist', '/fi', 'imagename eq stremio-native.exe', '/fo', 'csv', '/nh'], capture_output=True, text=True).stdout.replace('\n', ' '))
shot('other-look'); say(os.listdir(L)); log(60); close()
