"""Uses the app on the pretended television like a person with a remote, and prints pictures into the log."""
import base64, io, subprocess, sys, time
from PIL import Image
from steps import STEPS
APP = 'io.github.skolebot.stremiotv'
def adb(*a, **k): return subprocess.run(['adb', *a], capture_output=True, timeout=120, **k)
def sh(c): r = adb('shell', c); return (r.stdout + r.stderr).decode(errors='replace').strip()
KEYS = dict(up=19, down=20, left=21, right=22, ok=23, back=4, playpause=85, home=3)
def shot(name):
    raw = adb('exec-out', 'screencap', '-p').stdout
    try: im = Image.open(io.BytesIO(raw)).convert('RGB')
    except Exception as e: print('no picture', name, e, raw[:80]); return
    size = im.size; im.thumbnail((1280, 720)); b = io.BytesIO(); im.save(b, 'JPEG', quality=80); t = base64.b64encode(b.getvalue()).decode()
    print(f'PIC {name} {size}'); [print('P|' + t[i:i + 3000]) for i in range(0, len(t), 3000)]; print('END', flush=True)
def do(step):
    what, *rest = step.split(' ', 1); rest = rest[0] if rest else ''
    if what == 'shot': return shot(rest)
    if what == 'wait': return time.sleep(float(rest))
    if what == 'sh': return print('$', rest, '\n' + sh(rest), flush=True)
    if what == 'hold': return sh(f'input keyevent --longpress {KEYS[rest]}')
    if what == 'text': return sh(f'input text {rest}')
    if what == 'start': return print(sh(f'am start -W -n {APP}/.Tv'))
    for k in step.split(): sh(f'input keyevent {KEYS[k]}'); time.sleep(.25)
print(sh('getprop ro.build.version.release; wm size; wm density; dumpsys SurfaceFlinger | grep -i "GLES"'))
print((adb('install', '-r', sys.argv[1])).stdout.decode())
adb('root'); time.sleep(3); adb('wait-for-device')
adb('push', 'home/core', '/data/local/tmp/core')
print(sh(f'D=/data/data/{APP}/files; mkdir -p $D; cp -r /data/local/tmp/core $D/; O=$(stat -c %u /data/data/{APP}); chown -R $O:$O $D; restorecon -R $D; ls -laR $D'))
adb('logcat', '-c')
for s in STEPS.strip().splitlines():
    if s.strip() and not s.startswith('#'):
        print('>', s, flush=True)
        try: do(s.strip())
        except Exception as e: print('!!', e)
print('=== log'); print(sh('logcat -d -v time -s StremioTV:* AndroidRuntime:* DEBUG:* libc:F ExoPlayerImpl:* MediaCodec:E | tail -150'))
print('=== frames'); print(sh(f'dumpsys gfxinfo {APP} | head -20; dumpsys meminfo {APP} | grep -E "TOTAL|Graphics|Native Heap" | head -5; top -b -n 1 | head -12'))
