// Only for the try: answers questions about the window, and keeps what Firefox complains about.
const HERE = Services.prefs.getStringPref("try.folder");
const complaints = [];
Services.console.registerListener({
  observe(message) {
    try {
      const it = message.QueryInterface(Ci.nsIScriptError);
      complaints.push(`${it.flags & it.warningFlag ? "warning" : "ERROR"} ${it.errorMessage} (${it.sourceName}:${it.lineNumber}) [${it.category}]`);
    } catch (e) {
      complaints.push("said " + message.message);
    }
    if (complaints.length > 3000) complaints.shift();
  },
});
// (Exported, or it is cleared away with the next tidying up: nothing else holds on to it.)
export const clock = Cc["@mozilla.org/timer;1"].createInstance(Ci.nsITimer);
let busy = false;
clock.initWithCallback(async () => {
  if (busy) return;
  busy = true;
  try {
    const path = PathUtils.join(HERE, "ask.js");
    if (await IOUtils.exists(path)) {
      const code = await IOUtils.readUTF8(path);
      await IOUtils.remove(path);
      let answer;
      try {
        const window = Services.wm.getMostRecentWindow("navigator:browser");
        const box = new Cu.Sandbox(Services.scriptSecurityManager.getSystemPrincipal(), { sandboxPrototype: window, wantXrays: false, wantGlobalProperties: ["ChromeUtils"] });
        box.complaints = complaints;
        answer = await Cu.evalInSandbox(`(async () => { ${code} })()`, box);
      } catch (e) {
        answer = "FAILED " + e;
      }
      await IOUtils.writeUTF8(PathUtils.join(HERE, "answer.json"), JSON.stringify(answer ?? null), { tmpPath: PathUtils.join(HERE, "answer.tmp") });
    }
  } finally {
    busy = false;
  }
}, 120, Ci.nsITimer.TYPE_REPEATING_SLACK);
