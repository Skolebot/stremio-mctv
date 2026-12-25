// A short log beside install.bat, for finding faults: what started and what failed. Never which pages.
const said = new Set();
let last = Promise.resolve();

export function log(text, afresh = false) {
  if (said.has(text) || said.size > 60) return;
  said.add(text);
  const path = Services.prefs.getStringPref("goldengate.log", "");
  if (!path) return;
  const line = `${new Date().toLocaleTimeString("en-GB")} ${text}\n`;
  last = last.then(() => IOUtils.writeUTF8(path, line, { mode: afresh ? "overwrite" : "appendOrCreate" })).catch(() => {});
}
