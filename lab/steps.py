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
start('http://harbor.lab/'); time.sleep(20); shot('1-without'); weigh(20); close(); time.sleep(1)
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
env = {**os.environ, 'MOZ_LOG': 'MCD:5,timestamp', 'MOZ_LOG_FILE': r'C:\\fftry\\moz.log'}
subprocess.Popen([FOX, '-marionette', '-remote-allow-system-access'], env=env); time.sleep(12); shot('2-start')
for f in glob.glob(r'C:\\fftry\\*'): print('==', f, os.path.getsize(f)); print(open(f, encoding='utf-8', errors='replace').read()[:1500], flush=True)
from marionette_driver.marionette import Marionette
m = Marionette(host='127.0.0.1', port=2828); m.start_session(); m.set_context('chrome')
print(m.execute_script("""
const d = Services.prefs.getDefaultBranch(""), out = [];
for (const k of ["general.config.filename", "general.config.sandbox_enabled", "general.config.obscure_value", "app.update.channel"]) { let v; try { v = d.getPrefType(k) == d.PREF_STRING ? d.getCharPref(k) : d.getPrefType(k) == d.PREF_BOOL ? d.getBoolPref(k) : d.getPrefType(k) == d.PREF_INT ? d.getIntPref(k) : "none"; } catch (e) { v = String(e); } out.push(k + " = " + v); }
out.push("GreD " + Services.dirsvc.get("GreD", Ci.nsIFile).path, "PrfDef " + (() => { try { return Services.dirsvc.get("PrfDef", Ci.nsIFile).path } catch (e) { return e } })(), "UChrm " + Services.dirsvc.get("UChrm", Ci.nsIFile).path);
for (const x of Services.console.getMessageArray()) { const t = String(x.message); if (/config|goldengate|cfg|pref/i.test(t)) out.push(t.slice(0, 300)); }
return out.join("\\n");
"""), flush=True)
m.delete_session(); close()
print(open(os.path.join(ROOT, 'server.out')).read()[-1500:], flush=True)
