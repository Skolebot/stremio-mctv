// Starts the glass in each window of Firefox. Nothing here goes on the internet.
import { Bar } from "chrome://goldengate/content/bar.sys.mjs";
import { Glass } from "chrome://goldengate/content/glass.sys.mjs";
import { Side } from "chrome://goldengate/content/side.sys.mjs";
import { Overview } from "chrome://goldengate/content/overview.sys.mjs";
import { Dock } from "chrome://goldengate/content/dock.sys.mjs";
import { Menus } from "chrome://goldengate/content/menus.sys.mjs";
import { Sums } from "chrome://goldengate/content/sums.sys.mjs";
import { log } from "chrome://goldengate/content/log.sys.mjs";

log("started, Firefox " + Services.appinfo.version, true);

ChromeUtils.registerWindowActor("GoldenGate", {
  parent: { esModuleURI: "chrome://goldengate/content/parent.sys.mjs" },
  child: {
    esModuleURI: "chrome://goldengate/content/child.sys.mjs",
    events: {
      scroll: { capture: true, passive: true },
      resize: {},
      DOMContentLoaded: {},
      pageshow: {},
    },
  },
  matches: ["*://*/*", "file:///*"],
  messageManagerGroups: ["browsers"],
  // (Firefox runs nothing on websites without this. The page's side only tells scroll, width and background colour,
  // and what it tells is checked in parent.sys.mjs.)
  safeForUntrustedWebProcess: true,
});

// (Only read, for the log: with "Transparency effects" off, Windows shows plain grey instead of blur.)
function transparency() {
  const key = Cc["@mozilla.org/windows-registry-key;1"].createInstance(Ci.nsIWindowsRegKey);
  try {
    key.open(key.ROOT_KEY_CURRENT_USER, "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize", key.ACCESS_READ);
    return key.hasValue("EnableTransparency") ? key.readIntValue("EnableTransparency") : "not set";
  } catch (e) {
    return "unknown";
  } finally {
    key.close();
  }
}

// Safari's start page for new tabs and new windows, if Firefox's own would come otherwise. (Set goldengate.start to false in
// about:config to have that back.)
const START = "chrome://goldengate/content/start.html";
Services.obs.addObserver(function first() {
  Services.obs.removeObserver(first, "final-ui-startup");
  try {
    if (!Services.prefs.getBoolPref("goldengate.start", true) || !Services.prefs.getBoolPref("browser.newtabpage.enabled", true)) return;
    const { AboutNewTab } = ChromeUtils.importESModule("resource:///modules/AboutNewTab.sys.mjs");
    if (!AboutNewTab.newTabURLOverridden) AboutNewTab.newTabURL = START;
    // (Only what it is when you haven't chosen one.)
    Services.prefs.getDefaultBranch("").setStringPref("browser.startup.homepage", START);
    log("the start page is there");
  } catch (e) {
    log("the start page: " + e);
  }
}, "final-ui-startup");

Services.obs.addObserver(window => {
  try {
    if (window.gBrowser && window.toolbar.visible) {
      window.goldenGate = new Glass(window);
      log("a window has its glass");
      const parts = {};
      for (const [name, part] of [
        ["menus", () => new Menus(window)],
        ["dock", () => new Dock(window, parts.menus)],
        ["sums", () => new Sums(window)],
        ["overview", () => new Overview(window)],
        ["bar", () => new Bar(window, parts.overview)],
        ["sidebar", () => new Side(window, parts.bar)],
      ]) {
        try {
          parts[name] = part();
        } catch (e) {
          log(name + ": " + e);
        }
      }
      const is = what => (window.matchMedia(what).matches ? "yes" : "no");
      log(`Windows' blur asked for: ${is("(-moz-windows-mica)")}; transparency effects in Windows (1 is on): ${transparency()}; a theme of its own: ${window.document.documentElement.hasAttribute("lwtheme")}; dark: ${is("(prefers-color-scheme: dark)")}; animations off in Windows: ${is("(prefers-reduced-motion)")}`);
    }
  } catch (e) {
    log("a window: " + e);
  }
}, "browser-delayed-startup-finished");

// What Firefox itself uses, for the log: after 2 minutes, then every 20. (Only sums, no sites.)
let before = null;
async function weigh() {
  try {
    const all = await ChromeUtils.requestProcInfo();
    const parts = [all, ...all.children];
    const mb = list => Math.round(list.reduce((sum, p) => sum + p.memory, 0) / 1048576);
    const cpu = parts.reduce((sum, p) => sum + p.cpuTime, 0) / 1e9;
    const now = Date.now() / 1000;
    const busy = before ? `, ${((100 * Math.max(0, cpu - before.cpu)) / (now - before.now)).toFixed(1)} % of one processor core since the last time` : "";
    before = { cpu, now };
    log(`Firefox: ${mb(parts)} MB in ${parts.length} processes (itself ${mb([all])}, the graphics ${mb(all.children.filter(p => p.type == "gpu"))}, websites ${mb(all.children.filter(p => /^web/.test(p.type)))})${busy}`);
  } catch (e) {
    log("weighing: " + e);
  }
}
const clock = Cc["@mozilla.org/timer;1"].createInstance(Ci.nsITimer);
clock.initWithCallback(() => {
  weigh();
  clock.initWithCallback(weigh, 20 * 60000, Ci.nsITimer.TYPE_REPEATING_SLACK);
}, 120000, Ci.nsITimer.TYPE_ONE_SHOT);
