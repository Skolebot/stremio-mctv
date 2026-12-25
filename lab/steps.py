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
user_pref("browser.fixup.domainsuffixwhitelist.lab", true);
user_pref("browser.newtabpage.activity-stream.asrouter.userprefs.cfr.features", false);
user_pref("browser.newtabpage.activity-stream.asrouter.userprefs.cfr.addons", false);
user_pref("browser.newtabpage.activity-stream.asrouter.providers.cfr", "null");
user_pref("browser.newtabpage.activity-stream.asrouter.providers.onboarding", "null");
user_pref("try.folder", "C:\\\\fftry");
"""
open(P + r'\prefs.js', 'a', encoding='utf-8').write(QUIET)
LOC = P.replace(os.environ['APPDATA'], os.environ['LOCALAPPDATA'])
def kept(when): print(when, subprocess.run('dir /s /b "' + LOC + '\\startupCache" 2>nul & type "' + P + '\\compatibility.ini"', shell=True, capture_output=True, text=True).stdout.replace(LOC, '...'), flush=True)
start('http://harbor.lab/'); time.sleep(45); shot('1-without'); kept('while it runs'); close(); time.sleep(1); kept('closed')
# The look, as a person puts it in. (Nobody is there to answer questions.)
r = subprocess.run(['powershell', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', SKIN + r'\install.ps1'], capture_output=True, text=True, stdin=subprocess.DEVNULL); print(r.stdout[-2500:], r.stderr[-1500:], flush=True)
shutil.copy(os.path.join(HERE, 'try.sys.mjs'), P + r'\chrome\goldengate')
cfg = os.path.join(os.path.dirname(FOX), 'goldengate.cfg'); say('cfg there:', os.path.exists(cfg))
print(open(cfg, encoding='utf-8').read()[:300], flush=True); print(subprocess.run('dir "C:\\Program Files\\Mozilla Firefox\\defaults\\pref" & dir "' + P + '\\chrome\\goldengate" & type "' + P + '\\user.js" | findstr goldengate & type "C:\\Program Files\\Mozilla Firefox\\defaults\\pref\\*.js"', shell=True, capture_output=True, text=True).stdout, flush=True)
NOTE = """
try {
  const say = text => { const f = Components.classes["@mozilla.org/file/local;1"].createInstance(Components.interfaces.nsIFile); f.initWithPath("C:\\\\fftry\\\\cfg.txt"); const o = Components.classes["@mozilla.org/network/file-output-stream;1"].createInstance(Components.interfaces.nsIFileOutputStream); o.init(f, 0x02 | 0x08 | 0x10, 0o666, 0); o.write(text + "\\n", text.length + 1); o.close(); };
  say("the start script runs");
  try { ChromeUtils.importESModule("chrome://goldengate/content/start.sys.mjs"); say("start is in"); } catch (e) { say("start: " + e); }
  try { ChromeUtils.importESModule("chrome://goldengate/content/try.sys.mjs"); say("try is in"); } catch (e) { say("try: " + e); }
} catch (e) { Components.utils.reportError(e); }
"""
open(cfg, 'a').write(NOTE)
subprocess.run(['icacls', ASK, '/grant', '*S-1-1-0:(OI)(CI)F'], capture_output=True); subprocess.run(['icacls', SKIN, '/grant', '*S-1-1-0:(OI)(CI)F', '/t', '/q'], capture_output=True)
def variant(name, args=[], env={}, how=None):
    for f in glob.glob(r'C:\\fftry\\*') + [os.path.join(SKIN, 'log.txt')]:
        if os.path.exists(f): os.remove(f)
    say('---', name); subprocess.Popen(how or [FOX, *args], env={**os.environ, **env}); time.sleep(11); strip(name, 80)
    for f in glob.glob(r'C:\\fftry\\*'):
        if os.path.getsize(f): print('  ', f, '|', open(f, encoding='utf-8', errors='replace').read()[:600].replace('\n', ' / '), flush=True)
    l = os.path.join(SKIN, 'log.txt'); print('   its log:', open(l, encoding='utf-8').read().replace('\n', ' / ')[:300] if os.path.exists(l) else 'none', flush=True)
    print(subprocess.run(['powershell', '-c', "Get-CimInstance Win32_Process -Filter \"name='firefox.exe'\" | Sort-Object CreationDate | Select-Object -First 3 ProcessId,ParentProcessId,CommandLine | Format-Table -Wrap -AutoSize"], capture_output=True, text=True).stdout.strip()[:900], flush=True)
    close(); time.sleep(1.5)
kept('after the install')
variant('a-first-after-long-use'); kept('after the first start'); variant('b-second'); variant('c-third')
