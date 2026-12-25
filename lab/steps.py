W, H = u.GetSystemMetrics(0), u.GetSystemMetrics(1); say('screen', W, H)
# the first start, as for a new person
h = start(); time.sleep(6); shot('first'); about(); windows()
close(); log(70)
for f in glob.glob(os.path.join(DATA, '**', '*crash*'), recursive=True) + glob.glob(os.path.join(DATA, '**', '*.dmp'), recursive=True): say('CRASH?', f)
# a made-up account
print(subprocess.run([sys.executable, os.path.join(HERE, 'seed.py'), os.path.join(DATA, 'stremio.db'), 'films,subs'], capture_output=True, text=True), flush=True)
h = start(); time.sleep(8); shot('home'); about()
place(min(W, 1920), min(H, 1080)); time.sleep(1); shot('home2')
close(); log(60)
