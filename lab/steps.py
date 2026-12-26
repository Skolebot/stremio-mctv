h = find('stremio-native.exe - System Error')
if h: u.PostMessageW(h, 0x10, 0, 0)
UP = os.path.join(DATA, 'updates'); SETUP = os.path.abspath(glob.glob('setup/*.exe')[0]); EXE = os.path.join(APP, 'stremio-native.exe')
import hashlib
def which(): say('  installed exe', os.path.getsize(EXE), hashlib.sha256(open(EXE, 'rb').read()).hexdigest()[:10])
def setups(): return [l for l in subprocess.run(['tasklist'], capture_output=True, text=True).stdout.splitlines() if 'Stremio' in l or 'stremio' in l]
def until(what, seconds):
    t = time.time()
    while time.time() - t < seconds:
        if what(): return round(time.time() - t, 1)
        time.sleep(.2)
def said(words, since=0):
    f = os.path.join(DATA, 'logs', 'stremio.log'); return os.path.exists(f) and words in open(f, encoding='utf-8', errors='replace').read()[since:]
def end(): subprocess.run(['taskkill', '/f', '/im', 'stremio-native.exe'], capture_output=True); time.sleep(1)
def put(*a):
    p = subprocess.Popen(f'"{SETUP}" /VERYSILENT /SP- /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS ' + ' '.join(a)); return p
which(); start(); time.sleep(6); close(); config(onboarding_completed=True, buttons_left=True)
print(subprocess.run([sys.executable, os.path.join(HERE, 'seed.py'), os.path.join(DATA, 'stremio.db'), 'films,subs'], capture_output=True, text=True).stdout, flush=True)
OLD = {'STREMIO_TV_PRETEND_VERSION': '1.0.0'}
say('== 1. an older version finds the public one, and Restart puts it in')
start(OLD); time.sleep(5); place(1700, 1000); shot('a1', (0, 0, 1700, 1000), 1000)
say('found', until(lambda: said('there is a new version'), 60)); time.sleep(1.5); shot('a2', (0, 0, 1700, 1000), 1000)
say('here', until(lambda: said('is what GitHub says it is'), 180)); time.sleep(1); shot('a3', (0, 0, 1700, 1000), 1000); files(UP)
click(60, 917); time.sleep(1.5); shot('a7', (0, 0, 1700, 1000), 1000); key(0x1B); time.sleep(1); click(160, 917); time.sleep(.4); shot('a4'); 
say('old one gone', until(lambda: not running(), 20)); say(setups()); time.sleep(2); shot('a5')
say('back after', until(lambda: running() and find(), 120)); time.sleep(6); which(); shot('a6'); log(12, ['pdat', 'new version', 'installer']); end()
