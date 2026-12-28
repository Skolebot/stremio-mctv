h = find('stremio-native.exe - System Error')
if h: u.PostMessageW(h, 0x10, 0, 0)
h = start(); time.sleep(6); close()
import json
c = sqlite3.connect(os.path.join(DATA, 'stremio.db')); pid = c.execute('SELECT id FROM local_profiles LIMIT 1').fetchone()[0]; c.close()
print(subprocess.run([sys.executable, os.path.join(HERE, 'seed.py'), os.path.join(DATA, 'stremio.db'), 'films,subs,tv,plaintv'], capture_output=True, text=True, env={**os.environ, 'SETTINGS': json.dumps(dict(gamepadSupport=True))}).stdout, flush=True)
config(onboarding_completed=True)
c = sqlite3.connect(os.path.join(DATA, 'stremio.db'))
c.execute("INSERT INTO profile_settings(profile_id,key,value) VALUES(?,?,?)", (pid, 'stremio-profiles', json.dumps(dict(main='lab', room=6, profiles=[dict(id=i, name=n, has_pin=p, manages_addons=True, locked=False, avatar=a, gravatar=None) for i, n, p, a in (('lab', 'Alex', False, 0), ('b', 'Robin', True, 1), ('c', 'Sam', True, 4), ('d', 'Kim', True, 6), ('e', 'Noor', False, 9))])))); c.execute("INSERT INTO profile_settings(profile_id,key,value) VALUES(?,?,?)", (pid, 'friend-links', json.dumps({'lab': dict(follows=['dave', 'davidehrlich'], at=1000)}))); c.commit(); c.close()
B = (0, 0, 1700, 1000)
start(); time.sleep(12); place(1700, 1000); time.sleep(2); key(0x25); [key(0x25) or time.sleep(.3) for _ in range(5)]; time.sleep(1); key(0x0D); time.sleep(7); shot('w0', B, 1300, 75)
time.sleep(12); u.SetCursorPos(900, 700); wheel(-1, 7); time.sleep(4); shot('f0', B, 1300, 75); u.SetCursorPos(900, 600); wheel(1, 40); time.sleep(2)
click(183, 973); time.sleep(3); shot('f2', B, 1300, 75); click(70, 133); time.sleep(5); shot('f3', B, 1300, 75); click(70, 73); time.sleep(3)
click(420, 940); time.sleep(9); click(150, 830); time.sleep(16)
def blue(box):
    move(850, 500); time.sleep(.2); move(860, 520); time.sleep(.7); im = ImageGrab.grab(box).convert('RGB'); rows = {}
    for y in range(im.height):
        xs = [x for x in range(im.width) if (lambda p: p[0] < 40 and 110 < p[1] < 180 and p[2] > 225)(im.getpixel((x, y)))]
        if len(xs) > 6: rows[y] = (min(xs), max(xs))
    say('blue', box, len(rows), sorted(rows.items())[:12])
    if not rows: return None
    y = sorted(rows)[len(rows) // 2]; return box[0] + rows[y][1], box[1] + y
def held(name, at, by):
    if not at: shot(name, B, 1300, 75); return
    x, y = at; move(x, y); time.sleep(.5); u.mouse_event(2, 0, 0, 0, 0)
    for i in range(1, 9): u.SetCursorPos(x + by * i // 8, y); time.sleep(.03)
    time.sleep(1); shot(name, (max(0, x + by - 200), max(0, y - 60), x + by + 100, y + 40), 1280, 92); shot(name + 'w', B, 1300, 75); u.mouse_event(4, 0, 0, 0, 0); time.sleep(1.5); shot(name + 'x', B, 1300, 75)
shot('p0', B, 1300, 75)
held('b0', blue((0, 880, 1700, 1000)), 300); held('b1', blue((1100, 0, 1700, 90)), -20)
memory(); log(60, ['ERROR', 'WARN', 'panick', 'olume', 'shader']); close()
