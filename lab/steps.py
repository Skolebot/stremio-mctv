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
say('an update waits after', round(time.time() - t), 's:', os.path.exists(DIR + r'\\updated\\firefox.exe')); time.sleep(20); shot('1-without'); close(); time.sleep(2); say(os.listdir(DIR))
# The look, as a person puts it in. (Nobody is there to answer questions.)
r = subprocess.run(['powershell', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', SKIN + r'\install.ps1'], capture_output=True, text=True, stdin=subprocess.DEVNULL); print(r.stdout[-2500:], r.stderr[-1500:], flush=True)
shutil.copy(os.path.join(HERE, 'try.sys.mjs'), P + r'\chrome\goldengate')
for d in (DIR, DIR + r'\\updated'):
    c = d + r'\\goldengate.cfg'; say(c, os.path.exists(c), d + r'\\defaults\\pref', os.listdir(d + r'\\defaults\\pref') if os.path.exists(d + r'\\defaults\\pref') else None)
    if os.path.exists(c): open(c, 'a').write('\ntry { ChromeUtils.importESModule("chrome://goldengate/content/try.sys.mjs"); } catch (e) { Components.utils.reportError(e); }\n')
subprocess.run(['icacls', ASK, '/grant', '*S-1-1-0:(OI)(CI)F'], capture_output=True); subprocess.run(['icacls', SKIN, '/grant', '*S-1-1-0:(OI)(CI)F', '/t', '/q'], capture_output=True)
start(); time.sleep(9); say(ask('return [Services.appinfo.version, window.innerWidth, window.devicePixelRatio, document.documentElement.getAttributeNames().join(" ")]')); say(os.listdir(DIR + r'\\defaults\\pref'), 'updated' in os.listdir(DIR))
ask('document.querySelector("#tab-notification-deck, notification-message, .infobar")?.closest("notification-message, .notificationbox-stack")?.remove(); for (const it of document.querySelectorAll("notification-message")) it.remove();'); time.sleep(.6); shot('2-start'); weigh(); complaints()
go('harbor.lab'); shot('3-page'); strip('3-bar'); weigh(); complaints()
over('.titlebar-close'); strip('4-window-buttons')
u.SetCursorPos(800, 600); wheel(-3, 3); time.sleep(1.2); shot('5-scrolled'); strip('5-bar')
say('the site sign:', ask("const t = document.querySelector('#trust-icon-container'); return [t?.outerHTML.slice(0, 900), document.querySelector('#identity-box')?.outerHTML.slice(0, 900)];"))
say('the line:', ask("""const out = []; for (const q of ['#navigator-toolbox', '#browser', '#tabbrowser-tabbox', '#tabbrowser-tabpanels', '#appcontent', '.browserContainer', '.browserStack', 'browser']) { const e = document.querySelector(q); if (!e) continue; const c = getComputedStyle(e); out.push([q, c.borderTop, c.borderBottom, c.boxShadow, c.outline, c.outlineColor, c.backgroundColor].join(' | ')); } return out;"""))
combo(CTRL, T); time.sleep(1.2); shot('6-new-tab'); go('paper.lab'); combo(CTRL, T); time.sleep(.6); go('forms.lab'); shot('7-three-tabs'); strip('7-bar'); complaints()
say('the tab:', ask("""const t = document.querySelector('.tabbrowser-tab[selected] .tab-label'), out = [getComputedStyle(t).color, getComputedStyle(t.closest('.tabbrowser-tab')).color, getComputedStyle(t.closest('.tab-content')).color, getComputedStyle(t.closest('.tabbrowser-tab')).colorScheme, t.closest('.tabbrowser-tab').getAttributeNames().join(' ')];
const rules = e => InspectorUtils.getMatchingCSSRules(e).filter(r => r.style && r.style.color).map(r => r.selectorText + ' { color: ' + r.style.color + ' } ' + (r.parentStyleSheet?.href || ''));
for (let e = t; e && e.id != 'navigator-toolbox'; e = e.parentElement || e.getRootNode().host) { const got = rules(e); if (got.length) out.push('--- ' + e.localName + '.' + e.className, ...got); }
return out;"""))
press('#gg-tabs', wait=.18); shot('8-overview-in'); time.sleep(1.4); shot('8-overview'); key(ESC); time.sleep(.15); shot('8-overview-out'); time.sleep(1); shot('8-back'); complaints()
click(1000, 700, right=True); time.sleep(.9); shot('9-page-menu'); say('back:', ask("return document.querySelector('#context-back').outerHTML")); key(ESC); time.sleep(.5)
press('.tabbrowser-tab[selected]', right=True, wait=.9); shot('10-tab-menu'); key(ESC); time.sleep(.5)
press('#PanelUI-menu-button', wait=1.2); shot('11-app-menu'); key(ESC); time.sleep(.6)
press('#gg-share', wait=.9); shot('12-share'); key(ESC); time.sleep(.6)
press('#sidebar-button', wait=1.4); shot('13-sidebar'); complaints(); press('#sidebar-button', wait=1.2)
combo(CTRL, F); time.sleep(.5); write('letter'); time.sleep(.8); shot('14-find'); key(ESC); time.sleep(.5)
combo(CTRL, L); time.sleep(.3); write('har'); time.sleep(1.5); shot('15-address'); key(ESC); key(ESC); time.sleep(.5)
press('#unified-extensions-button', wait=1.2); shot('16-extensions'); key(ESC); time.sleep(.5); complaints()
log = os.path.join(SKIN, 'log.txt'); print(open(log, encoding='utf-8').read() if os.path.exists(log) else 'no log of the look', flush=True)
for h in windows(): u.PostMessageW(h, 0x10, 0, 0)
time.sleep(2.5); shot('17-closing'); close()
