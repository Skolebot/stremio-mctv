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
combo(CTRL, T); time.sleep(1.2); go('paper.lab'); combo(CTRL, T); time.sleep(.6); go('forms.lab'); shot('7-three-tabs'); strip('7-bar'); complaints()
say('the tab:', ask("const t = document.querySelector('.tabbrowser-tab[selected] .tab-label'); return [getComputedStyle(t).color, getComputedStyle(t.closest('.tab-content')).colorScheme, getComputedStyle(document.querySelector('.tabbrowser-tab:not([selected]) .tab-label')).color, getComputedStyle(document.querySelector('.browserContainer')).borderTop]"))
press('#gg-tabs', wait=.25); shot('8-overview-in'); time.sleep(1.4); shot('8-overview'); key(ESC); time.sleep(.15); shot('8-overview-out'); time.sleep(1); strip('8-back'); complaints()
click(1000, 700, right=True); time.sleep(.9); shot('9-page-menu', (800, 500, 1300, 990), 1000, 75); key(ESC); time.sleep(.5)
press('.tabbrowser-tab[selected]', right=True, wait=.9); shot('10-tab-menu', (1240, 30, 1740, 560), 1000, 75); key(ESC); time.sleep(.5)
press('#gg-share', wait=.9); shot('12-share', (1240, 30, 1740, 330), 1000, 75); key(ESC); time.sleep(.6)
# tab groups, the new tab's button held, a private window, a small one, full screen, a film in full screen
press('#gg-groups', wait=.9); shot('13-groups', (40, 30, 640, 330), 1000, 75); key(ESC); time.sleep(.5)
at = where('#gg-new'); u.SetCursorPos(at[0], at[1]); time.sleep(.2); u.mouse_event(2, 0, 0, 0, 0); time.sleep(.8); u.mouse_event(4, 0, 0, 0, 0); time.sleep(.6); shot('14-closed-tabs', (1240, 30, 1740, 330), 1000, 75); key(ESC); time.sleep(.5)
NAMED = '=[...document.querySelectorAll("#gg-side .gg-row")].find(e => e.textContent.trim().startsWith("%s"))'
press('#sidebar-button', wait=1.4); press(NAMED % 'Bookmarks', wait=1); shot('15-bookmarks', (40, 30, 640, 990), 700, 75)
press('#gg-side .gg-back', wait=.8); press(NAMED % 'History', wait=1); shot('15-history', (40, 30, 640, 990), 700, 75); press('#gg-side .gg-seek'); write('paper'); time.sleep(.6); shot('15-seek', (40, 30, 640, 330), 700, 75); key(ESC); key(ESC); press('#sidebar-button', wait=1.2); complaints()
combo(CTRL, SHIFT, 0x50); time.sleep(3); shot('19-private'); say('private:', ask("""const out = [document.documentElement.getAttribute('privatebrowsingmode'), 'over ' + document.querySelector('#navigator-toolbox').getAttribute('gg-over')];
for (const q of ['#gg-share', '#gg-share > .toolbarbutton-icon', '#back-button > .toolbarbutton-icon', '#navigator-toolbox', '#nav-bar', ':root']) { const e = document.querySelector(q), c = getComputedStyle(e); out.push(q + ' | fill ' + c.fill + ' | color ' + c.color + ' | scheme ' + c.colorScheme + ' | ink ' + c.getPropertyValue('--gg-ink')); }
const rules = e => InspectorUtils.getMatchingCSSRules(e).filter(r => r.style && (r.style.fill || r.style.colorScheme)).map(r => r.selectorText + ' { fill: ' + r.style.fill + '; color-scheme: ' + r.style.colorScheme + ' } ' + (r.parentStyleSheet?.href || ''));
for (let e = document.querySelector('#gg-share > .toolbarbutton-icon'); e; e = e.parentElement) { const got = rules(e); if (got.length) out.push('--- ' + e.localName + '#' + e.id, ...got); }
return out;""")); complaints()
go('harbor.lab'); shot('20-private-page'); strip('20-bar')
log = os.path.join(SKIN, 'log.txt'); print(open(log, encoding='utf-8').read() if os.path.exists(log) else 'no log of the look', flush=True)
close()
