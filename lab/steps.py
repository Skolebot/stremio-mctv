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
flag('resolve'); film(); time.sleep(16); shot('sent-on', (0, 0, W, H), 640); news('a source that sends on'); asked('16 s of a film')
for _ in range(3): key(0x27); time.sleep(1.2)
click(1200, 960); time.sleep(4); shot('jump', (0, 0, W, H), 640); asked('three small jumps and a big one')
back(2); flag('headonly'); film(); time.sleep(16); shot('refused-halfway', (0, 0, W, H), 640); news('refused where the film was left')
back(2); flag('resolve stamp1'); film(); time.sleep(9); news('for later', 3); back(2); flag('resolve stamp2'); click(72, 72); time.sleep(2.5); click(400, 960, right=True); time.sleep(.9); shot('menu', (0, 0, W, H), 640); click(458, 828); time.sleep(14); shot('old-link', (0, 0, W, H), 640); news('Continue Watching with an old link')
back(2); flag('resolve busy'); film(); time.sleep(13); shot('busy', (0, 0, W, H), 640); news('too many requests'); asked('busy')
back(2); flag('headers'); film(); time.sleep(10); shot('headers', (0, 0, W, H), 640); news('a source with headers of its own'); asked('headers')
back(2); flag(''); film(780, 664); time.sleep(12); shot('past-the-end', (0, 0, W, H), 640); news('left later than the file is long')
C = os.path.join(DATA, 'logs', 'crashes'); files(C) if os.path.isdir(C) else None
subprocess.run(['taskkill', '/im', 'stremio-native.exe'], capture_output=True); time.sleep(2); log(20, ['ERROR', 'panic'])
