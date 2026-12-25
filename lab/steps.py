say('screen', u.GetSystemMetrics(0), u.GetSystemMetrics(1)); all_windows()
# Firefox as it comes: it makes its profile.
# (This machine's Firefox has a start script of its own, which a person's hasn't.)
for f in ('local-settings.js', 'mozilla.cfg'):
    for x in glob.glob(os.path.join(os.path.dirname(FOX), '**', f), recursive=True): say('away with', x); os.remove(x)
start(); time.sleep(8); close(); time.sleep(1)
P = [p for p in glob.glob(PROFILES + r'\*') if os.path.exists(p + r'\prefs.js')]; say(P); P = max(P, key=lambda p: os.path.getmtime(p + r'\prefs.js'))
QUIET = """
user_pref("browser.aboutwelcome.enabled", false);
user_pref("browser.preonboarding.enabled", false);
user_pref("termsofuse.bypassNotification", true);
user_pref("trailhead.firstrun.didSeeAboutWelcome", true);
user_pref("datareporting.policy.dataSubmissionPolicyBypassNotification", true);
user_pref("browser.shell.checkDefaultBrowser", false);
user_pref("app.update.auto", false);
user_pref("ui.prefersReducedMotion", 0);
user_pref("browser.fixup.domainsuffixwhitelist.lab", true);
user_pref("browser.newtabpage.activity-stream.asrouter.userprefs.cfr.features", false);
user_pref("browser.newtabpage.activity-stream.asrouter.userprefs.cfr.addons", false);
user_pref("browser.newtabpage.activity-stream.asrouter.providers.cfr", "null");
user_pref("browser.newtabpage.activity-stream.asrouter.providers.onboarding", "null");
user_pref("try.folder", "C:\\\\fftry");
"""
open(P + r'\prefs.js', 'a', encoding='utf-8').write(QUIET)
DIR = os.path.dirname(FOX); LOC = P.replace(os.environ['APPDATA'], os.environ['LOCALAPPDATA'])
# While it's open, Firefox fetches its newest version, which then waits for the next start. That's when the look is put in.
def scroll(name, seconds=8):
    code = "(Get-Process firefox | Measure-Object CPU -Sum).Sum"
    ask_cpu = lambda: float(subprocess.run(['powershell', '-c', code], capture_output=True, text=True).stdout.strip().replace(',', '.'))
    u.SetCursorPos(800, 700); a = ask_cpu(); t = time.time(); d = -1
    while time.time() - t < seconds:
        for _ in range(8): wheel(d, 1); time.sleep(.05)
        d = -d if int((time.time() - t) / 2) % 2 != (d > 0) else d
    b = ask_cpu(); say(name, f'{b - a:.1f} s of processor in {time.time() - t:.0f} s of scrolling')
start('http://harbor.lab/'); t = time.time()
while time.time() - t < 150 and not os.path.exists(DIR + r'\\updated\\firefox.exe'): time.sleep(1)
say('an update waits after', round(time.time() - t), 's:', os.path.exists(DIR + r'\\updated\\firefox.exe')); time.sleep(20); close(); time.sleep(2)
# The look, as a person puts it in. (Nobody is there to answer questions.)
r = subprocess.run(['powershell', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', SKIN + r'\install.ps1'], capture_output=True, text=True, stdin=subprocess.DEVNULL); print(r.stdout[-2500:], r.stderr[-1500:], flush=True)
shutil.copy(os.path.join(HERE, 'try.sys.mjs'), P + r'\chrome\goldengate')
for d in (DIR, DIR + r'\\updated'):
    c = d + r'\\goldengate.cfg'; say(c, os.path.exists(c), d + r'\\defaults\\pref', os.listdir(d + r'\\defaults\\pref') if os.path.exists(d + r'\\defaults\\pref') else None)
    if os.path.exists(c): open(c, 'a').write('\ntry { ChromeUtils.importESModule("chrome://goldengate/content/try.sys.mjs"); } catch (e) { Components.utils.reportError(e); }\n')
subprocess.run(['icacls', ASK, '/grant', '*S-1-1-0:(OI)(CI)F'], capture_output=True); subprocess.run(['icacls', SKIN, '/grant', '*S-1-1-0:(OI)(CI)F', '/t', '/q'], capture_output=True)
start(); time.sleep(9); say(ask('return [Services.appinfo.version, window.innerWidth, window.devicePixelRatio, document.documentElement.getAttributeNames().join(" ")]')); say(os.listdir(DIR + r'\\defaults\\pref'), 'updated' in os.listdir(DIR))
ask('document.querySelector("#tab-notification-deck, notification-message, .infobar")?.closest("notification-message, .notificationbox-stack")?.remove(); for (const it of document.querySelectorAll("notification-message")) it.remove();'); time.sleep(.6); shot('2-start'); complaints()
go('harbor.lab'); u.SetCursorPos(800, 600); wheel(-3, 4); time.sleep(1.2); strip('80-line'); go('paper.lab'); strip('81-line'); close(); time.sleep(1.5)
# and off again
r = subprocess.run(['powershell', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', SKIN + r'\\remove.ps1'], capture_output=True, text=True, stdin=subprocess.DEVNULL); print(r.stdout[-2500:], r.stderr[-1500:], flush=True)
say(sorted(os.listdir(P))[:60]); say(os.path.exists(DIR + r'\\goldengate.cfg'), os.listdir(DIR + r'\\defaults\\pref'))
kept = [l for l in open(P + r'\\prefs.js', encoding='utf-8') if any(w in l for w in ('mica', 'goldengate', 'legacyUserProfile', 'textHighlight', 'findbar.highlightAll', 'uiCustomization'))]; print('left in prefs.js:', [k[:120] for k in kept], flush=True)
start('http://harbor.lab/'); time.sleep(8); shot('82-off'); close()
# on once more, as someone would who missed it
r = subprocess.run(['powershell', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', SKIN + r'\\install.ps1'], capture_output=True, text=True, stdin=subprocess.DEVNULL); print(r.stdout[-1500:], r.stderr[-1500:], flush=True)
start('http://harbor.lab/'); time.sleep(8); shot('83-on-again'); log = os.path.join(SKIN, 'log.txt'); print(open(log, encoding='utf-8').read() if os.path.exists(log) else 'no log of the look', flush=True); close()
