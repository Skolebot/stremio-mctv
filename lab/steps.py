ESC = 0x1B; W, H = 1700, 1000
h = find('stremio-native.exe - System Error')
if h: u.PostMessageW(h, 0x10, 0, 0)
h = start(); time.sleep(5); close()
print(subprocess.run([sys.executable, os.path.join(HERE, 'seed.py'), os.path.join(DATA, 'stremio.db'), 'films,subs'], capture_output=True, text=True).stdout, flush=True)
config(onboarding_completed=True); ASKED = os.path.join(HERE, 'asked')
NEWS = ['film_link', 'callbacks', 'playback ended', 'MPV file loaded', 'first post-load', 'a source came', 'next_source', 'from its start', 'stopped before', 'ERROR']
def asked(words):
    t = open(ASKED).read().splitlines() if os.path.exists(ASKED) else []; open(ASKED, 'w').close()
    say(words, '| the add-on was asked', sum(l.startswith('resolve') for l in t), 'times, the film itself', sum('media' in l for l in t), 'times;', 'headers right:', sum(l.startswith('True') for l in t), 'wrong:', sum(l.startswith('False') for l in t))
def back(n=1):
    for _ in range(n): click(34, 27); time.sleep(1.3)
def film(x=630, y=827): click(72, 202); time.sleep(2.2); click(x, 207); time.sleep(3.2); click(126, y)
seen = [0]
def news(words, n=14):
    f = os.path.join(DATA, 'logs', 'stremio.log'); lines = open(f, encoding='utf-8', errors='replace').read().splitlines(); new = lines[seen[0]:]; seen[0] = len(lines)
    say('==', words)
    for l in [l for l in new if any(w in l for w in NEWS) and 'image_cache' not in l and 'metahub' not in l][-n:]: print('  |', l[11:23], l[l.find('stremio_native') + 16:][:210], flush=True)
h = start(); time.sleep(12); place(W, H); news('start', 1)
# (A film that's been played before goes on at once, from the library too.)
def again(): click(72, 202); time.sleep(2.2); click(319, 207)
flag('real resolve'); film(1050); time.sleep(13); shot('tls', (0, 0, W, H), 640); news('https with a real certificate, sent on', 16); asked('https')
back(2); flag('headers'); film(502); time.sleep(12); shot('headers', (0, 0, W, H), 640); news('a source with headers of its own'); asked('headers')
back(2); flag('stamp1'); film(867); time.sleep(9); news('for later', 4); back(2); flag('stamp2'); again(); time.sleep(12); shot('old-link', (0, 0, W, H), 640); news('from the library, with an old link'); asked('an old link')
back(2); flag('hls'); film(1417); time.sleep(12); shot('hls', (0, 0, W, H), 640); news('one in pieces')
back(2); flag('real'); film(1600); time.sleep(13); shot('real', (0, 0, W, H), 640); news('https with a real certificate, straight', 16)
back(2); flag('resolve busy'); again(); time.sleep(3.2); click(700, 500); time.sleep(10); shot('busy', (0, 0, W, H), 640); u.SetCursorPos(600, 500); time.sleep(.2); u.SetCursorPos(620, 520); time.sleep(4.5); shot('busy-2', (0, 0, W, H), 640); news('too many requests'); asked('busy')
click(34, 27); time.sleep(2); shot('back', (0, 0, W, H), 640)
C = os.path.join(DATA, 'logs', 'crashes'); files(C) if os.path.isdir(C) else None
subprocess.run(['taskkill', '/im', 'stremio-native.exe'], capture_output=True); time.sleep(2); log(20, ['ERROR', 'panic'])
