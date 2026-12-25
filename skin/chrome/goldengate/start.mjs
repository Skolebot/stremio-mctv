// What's on the start page. Everything comes from Firefox's own bookmarks, history and counts on this computer.
import { say } from "chrome://goldengate/content/words.sys.mjs";
import { log } from "chrome://goldengate/content/log.sys.mjs";

const { NewTabUtils } = ChromeUtils.importESModule("resource://gre/modules/NewTabUtils.sys.mjs");
const { PlacesUtils } = ChromeUtils.importESModule("resource://gre/modules/PlacesUtils.sys.mjs");
const { BrowserUtils } = ChromeUtils.importESModule("resource://gre/modules/BrowserUtils.sys.mjs");
const { PrivateBrowsingUtils } = ChromeUtils.importESModule("resource://gre/modules/PrivateBrowsingUtils.sys.mjs");
const { SessionStore } = ChromeUtils.importESModule("moz-src:///browser/components/sessionstore/SessionStore.sys.mjs");

const TIPPY = "chrome://activity-stream/content/data/content/tippytop/";
const ROW = 8;
const HIDDEN = "goldengate.start.hidden";
const PARTS = ["Favorites", "Frequently Visited", "Privacy Report", "Recently Closed"];

const main = document.querySelector("main");
const top = window.browsingContext.topChromeWindow;
const more = new Set(); // sections shown in full

const make = (name, attributes, ...children) => {
  const it = document.createElement(name);
  for (const [key, value] of Object.entries(attributes ?? {})) it.setAttribute(key, value);
  it.append(...children);
  return it;
};
const svg = (inner, box = 24) => {
  const it = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  for (const [key, value] of Object.entries({ viewBox: `0 0 ${box} ${box}`, fill: "none", stroke: "currentColor", "stroke-width": 1.7, "stroke-linecap": "round", "stroke-linejoin": "round" })) it.setAttribute(key, value);
  for (const d of inner) {
    const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
    path.setAttribute("d", d);
    it.append(path);
  }
  return it;
};
const site = url => URL.parse(url)?.hostname.replace(/^www\./, "") ?? "";
const web = url => /^https?:\/\//.test(url ?? "");

// ---- Pictures ----

let tippy = null;
async function known(url) {
  tippy ??= (async () => {
    const all = new Map();
    try {
      for (const one of await (await fetch(TIPPY + "top_sites.json")).json()) for (const domain of one.domains) all.set(domain, TIPPY + one.image_url);
    } catch (e) {
      // (Then the sites' own.)
    }
    return all;
  })();
  return (await tippy).get(site(url));
}

const COLOURS = ["#5e5ce6", "#0a84ff", "#30b0c7", "#34a853", "#ff9500", "#ff3b30", "#ff2d55", "#af52de", "#8e8e93"];

// A big picture fills its tile, a small one lies in the middle of it, and a site without one gets its first letter.
async function dress(icon, url, name) {
  const letter = () => {
    const word = (name || site(url)).trim();
    let sum = 0;
    for (const c of site(url)) sum = (sum * 31 + c.charCodeAt(0)) >>> 0;
    icon.className = "icon letter";
    icon.style.setProperty("--colour", COLOURS[sum % COLOURS.length]);
    icon.replaceChildren(([...word][0] ?? "?").toUpperCase());
  };
  try {
    const best = await known(url);
    const image = new Image();
    image.src = best ?? `page-icon:${url}#size=${Math.round(96 * devicePixelRatio)}`;
    await image.decode();
    const small = Math.min(image.naturalWidth || 64, image.naturalHeight || 64);
    if (!best && small <= 16 && (await plain(image))) return letter();
    if (small >= 57 && (best || solid(image))) icon.classList.add("full");
    icon.replaceChildren(image);
  } catch (e) {
    letter();
  }
}

function pixels(image, size) {
  const canvas = new OffscreenCanvas(size, size).getContext("2d", { willReadFrequently: true });
  canvas.drawImage(image, 0, 0, size, size);
  return canvas.getImageData(0, 0, size, size).data;
}
// Nothing to be seen through at its edges: it may fill the tile.
const solid = image => {
  try {
    const px = pixels(image, 16);
    const at = (x, y) => px[(y * 16 + x) * 4 + 3];
    return [at(8, 0), at(0, 8), at(15, 8), at(8, 15), at(2, 2), at(13, 2), at(2, 13), at(13, 13)].every(a => a > 235);
  } catch (e) {
    return false;
  }
};
// Firefox's own globe for a site without a picture.
let globe = null;
const plain = async image => {
  globe ??= (async () => {
    const it = new Image();
    it.src = "page-icon:https://nothing.invalid/";
    await it.decode();
    return pixels(it, 16).join();
  })();
  try {
    return pixels(image, 16).join() == (await globe);
  } catch (e) {
    return false;
  }
};

// ---- Going there ----

function go(url, event) {
  const where = event ? BrowserUtils.whereToOpenLink(event, false, true) : "current";
  open(url, where);
}
function open(url, where) {
  // (As if from no page at all: a website never hears that you came from here.)
  top.openLinkIn(url, where, { triggeringPrincipal: Services.scriptSecurityManager.createNullPrincipal({}), fromChrome: true });
}

// A right-click menu, made in the window itself so that it looks like every other.
function menu(rows, event, at) {
  const doc = top.document;
  doc.getElementById("gg-start-menu")?.remove();
  const popup = doc.createXULElement("menupopup");
  popup.id = "gg-start-menu";
  for (const row of rows) {
    if (!row) {
      popup.append(doc.createXULElement("menuseparator"));
      continue;
    }
    const [label, does, checked] = row;
    const item = doc.createXULElement("menuitem");
    item.setAttribute("label", say(label));
    if (checked !== undefined) {
      item.setAttribute("type", "checkbox");
      item.setAttribute("autocheck", "false");
      if (checked) item.setAttribute("checked", "true");
    }
    item.addEventListener("command", does);
    popup.append(item);
  }
  popup.addEventListener("popuphidden", e => e.target == popup && top.setTimeout(() => popup.remove(), 500));
  doc.getElementById("mainPopupSet").append(popup);
  if (at) {
    const is = at.getBoundingClientRect();
    popup.openPopupAtScreen(window.mozInnerScreenX + is.right, window.mozInnerScreenY + is.top - 8, true);
  } else popup.openPopupAtScreen(event.screenX, event.screenY, true, event);
}

// ---- The parts ----

function tile({ url, title, remove }) {
  const icon = make("span", { class: "icon" });
  const name = title || site(url);
  const it = make("a", { class: "tile", href: url, title: name, draggable: "false" }, icon, make("span", { class: "name" }, name));
  dress(icon, url, name);
  it.addEventListener("click", event => {
    event.preventDefault();
    go(url, event);
  });
  it.addEventListener("auxclick", event => {
    if (event.button != 1) return;
    event.preventDefault();
    go(url, event);
  });
  it.addEventListener("contextmenu", event => {
    event.preventDefault();
    menu(
      [
        ["Open in New Tab", () => open(url, "tabshifted")],
        ["Open in New Window", () => open(url, "window")],
        ["Copy Link", () => Cc["@mozilla.org/widget/clipboardhelper;1"].getService(Ci.nsIClipboardHelper).copyString(url)],
        null,
        remove,
      ],
      event
    );
  });
  return it;
}

function section(name, sites) {
  if (!sites.length) return null;
  const all = more.has(name);
  const head = make("header", {}, make("h2", {}, say(name)));
  if (sites.length > ROW * 2) {
    const button = make("button", {}, say(all ? "Show Less" : "Show More"));
    button.addEventListener("click", () => {
      if (all) more.delete(name);
      else more.add(name);
      draw();
    });
    head.append(button);
  }
  return make("section", {}, head, make("div", { class: "tiles" }, ...(all ? sites : sites.slice(0, ROW * 2)).map(tile)));
}

// Your shortcuts on Firefox's own start page, then what's on the bookmarks' row.
async function favorites() {
  const out = [];
  const seen = new Set();
  const add = (url, title, remove) => {
    if (!web(url) || seen.has(url)) return;
    seen.add(url);
    out.push({ url, title, remove });
  };
  for (const link of NewTabUtils.pinnedLinks.links) {
    if (link)
      add(link.url, link.label || link.customTitle || link.title, [
        "Remove from Favorites",
        () => {
          NewTabUtils.pinnedLinks.unpin(link);
          draw();
        },
      ]);
  }
  try {
    const row = await PlacesUtils.promiseBookmarksTree(PlacesUtils.bookmarks.toolbarGuid);
    for (const one of row?.children ?? []) {
      if (one.uri)
        add(one.uri, one.title, [
          "Remove from Favorites",
          async () => {
            await PlacesUtils.bookmarks.remove(one.guid);
            draw();
          },
        ]);
    }
  } catch (e) {
    log("start page, bookmarks: " + e);
  }
  return out.slice(0, 48);
}

async function frequent(besides) {
  const have = new Set(besides.map(one => site(one.url)));
  try {
    const links = await NewTabUtils.activityStreamLinks.getTopSites({ numItems: 40, includeFavicon: false });
    return links
      .filter(link => web(link.url) && !have.has(site(link.url)))
      .slice(0, 24)
      .map(link => ({
        url: link.url,
        title: short(link),
        remove: [
          "Hide This Site",
          () => {
            NewTabUtils.activityStreamLinks.blockURL({ url: link.url });
            draw();
          },
        ],
      }));
  } catch (e) {
    log("start page, history: " + e);
    return [];
  }
}

// ("YouTube", not "(4) Home - YouTube": the site's own name if its page has it, else the address without its ending.)
function short(link) {
  const host = site(link.url);
  const word = host.split(".").slice(-2)[0] ?? host;
  const parts = (link.title ?? "").replace(/^\(\d+\)\s*/, "").split(/\s+[-–—|·•:]\s+/);
  return parts.find(part => part.toLowerCase().replaceAll(/[^\p{L}\p{N}]/gu, "").includes(word.toLowerCase().replaceAll(/[^\p{L}\p{N}]/gu, "")) && part.length < 28) ?? word[0].toUpperCase() + word.slice(1);
}

async function report() {
  const now = Date.now();
  let n = 0;
  try {
    const rows = await Cc["@mozilla.org/tracking-db-service;1"].getService(Ci.nsITrackingDBService).getEventsByDateRange(now - 7 * 864e5, now);
    for (const row of rows) n += row.getResultByName("count");
  } catch (e) {
    log("start page, trackers: " + e);
  }
  const shield = svg(["M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"]);
  const text = n ? say("In the last seven days, %d trackers were kept from profiling you.", n.toLocaleString(Services.locale.appLocaleAsBCP47)) : say("No trackers in the last seven days.");
  const card = make("a", { class: "card", href: "about:protections" }, shield, make("span", {}, text));
  card.addEventListener("click", event => {
    event.preventDefault();
    top.openTrustedLinkIn("about:protections", "tab");
  });
  return make("section", {}, make("header", {}, make("h2", {}, say("Privacy Report"))), card);
}

function closed() {
  let tabs = [];
  try {
    tabs = SessionStore.getClosedTabDataForWindow(top);
  } catch (e) {
    log("start page, closed tabs: " + e);
  }
  const rows = tabs
    .map((tab, i) => ({ i, title: tab.title, url: tab.state?.entries?.[(tab.state.index ?? 1) - 1]?.url }))
    .filter(tab => web(tab.url))
    .slice(0, 6)
    .map(({ i, title, url }) => {
      const icon = make("span", { class: "icon" });
      dress(icon, url, site(url));
      const row = make("button", { class: "row" }, icon, make("div", {}, make("b", {}, title || site(url)), make("small", {}, site(url))));
      row.addEventListener("click", () => top.SessionWindowUI.undoCloseTab(top, i));
      return row;
    });
  return rows.length ? make("section", {}, make("header", {}, make("h2", {}, say("Recently Closed"))), make("div", { class: "rows" }, ...rows)) : null;
}

const hidden = () => new Set(Services.prefs.getStringPref(HIDDEN, "").split(",").filter(Boolean));

function chooser() {
  const button = make("button", { id: "choose", title: say("Edit…") }, svg(["M4 7h9M17 7h3M4 17h3M11 17h9", "M15 9a2 2 0 1 0 0-4 2 2 0 0 0 0 4zM9 19a2 2 0 1 0 0-4 2 2 0 0 0 0 4z"]));
  button.addEventListener("click", event => {
    const off = hidden();
    menu(
      PARTS.map(part => [
        part,
        () => {
          if (!off.delete(part)) off.add(part);
          Services.prefs.setStringPref(HIDDEN, [...off].join(","));
          draw();
        },
        !off.has(part),
      ]),
      event,
      button
    );
  });
  return button;
}

let turn = 0;
async function draw() {
  const mine = ++turn;
  if (PrivateBrowsingUtils.isContentWindowPrivate(window)) {
    main.replaceChildren(make("div", { class: "private" }, make("h1", {}, say("Private Browsing Enabled")), make("p", {}, say("Firefox keeps the pages you visit, what you search for and what you fill in out of its history in this window. Websites and your network can still see you."))));
    return;
  }
  const off = hidden();
  NewTabUtils.init?.();
  let first = off.has(PARTS[0]) ? [] : await favorites();
  let often = await frequent(first);
  // (Nothing chosen yet: what's visited most is there instead.)
  const parts = [off.has(PARTS[0]) ? null : section("Favorites", first.length ? first : often.splice(0, ROW)), off.has(PARTS[1]) ? null : section("Frequently Visited", often), off.has(PARTS[2]) ? null : await report(), off.has(PARTS[3]) ? null : closed()];
  if (mine != turn) return;
  main.replaceChildren(...parts.filter(Boolean));
  if (!document.getElementById("choose")) document.body.append(chooser());
}

document.title = say("Start Page");
document.addEventListener("contextmenu", event => event.preventDefault());
draw().catch(e => log("start page: " + e));
// (Come back to later, it shows what's new.)
document.addEventListener("visibilitychange", () => document.visibilityState == "visible" && draw().catch(() => {}));
