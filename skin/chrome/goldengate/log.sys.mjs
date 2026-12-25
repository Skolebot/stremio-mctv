// A short log beside install.bat, for finding faults: what started and what failed. Never which pages.
const said = new Set();
let last = Promise.resolve();

// (What went wrong can have a page's address in it. That stays out.)
const tidy = text => String(text).replace(/\S*(?::|%3A)(?:\/|%2F){2}\S*|about:\S+/gi, word => (/^\W*(?:chrome|resource|moz-src):\/\//.test(word) ? word : "…"));

export function log(text, afresh = false) {
  text = tidy(text);
  if (said.has(text) || said.size > 60) return;
  said.add(text);
  const path = Services.prefs.getStringPref("goldengate.log", "");
  if (!path) return;
  const line = `${new Date().toLocaleTimeString("en-GB")} ${text}\n`;
  last = last.then(() => IOUtils.writeUTF8(path, line, { mode: afresh ? "overwrite" : "appendOrCreate" })).catch(() => {});
}
