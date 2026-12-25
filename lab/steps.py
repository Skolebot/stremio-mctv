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
start('http://harbor.lab/'); t = time.time()
while time.time() - t < 150 and not os.path.exists(DIR + r'\\updated\\firefox.exe'): time.sleep(1)
say('an update waits after', round(time.time() - t), 's:', os.path.exists(DIR + r'\\updated\\firefox.exe')); time.sleep(20); close(); time.sleep(2); say(os.listdir(DIR))
# The look, as a person puts it in. (Nobody is there to answer questions.)
r = subprocess.run(['powershell', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', SKIN + r'\install.ps1'], capture_output=True, text=True, stdin=subprocess.DEVNULL); print(r.stdout[-2500:], r.stderr[-1500:], flush=True)
shutil.copy(os.path.join(HERE, 'try.sys.mjs'), P + r'\chrome\goldengate')
for d in (DIR, DIR + r'\\updated'):
    c = d + r'\\goldengate.cfg'; say(c, os.path.exists(c), d + r'\\defaults\\pref', os.listdir(d + r'\\defaults\\pref') if os.path.exists(d + r'\\defaults\\pref') else None)
    if os.path.exists(c): open(c, 'a').write('\ntry { ChromeUtils.importESModule("chrome://goldengate/content/try.sys.mjs"); } catch (e) { Components.utils.reportError(e); }\n')
subprocess.run(['icacls', ASK, '/grant', '*S-1-1-0:(OI)(CI)F'], capture_output=True); subprocess.run(['icacls', SKIN, '/grant', '*S-1-1-0:(OI)(CI)F', '/t', '/q'], capture_output=True)
start(); time.sleep(9); say(ask('return [Services.appinfo.version, window.innerWidth, window.devicePixelRatio, document.documentElement.getAttributeNames().join(" ")]')); say(os.listdir(DIR + r'\\defaults\\pref'), 'updated' in os.listdir(DIR))
ask('document.querySelector("#tab-notification-deck, notification-message, .infobar")?.closest("notification-message, .notificationbox-stack")?.remove(); for (const it of document.querySelectorAll("notification-message")) it.remove();'); time.sleep(.6); shot('2-start'); complaints()
go('harbor.lab'); strip('3-bar'); complaints()
u.SetCursorPos(800, 600); wheel(-3, 3); time.sleep(1.2); combo(CTRL, T); time.sleep(1.2); go('paper.lab'); combo(CTRL, T); time.sleep(.6); go('forms.lab'); shot('30-light'); strip('30-bar'); complaints()
press('=gBrowser.tabs[1]', wait=1.2); strip('31-dark-page'); press('=gBrowser.tabs[0]', wait=1.2); strip('31-light-page')
press('#gg-tabs', wait=1.5); shot('32-overview'); key(ESC); time.sleep(.8)
press('#sidebar-button', wait=1.4); shot('33-sidebar'); press('#PanelUI-menu-button', wait=1.2); shot('34-app-menu'); key(ESC); time.sleep(.5); press('#sidebar-button', wait=1)
click(1000, 700, right=True); time.sleep(.9); shot('35-page-menu', (800, 500, 1300, 990), 1000, 75); key(ESC); time.sleep(.5)
combo(CTRL, F); time.sleep(.5); write('the'); time.sleep(.8); shot('36-find'); key(ESC); time.sleep(.5)
combo(CTRL, L); time.sleep(.3); write('2+2*8'); time.sleep(1.2); shot('37-sum', (40, 30, 1740, 330), 1300, 70); key(ESC); key(ESC); time.sleep(.5)
# a download, a page that isn't there, a question of a page, a pinned tab, a muted one, tab groups
open(os.path.join(HERE, 'www', 'letter.bin'), 'wb').write(os.urandom(3000000)); go('harbor.lab/letter.bin', 3); shot('40-download'); go('nowhere.lab', 3); shot('41-not-there')
go('forms.lab'); ask("content = null; gBrowser.selectedBrowser.contentPrincipal; return true;"); press('=gBrowser.tabs[1]', wait=.6); ask("gBrowser.pinTab(gBrowser.tabs[1]); return true;"); time.sleep(1); ask("gBrowser.addTabGroup([gBrowser.tabs[1], gBrowser.tabs[2]], {label: 'Places', color: 'blue'}); return true;"); time.sleep(1.5); strip('42-pin-and-group'); shot('42-all')
# a film in full screen
go('forms.lab'); press('=gBrowser.selectedBrowser', wait=.5); complaints()
at = (505, 430); u.SetCursorPos(900, 600); wheel(-3, 6); time.sleep(1); shot('43-film'); 
log = os.path.join(SKIN, 'log.txt'); print(open(log, encoding='utf-8').read() if os.path.exists(log) else 'no log of the look', flush=True)
close()
