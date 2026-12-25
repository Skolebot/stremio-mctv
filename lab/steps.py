W, H = u.GetSystemMetrics(0), u.GetSystemMetrics(1); say('screen', W, H); ESC, F, P = 0x1B, 0x46, 0x50
h = find('stremio-native.exe - System Error')
if h: u.PostMessageW(h, 0x10, 0, 0)
h = start(); time.sleep(4); close()
print(subprocess.run([sys.executable, os.path.join(HERE, 'seed.py'), os.path.join(DATA, 'stremio.db'), 'films,subs'], capture_output=True, text=True).stdout, flush=True)
config(onboarding_completed=True)
h = start(); time.sleep(4); place(1700, 1000); time.sleep(6); shot('event'); key(ESC); time.sleep(1); shot('home')
# a film: full screen, small window, back, out
click(72, 202); time.sleep(2); click(630, 207); time.sleep(3); shot('title'); click(126, 827); time.sleep(5); move(700, 500); time.sleep(.3); move(710, 520); time.sleep(.7); shot('film')
key(F); time.sleep(2.5); key(P); time.sleep(2.5); shot('small'); windows(); key(P); time.sleep(2.5); shot('full-again'); key(ESC); time.sleep(2.5); shot('window-again'); windows()
key(P); time.sleep(2); key(F); time.sleep(2.5); shot('small-to-full'); key(ESC); time.sleep(2); key(ESC); time.sleep(2.5); shot('title-again'); memory()
# a download, with an address of three thousand letters; its folder; the bin
D = os.path.join(DATA, 'downloads'); flag('drip400 longlink'); key(ESC); time.sleep(1); click(72, 202); time.sleep(1.5); click(630, 207); time.sleep(3); click(209, 828); time.sleep(1.5); click(135, 522, right=True); time.sleep(.8); shot('source-menu'); click(207, 597); time.sleep(1.2); shot('downloading')
key(ESC); time.sleep(.8); key(ESC); time.sleep(1.2); click(77, 232); time.sleep(3); shot('downloads'); files(D); time.sleep(8); shot('downloads-done'); files(D)
flag(''); click(1211, 97); time.sleep(4); shot('folder'); windows()
power("(New-Object -ComObject Shell.Application).Windows() | ForEach-Object { $_.LocationURL; $_.Document.SelectedItems() | ForEach-Object Name; $_.Quit() }"); time.sleep(1); u.SetForegroundWindow(find()); time.sleep(1)
click(1248, 97); time.sleep(2.5); shot('deleted'); files(D); power("(New-Object -ComObject Shell.Application).NameSpace(10).Items() | ForEach-Object Name")
# a short click between the buttons at the top only moves the window; then the sidebar must still listen
click(1100, 32); time.sleep(1); click(72, 202); time.sleep(1.5); shot('library')
# films on this machine
click(1388, 32); time.sleep(1.5); shot('local'); click(956, 592); time.sleep(3); shot('choose'); windows(); write(os.path.join(HERE, 'media')); time.sleep(.5); shot('choose2'); key(0x0D); time.sleep(3); shot('chosen'); windows()
memory(); close(); log(170); flag('')
# its look from the files
f = os.path.join(APP, 'ui', 'pages', 'downloads.slint'); t = open(f, encoding='utf-8').read(); open(f, 'w', encoding='utf-8').write(t.replace('"No Downloads"', '"NOTHING DOWNLOADED"'))
h = start(); time.sleep(12); place(1700, 1000); key(ESC); time.sleep(1); click(77, 232); time.sleep(3); shot('other-look'); memory(); log(8, ['look', 'ERROR', 'shell_ready']); close()
# an update while it runs
h = start(); time.sleep(8); s = glob.glob(os.path.join(HERE, '..', 'setup', '*.exe'))[0]; L = os.path.join(HERE, 'setup.log'); t = time.time()
r = subprocess.run([s, '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/LOG=' + L], timeout=240); say('updated:', r.returncode, round(time.time() - t), 's'); time.sleep(9); say('runs after it:', running()); shot('updated')
print('\n'.join('  s|' + l[:200] for l in open(L, encoding='utf-8', errors='replace').read().splitlines() if any(w in l for w in ('RestartManager', 'closing', 'Restart', 'restart', 'in use', 'Exception', 'rror'))), flush=True)
say('look files as delivered:', 'NOTHING DOWNLOADED' not in open(f, encoding='utf-8').read()); close()
