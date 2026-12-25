// Safari's sidebar, in place of Firefox's: from the top of the window to the bottom, with the window's buttons on it.
// Your tabs, tab groups, bookmarks and history. Everything comes from Firefox itself, on this computer.
import { log } from "chrome://goldengate/content/log.sys.mjs";
import { say } from "chrome://goldengate/content/words.sys.mjs";
import { dot, COLOURS } from "chrome://goldengate/content/bar.sys.mjs";

const HTML = "http://www.w3.org/1999/xhtml";
const OPEN = "goldengate.sidebar";
const WIDE = "goldengate.sidebar.width";
const [LEAST, USUAL, MOST] = [200, 264, 460];
const MOVE = 360; // ms
const EASE = "cubic-bezier(0.32, 0.72, 0, 1)";
const DAYS = 300; // pages of the history, at most

const lazy = {};
ChromeUtils.defineESModuleGetters(lazy, {
  BrowserUtils: "resource://gre/modules/BrowserUtils.sys.mjs",
  PlacesUtils: "resource://gre/modules/PlacesUtils.sys.mjs",
  SessionStore: "moz-src:///browser/components/sessionstore/SessionStore.sys.mjs",
});

const site = url => {
  try {
    return new URL(url).hostname.replace(/^www\./, "");
  } catch (e) {
    return url;
  }
};
const iconOf = url => (/^https?:/.test(url) ? `page-icon:${url}` : "chrome://global/skin/icons/defaultFavicon.svg");

export class Side {
  constructor(window, bar) {
    this.window = window;
    this.bar = bar;
    const doc = (this.doc = window.document);
    this.root = doc.documentElement;
    this.toolbox = doc.getElementById("navigator-toolbox");
    this.below = doc.getElementById("browser");
    this.nav = doc.getElementById("nav-bar");
    this.button = doc.getElementById("sidebar-button");
    if (!this.toolbox || !this.below || !this.button) throw new Error("the window isn't as it was");
    this.wide = Math.min(MOST, Math.max(LEAST, Services.prefs.getIntPref(WIDE, USUAL)));
    this.where = "home";
    this.unfolded = new Set([lazy.PlacesUtils.bookmarks.toolbarGuid]);
    this.shownTabs = true;

    this.list = this.make("div", { class: "gg-list" });
    this.head = this.make("div", { class: "gg-head" });
    const edge = this.make("div", { class: "gg-edge" });
    this.panel = this.make("div", { id: "gg-side", role: "navigation", "aria-label": say("Sidebar") }, this.make("div", { class: "gg-top" }), this.head, this.list, edge);
    // (Before the bar, so that the window's buttons lie on it.)
    this.toolbox.before(this.panel);
    this.drag(edge);

    // One menu for all its rows, with what was pointed at.
    this.menu = doc.createXULElement("menupopup");
    this.menu.id = "gg-side-menu";
    doc.getElementById("mainPopupSet").append(this.menu);

    // The button, and Firefox's own ways to bookmarks and history (Ctrl + B, Ctrl + H), lead here.
    const own = window.SidebarController;
    const { toggle, show } = own;
    own.handleToolbarButtonClick = async () => this.toggle();
    const mine = { viewBookmarksSidebar: "bookmarks", viewHistorySidebar: "history" };
    own.toggle = (id, ...rest) => {
      if (!mine[id]) return toggle.call(own, id, ...rest);
      if (this.open && this.where == mine[id]) this.toggle(false);
      else this.go(mine[id]);
      return Promise.resolve();
    };
    own.show = (id, ...rest) => {
      if (!mine[id]) return show.call(own, id, ...rest);
      this.go(mine[id]);
      return Promise.resolve(true);
    };
    this.root.setAttribute("gg-side-ready", "");
    if (own.isOpen && mine[own.currentID]) own.hide();

    const soon = () => (this.later ??= window.requestAnimationFrame(() => {
      this.later = null;
      if (this.open && this.where == "home") this.draw();
    }));
    const tabs = window.gBrowser.tabContainer;
    for (const what of ["TabOpen", "TabClose", "TabMove", "TabGrouped", "TabUngrouped", "TabGroupCreate", "TabGroupRemoved", "TabGroupUpdate", "TabHide", "TabShow"]) tabs.addEventListener(what, soon);
    // (A page that's loading changes its tab many times: only that row changes then, not the whole list.)
    for (const what of ["TabAttrModified", "TabSelect"]) tabs.addEventListener(what, () => this.open && this.where == "home" && (this.freshening ??= window.requestAnimationFrame(() => this.freshen())));

    // While a button is down on a row the list stays as it is, or the click would be lost with the row.
    this.list.addEventListener("pointerdown", () => {
      this.held = true;
      const free = event => {
        // (A field losing the keyboard is a blur too.)
        if (event.type == "blur" && event.target != window) return;
        for (const what of ["pointerup", "pointercancel", "blur"]) window.removeEventListener(what, free, true);
        window.setTimeout(() => {
          this.held = false;
          if (this.due) this.draw();
        }, 0);
      };
      for (const what of ["pointerup", "pointercancel", "blur"]) window.addEventListener(what, free, true);
    });
    const news = () => {
      window.clearTimeout(this.waiting);
      this.waiting = window.setTimeout(() => this.open && this.where != "home" && !this.sought && this.draw(), 400);
    };
    const kinds = ["bookmark-added", "bookmark-removed", "bookmark-moved", "bookmark-title-changed", "page-visited", "page-removed", "history-cleared"];
    lazy.PlacesUtils.observers.addListener(kinds, news);
    window.addEventListener("unload", () => lazy.PlacesUtils.observers.removeListener(kinds, news), { once: true });

    if (Services.prefs.getBoolPref(OPEN, false)) this.toggle(true, true);
    log("the sidebar is there");
  }

  make(name, attributes, ...children) {
    const it = this.doc.createElementNS(HTML, name);
    for (const [key, value] of Object.entries(attributes ?? {})) if (value != null && value !== false) it.setAttribute(key, value === true ? "" : value);
    it.append(...children.filter(one => one != null && one !== false));
    return it;
  }

  // ---- In and out ----

  // The page takes its new width only once, at the end or at the start: it slides meanwhile, and no room is ever empty.
  toggle(open = !this.open, atOnce = false) {
    if (open == !!this.open) return;
    const { window, below } = this;
    this.open = open;
    Services.prefs.setBoolPref(OPEN, open);
    this.sliding?.cancel();
    this.sliding = null;
    if (open) this.draw();
    this.room();
    this.root.toggleAttribute("gg-side", open);
    const rest = () => {
      this.sliding = null;
      below.style.marginInlineStart = this.open ? `${this.wide}px` : "";
      this.settle();
    };
    if (atOnce || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return rest();
    const way = open ? ["0px 0px", `${this.wide}px 0px`] : [`${this.wide}px 0px`, "0px 0px"];
    if (!open) below.style.marginInlineStart = "";
    const sliding = (this.sliding = below.animate({ translate: way }, { duration: MOVE, easing: EASE, fill: "both" }));
    sliding.finished.then(
      () => {
        if (this.sliding != sliding) return;
        rest();
        sliding.cancel();
      },
      () => {} // (Turned round on the way.)
    );
  }

  // What stands beside it in the bar starts where it ends.
  room() {
    const { root, nav, button } = this;
    root.style.setProperty("--gg-side", `${this.open ? this.wide : 0}px`);
    root.style.setProperty("--gg-side-wide", `${this.wide}px`);
    const last = this.doc.getElementById("gg-groups") ?? button;
    const end = last.getBoundingClientRect().right - nav.getBoundingClientRect().left;
    root.style.setProperty("--gg-side-gap", `${this.open ? Math.max(0, Math.round(this.wide - end)) : 0}px`);
    if (this.bar) this.bar.beside = this.open ? this.wide : 0;
    this.bar?.soon?.();
  }

  settle() {
    this.bar?.soon?.();
    const glass = this.window.goldenGate;
    if (glass?.now) {
      glass.place();
      glass.paint();
    }
  }

  drag(edge) {
    const { window } = this;
    edge.addEventListener("pointerdown", event => {
      if (event.button) return;
      event.preventDefault();
      edge.setPointerCapture(event.pointerId);
      this.root.setAttribute("gg-side-drag", "");
      const from = event.clientX - this.wide;
      const move = event => {
        this.wide = Math.round(Math.min(MOST, window.innerWidth / 2, Math.max(LEAST, event.clientX - from)));
        this.below.style.marginInlineStart = `${this.wide}px`;
        this.room();
      };
      const end = () => {
        edge.removeEventListener("pointermove", move);
        this.root.removeAttribute("gg-side-drag");
        Services.prefs.setIntPref(WIDE, this.wide);
        this.settle();
      };
      edge.addEventListener("pointermove", move);
      edge.addEventListener("lostpointercapture", end, { once: true });
    });
    edge.addEventListener("dblclick", () => {
      this.wide = USUAL;
      Services.prefs.clearUserPref(WIDE);
      this.below.style.marginInlineStart = `${this.wide}px`;
      this.room();
      this.settle();
    });
  }

  // ---- What's on it ----

  go(where, back) {
    this.where = where;
    this.sought = "";
    if (this.open) this.draw(back ? "back" : "on");
    else this.toggle(true);
  }

  async draw(way) {
    this.due = this.held && !way;
    if (this.due) return;
    const turn = (this.turn = (this.turn ?? 0) + 1);
    try {
      const rows = await (this.where == "home" ? this.home() : this.where == "history" ? this.history() : this.bookmarks());
      if (turn != this.turn) return;
      const at = this.list.scrollTop;
      if (this.headed != this.where) this.heading();
      this.list.replaceChildren(...rows.filter(Boolean));
      this.list.scrollTop = way ? 0 : at;
      if (way && !this.window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
        for (const one of [this.list, this.head]) one.animate({ translate: [way == "back" ? "-28px 0" : "28px 0", "0 0"], opacity: [0, 1] }, { duration: 260, easing: EASE });
      }
    } catch (e) {
      log(`the sidebar, ${this.where}: ${e}`);
    }
  }

  heading() {
    this.headed = this.where;
    if (this.where == "home") return this.head.replaceChildren();
    const back = this.make("button", { class: "gg-back", title: say("Back"), "aria-label": say("Back") });
    back.addEventListener("click", () => this.go("home", true));
    const name = this.make("span", { class: "gg-name" }, say(this.where == "history" ? "History" : "Bookmarks"));
    const field = this.make("input", { class: "gg-seek", type: "text", placeholder: say("Search"), spellcheck: "false" });
    field.addEventListener("input", () => {
      this.window.clearTimeout(this.typing);
      this.typing = this.window.setTimeout(() => {
        this.sought = field.value.trim();
        this.draw();
      }, 120);
    });
    field.addEventListener("keydown", event => {
      if (event.key != "Escape") return;
      event.preventDefault();
      if (!field.value) return this.go("home", true);
      field.value = this.sought = "";
      this.draw();
    });
    this.head.replaceChildren(this.make("div", { class: "gg-headline" }, back, name), field);
  }

  // The rows of the tabs as they are now: name, picture, and which is in front.
  freshen() {
    this.freshening = null;
    if (!this.open || this.where != "home") return;
    for (const [tab, row] of this.its ?? []) {
      const label = row.querySelector(".gg-label");
      if (label.textContent != tab.label) row.title = label.textContent = tab.label;
      const icon = row.querySelector(".gg-icon");
      const src = tab.getAttribute("image") || iconOf("");
      if (icon && icon.getAttribute("src") != src) icon.setAttribute("src", src);
      row.toggleAttribute("gg-lit", tab.selected);
    }
  }

  // One row. `does` gets the click; `menu` the rows of its own menu.
  row({ glyph, image, label, more, deep, lit, fold, does, menu, shut, attributes }) {
    const it = this.make(
      "div",
      { class: "gg-row", role: "button", title: label, "gg-lit": !!lit, style: deep ? `--deep: ${deep}` : null, ...attributes },
      fold == null ? null : this.make("span", { class: "gg-fold", "gg-open": !!fold }),
      glyph ? this.make("span", { class: "gg-glyph" }, glyph) : image ? this.make("img", { class: "gg-icon", src: image, alt: "" }) : null,
      this.make("span", { class: "gg-label" }, label),
      more ? this.make("span", { class: "gg-more" }, more) : null
    );
    if (shut) {
      const cross = this.make("button", { class: "gg-shut", "aria-label": say("Close Tab") });
      cross.addEventListener("click", event => {
        event.stopPropagation();
        shut();
      });
      it.append(cross);
    }
    const act = event => {
      try {
        does(event);
      } catch (e) {
        log("a row of the sidebar: " + e);
      }
    };
    it.addEventListener("click", event => event.button == 0 && act(event));
    it.addEventListener("auxclick", event => event.button == 1 && act(event));
    if (menu) {
      it.addEventListener("contextmenu", event => {
        event.preventDefault();
        event.stopPropagation();
        this.menu.replaceChildren(...menu().map(one => one ?? this.doc.createXULElement("menuseparator")));
        this.menu.openPopupAtScreen(event.screenX, event.screenY, true, event);
      });
    }
    return it;
  }

  item(label, does) {
    const it = this.doc.createXULElement("menuitem");
    it.setAttribute("label", say(label));
    it.addEventListener("command", () => {
      try {
        const done = does();
        done?.catch?.(e => log("a menu of the sidebar: " + e));
      } catch (e) {
        log("a menu of the sidebar: " + e);
      }
    });
    return it;
  }

  group(text) {
    return this.make("div", { class: "gg-group" }, text);
  }

  none(text) {
    return this.make("div", { class: "gg-empty" }, say(text));
  }

  // Tabs and tab groups, then what's kept.
  home() {
    const { gBrowser } = this.window;
    const tabs = gBrowser.openTabs.filter(tab => !tab.hidden && !tab.closing);
    const loose = tabs.filter(tab => !tab.group);
    const its = (this.its = new Map());
    const tab = (one, deep) => {
      const row = this.row({
        image: one.getAttribute("image") || iconOf(""),
        label: one.label,
        deep,
        lit: one.selected,
        does: event => (event.button == 1 ? gBrowser.removeTab(one, { animate: true }) : (gBrowser.selectedTab = one)),
        shut: () => gBrowser.removeTab(one, { animate: true }),
        menu: () => [this.item("Copy Link", () => this.copy(one.linkedBrowser.currentURI.spec)), this.item("Duplicate Tab", () => gBrowser.duplicateTab(one)), null, this.item("Close Tab", () => gBrowser.removeTab(one, { animate: true }))],
      });
      its.set(one, row);
      return row;
    };
    const rows = [
      this.row({
        glyph: "\ue426",
        label: loose.length == 1 ? say("1 Tab") : say("%d Tabs", loose.length),
        fold: this.shownTabs,
        does: () => {
          this.shownTabs = !this.shownTabs;
          this.draw();
        },
      }),
      ...(this.shownTabs ? loose.map(one => tab(one, 1)) : []),
    ];
    const groups = gBrowser.tabGroups ?? [];
    const isPrivate = this.window.PrivateBrowsingUtils?.isWindowPrivate(this.window);
    const saved = isPrivate ? [] : lazy.SessionStore.getSavedTabGroups();
    if (groups.length || saved.length) {
      rows.push(this.group(say("Tab Groups")));
      for (const one of groups) {
        rows.push(
          this.row({
            image: dot(COLOURS[one.color] ?? COLOURS.gray),
            label: one.label || say("Unnamed Group"),
            fold: !one.collapsed,
            more: String(one.tabs.length),
            does: () => {
              one.collapsed = !one.collapsed;
              this.draw();
            },
          })
        );
        if (!one.collapsed) rows.push(...one.tabs.map(it => tab(it, 1)));
      }
      for (const one of saved) rows.push(this.row({ image: dot(COLOURS[one.color] ?? COLOURS.gray), label: one.name || say("Unnamed Group"), does: () => lazy.SessionStore.openSavedTabGroup(one.id, this.window) }));
    }
    rows.push(
      this.group(say("Collections")),
      this.row({ glyph: "\ue05f", label: say("Bookmarks"), attributes: { "gg-on": true }, does: () => this.go("bookmarks") }),
      this.row({ glyph: "\ue1f5", label: say("History"), attributes: { "gg-on": true }, does: () => this.go("history") })
    );
    return rows;
  }

  copy(text) {
    Cc["@mozilla.org/widget/clipboardhelper;1"].getService(Ci.nsIClipboardHelper).copyString(text);
  }

  // Opens a kept page: here, or in a new tab with Ctrl or the middle button.
  visit(url, event) {
    // (Little programs kept as bookmarks need a page to work on; Firefox's own menu starts those.)
    if (/^(javascript|data):/i.test(url)) return;
    const where = event ? lazy.BrowserUtils.whereToOpenLink(event, false, true) : "tab";
    this.window.openTrustedLinkIn(url, where == "save" ? "tab" : where);
  }

  page({ url, title, deep, more, remove }) {
    return this.row({
      image: iconOf(url),
      label: title || site(url),
      deep,
      more,
      does: event => this.visit(url, event),
      menu: () => [this.item("Open in New Tab", () => this.window.openTrustedLinkIn(url, "tab")), this.item("Open in New Window", () => this.window.openTrustedLinkIn(url, "window")), null, this.item("Copy Link", () => this.copy(url)), null, this.item("Delete", remove)],
    });
  }

  async bookmarks() {
    const { bookmarks } = lazy.PlacesUtils;
    const names = { [bookmarks.toolbarGuid]: "Favorites", [bookmarks.menuGuid]: "Bookmarks Menu", [bookmarks.unfiledGuid]: "Other Bookmarks" };
    const roots = await Promise.all(Object.keys(names).map(guid => lazy.PlacesUtils.promiseBookmarksTree(guid)));
    const rows = [];
    const seek = this.sought?.toLowerCase();
    const leaf = (one, deep) => rows.push(this.page({ url: one.uri, title: one.title, deep, remove: () => bookmarks.remove(one.guid) }));
    const walk = (folder, deep) => {
      for (const one of folder.children ?? []) {
        if (one.uri) {
          // (Firefox's own lists, "most visited" and the like, aren't pages.)
          if (one.uri.startsWith("place:")) continue;
          if (!seek || one.title?.toLowerCase().includes(seek) || one.uri.toLowerCase().includes(seek)) leaf(one, deep);
        } else if (one.children || one.type == "text/x-moz-place-container") put(one, one.title, deep);
      }
    };
    const put = (folder, name, deep) => {
      if (seek) return walk(folder, 0);
      const open = this.unfolded.has(folder.guid);
      rows.push(
        this.row({
          glyph: "\ue0d7",
          label: name || say("Untitled"),
          deep,
          fold: open,
          does: () => {
            if (open) this.unfolded.delete(folder.guid);
            else this.unfolded.add(folder.guid);
            this.draw();
          },
          attributes: { "gg-on": true },
        })
      );
      if (open) walk(folder, deep + 1);
    };
    for (const root of roots) if (root && (root.children?.length || root.guid == bookmarks.toolbarGuid)) put(root, say(names[root.guid]), 0);
    return rows.length ? rows : [this.none("Nothing Found")];
  }

  history() {
    const { history } = lazy.PlacesUtils;
    const query = history.getNewQuery();
    const options = history.getNewQueryOptions();
    if (this.sought) query.searchTerms = this.sought;
    options.sortingMode = options.SORT_BY_DATE_DESCENDING;
    options.maxResults = DAYS;
    const found = history.executeQuery(query, options).root;
    const rows = [];
    found.containerOpen = true;
    try {
      const locale = Services.locale.appLocaleAsBCP47;
      const start = days => new Date(new Date().setHours(0, 0, 0, 0) - days * 864e5 + 36e5 * 2).setHours(0, 0, 0, 0);
      const [today, yesterday] = [start(0), start(1)];
      let day = null;
      for (let i = 0; i < found.childCount; i++) {
        const one = found.getChild(i);
        const when = new Date(one.time / 1000);
        const its = when >= today ? say("Today") : when >= yesterday ? say("Yesterday") : when.toLocaleDateString(locale, { weekday: "long", day: "numeric", month: "long" });
        if (its != day) rows.push(this.group((day = its)));
        const url = one.uri;
        rows.push(this.page({ url, title: one.title, more: when.toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit" }), remove: () => history.remove(url) }));
      }
    } finally {
      found.containerOpen = false;
    }
    return rows.length ? rows : [this.none("Nothing Found")];
  }
}
