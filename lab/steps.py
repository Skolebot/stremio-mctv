h = find('stremio-native.exe - System Error')
if h: u.PostMessageW(h, 0x10, 0, 0)
h = start(); time.sleep(4); close()
config(onboarding_completed=True)
f = os.path.join(APP, 'ui', 'pages', 'downloads.slint'); t = open(f, encoding='utf-8').read(); open(f, 'w', encoding='utf-8').write(t.replace('"No Downloads"', '"NOTHING DOWNLOADED"'))
E = os.path.join(APP, 'stremio-native.exe')
o = open('out.txt', 'wb'); t0 = time.time(); p = subprocess.Popen([E], cwd=APP, stdout=o, stderr=o, env={**os.environ, 'RUST_BACKTRACE': '1', 'RUST_LOG': 'debug'}); say('started', p.pid)
for i in range(16):
    time.sleep(.25); say(round(time.time() - t0, 2), p.poll(), subprocess.run(['tasklist', '/fi', 'imagename eq stremio-native.exe', '/fo', 'csv', '/nh'], capture_output=True, text=True).stdout.replace('\n', ' ').replace('stremio-native.exe', '')[:200])
o.close(); say('its words:', open('out.txt', encoding='utf-8', errors='replace').read()[-3000:])
time.sleep(3); close()
code = r"""
import ctypes, os, sys
os.add_dll_directory(sys.argv[1]); os.chdir(sys.argv[1]); os.environ['STREMIO_TV_LOOK'] = os.path.join(sys.argv[1], 'ui')
l = ctypes.WinDLL(os.path.join(sys.argv[1], 'stremio_look.dll')); l.stremio_look.restype = ctypes.c_int; print('ended with', l.stremio_look(), flush=True)
"""
open('lib.py', 'w').write(code)
o = open('out2.txt', 'wb'); p = subprocess.Popen([sys.executable, 'lib.py', APP], stdout=o, stderr=o, env={**os.environ, 'RUST_BACKTRACE': '1'})
for i in range(24):
    time.sleep(.5)
    if p.poll() is not None: break
say('the library by itself:', p.poll(), 'after', i / 2, 's', open('out2.txt', encoding='utf-8', errors='replace').read()[-5000:]); shot('by-itself'); p.kill(); log(25)
