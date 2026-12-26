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
OLD = {'STREMIO_TV_PRETEND_VERSION': '1.0.0'}
say('== 1. an older version finds the public one, and Restart puts it in')
start(OLD); time.sleep(5); place(1700, 1000); shot('a1', (0, 0, 1700, 1000), 1000)
say('found', until(lambda: said('there is a new version'), 60)); time.sleep(1.5); shot('a2', (0, 0, 1700, 1000), 1000)
say('here', until(lambda: said('is what GitHub says it is'), 180)); time.sleep(1); shot('a3', (0, 0, 1700, 1000), 1000); files(UP)
click(160, 922); time.sleep(1); shot('a4'); 
say('old one gone', until(lambda: not running(), 20)); say(setups()); time.sleep(2); shot('a5')
say('back after', until(lambda: running() and find(), 120)); time.sleep(6); which(); shot('a6'); log(12, ['pdat', 'new version', 'installer']); end()
say('== 2. put in after closing: stays closed')
R = os.path.join(UP, 'reopen')
p = put(f'"/reopenfile={R}"'); say('done', until(lambda: p.poll() is not None, 120), p.returncode); time.sleep(4); say('running', running()); which()
say('== 3. opened while it is being put in')
p = put(f'"/reopenfile={R}"'); time.sleep(1.5); subprocess.Popen([EXE], cwd=APP); time.sleep(1); say('asked to come back', os.path.exists(R), 'running', running())
say('done', until(lambda: p.poll() is not None, 120)); say('back after', until(lambda: running() and find(), 60)); time.sleep(3); say('note gone', not os.path.exists(R)); end()
say('== 4. hidden stays hidden')
p = put('/startargs=--start-hidden'); say('done', until(lambda: p.poll() is not None, 120)); time.sleep(8); say('running', running(), 'window', find()); end()
say('== 5. closing puts it in by itself')
try: os.remove(os.path.join(UP, 'tried'))
except OSError as e: say(e)
f = os.path.join(DATA, 'logs', 'stremio.log'); at = os.path.getsize(f)
start(OLD); say('here', until(lambda: said('is what GitHub says it is', at), 120)); time.sleep(1); place(1700, 1000)
click(29, 31); say('closed by the red button', until(lambda: not running(), 20)); say(setups()); time.sleep(1); shot('e1')
say('new one', until(lambda: running(), 90)); time.sleep(3); which(); end(); files(UP); log(30, ['pdat', 'new version'])
