"""Uses the app on the pretended television like a person with a remote, and prints pictures into the log."""
import base64, io, subprocess, sys, time
from PIL import Image
from steps import STEPS
APP = 'io.github.skolebot.stremiotv'
def adb(*a, **k): return subprocess.run(['adb', *a], capture_output=True, timeout=120, **k)
def sh(c): r = adb('shell', c); return (r.stdout + r.stderr).decode(errors='replace').strip()
KEYS = dict(up=19, down=20, left=21, right=22, ok=23, back=4, playpause=85, home=3, menu=82)
def shot(name):
    raw = adb('exec-out', 'screencap', '-p').stdout
    try: im = Image.open(io.BytesIO(raw)).convert('RGB')
    except Exception as e: print('no picture', name, e, raw[:80]); return
    size = im.size; im.thumbnail((1280, 720)); b = io.BytesIO(); im.save(b, 'JPEG', quality=80); t = base64.b64encode(b.getvalue()).decode()
    print(f'PIC {name} {size}'); [print('P|' + t[i:i + 3000]) for i in range(0, len(t), 3000)]; print('END', flush=True)
DEV = []; ARROWS = dict(up='0067', down='006c', left='0069', right='006a', ok='001c')
def held(key, seconds):
    '''A key of the real keyboard, down for so long: Android repeats it by itself.'''
    dev = None
    for l in sh('getevent -p').splitlines():
        if l.startswith('add device'): dev = l.split(': ')[1]
        elif dev and ARROWS[key] in l.split() and '0110' not in l:
            c = int(ARROWS[key], 16); return sh(f'sendevent {dev} 1 {c} 1; sendevent {dev} 0 0 0; sleep {seconds}; sendevent {dev} 1 {c} 0; sendevent {dev} 0 0 0')
    print('no key', key)
def press(*waits):
    """The Home button from the television's own keyboard: pretended key events never reach the service."""
    def go(dev, code, waits):
        c = []
        for w in waits: c += [f'sendevent {dev} 1 {code} 1; sendevent {dev} 0 0 0', f'sleep {w}', f'sendevent {dev} 1 {code} 0; sendevent {dev} 0 0 0', 'sleep 0.05']
        return sh('; '.join(c))
    if not DEV:
        dev = None; found = []
        for l in sh('getevent -p').splitlines():
            if l.startswith('add device'): dev = l.split(': ')[1]
            for hexa, code in (('0066', 102), ('00ac', 172)):
                if dev and hexa in l.split(): found.append((dev, code))
        for f in found:
            sh('logcat -c'); print(f, go(*f, [.05])); time.sleep(2)
            if 'home: ' in sh('logcat -d -s TvHome:I'): DEV.append(f); break
        print('home button', found, DEV)
        if not DEV: DEV.append(found[0])
        if len(waits) == 1: return
    print(go(*DEV[0], waits))
def do(step):
    what, *rest = step.split(' ', 1); rest = rest[0] if rest else ''
    if what == 'shot': return shot(rest)
    if what == 'wait': return time.sleep(float(rest))
    if what == 'local': r = subprocess.run(rest, shell=True, capture_output=True, text=True); return print('$', rest, '\n' + r.stdout + r.stderr, flush=True)
    if what == 'sh': return print('$', rest, '\n' + sh(rest), flush=True)
    if what == 'twice': return press(.05, .05)
    if what == 'once': return press(.05)
    if what == 'long': return press(1.2)
    if what == 'hold': return sh(f'input keyevent --longpress {KEYS[rest]}')
    if what == 'held': k, n = rest.split(); return print('held', held(k, n))
    if what == 'text': return sh(f'input text {rest}')
    if what == 'homestart': return print(sh('am start -W -n io.github.skolebot.tvhome/.Home'))
    if what == 'start': return print(sh(f'am start -W -n {APP}/.Tv'))
    for k in step.split(): sh(f'input keyevent {KEYS[k]}'); time.sleep(.25)
print(sh('getprop ro.build.version.release; wm size; wm density; dumpsys SurfaceFlinger | grep -i "GLES"'))
[print(a, (lambda r: r.stdout.decode() + r.stderr.decode())(adb('install', '-r', a))) for a in sys.argv[1:]]
import glob, os
sh(f'run-as {APP} mkdir -p files/core files/kept')
for f in glob.glob('home/core/*'):
    r = subprocess.run(['adb', 'shell', f"run-as {APP} sh -c 'cat > files/core/{os.path.basename(f)}'"], stdin=open(f, 'rb'), capture_output=True); print(f, r.returncode, r.stderr.decode()[:200])
for f in glob.glob('home/*.json'):
    subprocess.run(['adb', 'shell', f"run-as {APP} sh -c 'cat > files/{os.path.basename(f)}'"], stdin=open(f, 'rb'))
for f in glob.glob('home/kept/*.json'):
    subprocess.run(['adb', 'shell', f"run-as {APP} sh -c 'cat > files/kept/{os.path.basename(f)}'"], stdin=open(f, 'rb'))
print(sh(f'run-as {APP} ls -la files/core files files/kept'))
adb('root'); time.sleep(3); adb('wait-for-device'); sh('setenforce 0')
adb('logcat', '-c')
for s in STEPS.strip().splitlines():
    if s.strip() and not s.startswith('#'):
        print('>', s, flush=True)
        try: do(s.strip())
        except Exception as e: print('!!', e)
print('=== log'); print(sh('logcat -d -v time -s StremioTV:* TvHome:* RustStdoutStderr:* AndroidRuntime:E DEBUG:* libc:F ExoPlayerImpl:* MediaCodec:E | grep -v "pictures dropped\|came late\|ran dry" | tail -260'))
print('=== frames'); print(sh(f'dumpsys gfxinfo {APP} | head -20; dumpsys meminfo {APP} | grep -E "TOTAL|Graphics|Native Heap" | head -5; top -b -n 1 | head -12'))
