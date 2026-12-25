// The bar as Safari has it: share, new tab and tab overview together at the right end, the tab groups' arrow beside the
// sidebar's button, the address in the very middle, and only the site in it until you click it.
import { log } from "chrome://goldengate/content/log.sys.mjs";
import { say } from "chrome://goldengate/content/words.sys.mjs";

const HOLD = 420; // ms: a button held this long shows its menu
const HTML = "http://www.w3.org/1999/xhtml";

const lazy = {};
ChromeUtils.defineESModuleGetters(lazy, {
  BrowserUtils: "resource://gre/modules/BrowserUtils.sys.mjs",
  SessionStore: "moz-src:///browser/components/sessionstore/SessionStore.sys.mjs",
  SharingUtils: "moz-src:///browser/components/sharing/SharingUtils.sys.mjs",
});

// A group's colour as a dot before its name.
export const dot = colour => `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><circle cx="8" cy="8" r="5" fill="${colour}"/></svg>`)}`;
export const COLOURS = { blue: "#0a84ff", purple: "#bf5af2", cyan: "#64d2ff", orange: "#ff9f0a", yellow: "#ffd60a", pink: "#ff375f", green: "#30d158", gray: "#98989d", red: "#ff453a" };

export class Bar {
  constructor(window, overview) {
    this.window = window;
    this.overview = overview;
    const doc = (this.doc = window.document);
    this.nav = doc.getElementById("nav-bar");
    this.popups = doc.getElementById("mainPopupSet");
    this.menus();
    this.right();
    this.groups();
    this.middle();
    this.site();
    doc.documentElement.setAttribute("gg-bar", "");
  }

  make(name, attributes, ...children) {
    const it = this.doc.createXULElement(name);
    for (const [key, value] of Object.entries(attributes ?? {})) if (value != null && value !== false) it.setAttribute(key, value === true ? "true" : value);
    it.append(...children);
    return it;
  }

  // ---- Menus: rows are put on them as they open ----

  menus() {
    const menu = (id, rows) => {
      const popup = this.make("menupopup", { id });
      popup.addEventListener("popupshowing", event => {
        if (event.target != popup) return;
        popup.replaceChildren(...rows.call(this).filter(Boolean));
      });
      this.popups.append(popup);
      return popup;
    };
    this.share = menu("gg-share-menu", this.shareRows);
    this.closed = menu("gg-closed-menu", this.closedRows);
    this.group = menu("gg-groups-menu", this.groupRows);
  }

  row(label, does, more) {
    const item = this.make("menuitem", { label, ...more });
    item.addEventListener("command", () => {
      try {
        does();
      } catch (e) {
        log(`"${item.id || "a row"}" of the bar: ${e}`);
      }
    });
    return item;
  }

  line() {
    return this.make("menuseparator");
  }

  shareRows() {
    const { window, doc } = this;
    const browser = window.gBrowser.selectedBrowser;
    const can = !!lazy.BrowserUtils.getShareableURL(browser.currentURI);
    const node = { contextBrowserToShare: Cu.getWeakReference(browser), browsersToShare: null, documentGlobal: window };
    const off = !can;
    return [
      this.row(
        say("Copy Link"),
        () => {
          lazy.SharingUtils.copyLink(node);
          window.setTimeout(() => window.ConfirmationHint?.show(doc.getElementById("gg-share"), "confirmation-hint-link-copied"), 120);
        },
        { disabled: off }
      ),
      this.row(say("Email Link…"), () => lazy.SharingUtils.sendEmail(node), { disabled: off }),
      Services.prefs.getBoolPref("browser.shareqrcode.enabled", false) && this.row(say("Create QR Code"), () => lazy.SharingUtils.showQRCode(node), { disabled: off }),
      this.line(),
      this.row(say("Add Bookmark…"), () => window.PlacesCommandHook.bookmarkPage(), { disabled: off }),
      this.row(say("Take Screenshot"), () => Services.obs.notifyObservers(window, "menuitem-screenshot", "SharePanel")),
      this.row(say("Print…"), () => doc.getElementById("cmd_print").doCommand()),
      this.line(),
      this.row(say("Share with Windows…"), () => lazy.SharingUtils.shareOnWindows(node), { disabled: off }),
    ];
  }

  // Safari's: the new tab's button, held down, has the tabs closed last.
  closedRows() {
    const { window } = this;
    const closed = lazy.SessionStore.getClosedTabDataForWindow(window).slice(0, 14);
    if (!closed.length) return [this.make("menuitem", { label: say("No Recently Closed Tabs"), disabled: true })];
    return closed.map((tab, i) => {
      const url = tab.state?.entries?.[(tab.state.index ?? 1) - 1]?.url;
      return this.row(tab.title || url || say("New Tab"), () => window.SessionWindowUI.undoCloseTab(window, i), { class: "menuitem-iconic", image: url && /^https?:/.test(url) ? ChromeUtils.encodeURIForSrcset(`page-icon:${url}`) : "chrome://global/skin/icons/defaultFavicon.svg" });
    });
  }

  groupRows() {
    const { window } = this;
    const { gBrowser } = window;
    const here = gBrowser.selectedTab.group;
    const icon = colour => ({ class: "menuitem-iconic", image: dot(COLOURS[colour] ?? COLOURS.gray) });
    const open = gBrowser.tabGroups.map(group =>
      this.row(
        group.label || say("Unnamed Group"),
        () => {
          group.collapsed = false;
          gBrowser.selectedTab = group.tabs.includes(gBrowser.selectedTab) ? gBrowser.selectedTab : group.tabs[0];
        },
        { ...icon(group.color), type: "checkbox", checked: group == here, autocheck: "false" }
      )
    );
    const saved = window.PrivateBrowsingUtils?.isWindowPrivate(window) ? [] : lazy.SessionStore.getSavedTabGroups().map(group => this.row(group.name || say("Unnamed Group"), () => lazy.SessionStore.openSavedTabGroup(group.id, window), icon(group.color)));
    const make = tab => {
      const group = gBrowser.addTabGroup([tab], { insertBefore: tab });
      if (group) gBrowser.tabGroupMenu.openCreateModal(group);
    };
    return [
      ...open,
      open.length && saved.length ? this.line() : null,
      ...saved,
      open.length || saved.length ? this.line() : null,
      this.row(say("New Empty Tab Group"), () => {
        const tab = gBrowser.addTrustedTab(window.BROWSER_NEW_TAB_URL);
        gBrowser.selectedTab = tab;
        make(tab);
      }),
      this.row(say("New Tab Group with This Tab"), () => make(gBrowser.selectedTab), { disabled: gBrowser.selectedTab.pinned }),
    ];
  }

  // `popup` drops down from this button.
  drop(popup, button, event) {
    if (this.justClosed == popup && this.window.performance.now() - this.closedAt < 250) return;
    popup.openPopup(button, { position: "after_start", y: 5, triggerEvent: event });
  }

  button(id, label, does, menu) {
    const { window } = this;
    const it = this.make("toolbarbutton", { id, class: "toolbarbutton-1 chromeclass-toolbar-additional", tooltiptext: say(label), "aria-label": say(label), context: menu?.id });
    let held = null;
    it.addEventListener("mousedown", event => {
      if (event.button || !menu) return;
      held = window.setTimeout(() => {
        held = "shown";
        this.drop(menu, it, event);
      }, HOLD);
    });
    const free = () => {
      if (held != "shown") window.clearTimeout(held);
    };
    it.addEventListener("mouseup", free);
    it.addEventListener("mouseleave", free);
    it.addEventListener("command", event => {
      const was = held;
      held = null;
      if (was != "shown") does(it, event);
    });
    return it;
  }

  // ---- The right end ----

  right() {
    const { window } = this;
    const share = this.button("gg-share", "Share", (it, event) => this.drop(this.share, it, event));
    const fresh = this.button("gg-new", "New Tab", () => window.BrowserCommands.openTab(), this.closed);
    fresh.addEventListener("click", event => {
      if (event.button == 1) window.BrowserCommands.openTab({ event });
    });
    const tabs = this.button("gg-tabs", "Tab Overview", () => this.overview?.toggle());
    const right = this.make("toolbaritem", { id: "gg-right", skipintoolbarset: true }, share, fresh, tabs);
    this.nav.querySelector("#PanelUI-button").after(right);
    // (The glass under what's between the address and these.)
    this.plate = this.doc.createElementNS(HTML, "div");
    this.plate.id = "gg-plate";
    this.nav.append(this.plate);
    this.share.addEventListener("popuphidden", () => this.shut(this.share));
  }

  // (Pressing a button whose menu is open only closes that.)
  shut(popup) {
    this.justClosed = popup;
    this.closedAt = this.window.performance.now();
  }

  // The arrow beside the sidebar's button.
  groups() {
    const beside = this.doc.getElementById("sidebar-button");
    const arrow = this.button("gg-groups", "Tab Groups", (it, event) => this.drop(this.group, beside ?? it, event));
    arrow.setAttribute("skipintoolbarset", "true");
    arrow.setAttribute("overflows", "false");
    this.group.addEventListener("popuphidden", () => this.shut(this.group));
    if (beside) beside.after(arrow);
    else this.nav.querySelector("#nav-bar-customization-target").prepend(arrow);
  }

  // ---- The address in the middle of the window ----

  middle() {
    const { window, nav } = this;
    const target = nav.querySelector("#nav-bar-customization-target");
    const address = nav.querySelector("#urlbar-container");
    const measure = () => {
      this.later = null;
      const all = nav.getBoundingClientRect();
      const wide = one => one.getBoundingClientRect().width;
      const springs = [...target.querySelectorAll(":scope > toolbarspring")];
      const at = address.getBoundingClientRect();
      if (!all.width || !at.width) return;
      // The glass under the extensions, the downloads and the menu.
      const seen = [...target.querySelectorAll(":scope > :is(toolbarbutton, toolbaritem)"), ...nav.querySelectorAll(":scope > :is(#nav-bar-overflow-button, #PanelUI-button)")]
        .map(one => [one, one.getBoundingClientRect()])
        .filter(([one, is]) => is.width && one != address && one.id != "stop-reload-button" && is.left >= at.right - 1)
        .map(([, is]) => is);
      const from = Math.min(...seen.map(is => is.left));
      const to = Math.max(...seen.map(is => is.right));
      nav.style.setProperty("--gg-plate-wide", seen.length ? `${Math.round(to - from)}px` : "0px");
      nav.style.setProperty("--gg-plate-right", seen.length ? `${Math.round(all.right - to)}px` : "0px");
      // What there is to the left and to the right of it, the springs aside.
      const before = springs.filter(one => address.compareDocumentPosition(one) & 2).reduce((sum, one) => sum + wide(one), 0);
      const after = springs.filter(one => address.compareDocumentPosition(one) & 4).reduce((sum, one) => sum + wide(one), 0);
      // (Beside the sidebar it's in the middle of what's left.)
      const left = at.left - all.left - (this.beside ?? 0) - before;
      const right = all.right - at.right - after;
      const more = Math.round(left - right);
      if (more == this.more) return;
      this.more = more;
      nav.style.setProperty("--gg-more-left", `${Math.max(0, more)}px`);
      nav.style.setProperty("--gg-more-right", `${Math.max(0, -more)}px`);
    };
    const soon = (this.soon = () => (this.later ??= window.requestAnimationFrame(measure)));
    const watch = new window.ResizeObserver(soon);
    const all = () => {
      for (const one of [...target.children, ...nav.children]) if (one.localName != "toolbarspring" && ![target, address, this.plate].includes(one)) watch.observe(one);
      soon();
    };
    watch.observe(nav);
    new window.MutationObserver(all).observe(target, { childList: true });
    all();
  }

  // ---- Only the site ----

  site() {
    const { window, doc } = this;
    const { gBrowser } = window;
    const bar = doc.getElementById("urlbar");
    this.name = doc.createElementNS(HTML, "div");
    this.name.id = "gg-site";
    const warning = doc.createElementNS(HTML, "span");
    const host = doc.createElementNS(HTML, "span");
    warning.className = "gg-warning";
    this.name.append(warning, host);
    bar.querySelector(".urlbar-input-container").append(this.name);
    const show = (uri = gBrowser.selectedBrowser.currentURI) => {
      let name = "";
      let bare = false;
      try {
        // (Inside the reader's page there's the real one.)
        if (uri.spec.startsWith("about:reader?")) uri = Services.io.newURI(new URLSearchParams(uri.spec.slice(13)).get("url"));
        if (/^https?$/.test(uri.scheme)) {
          // (As Firefox itself writes it: names that could be taken for others stay in their plain form.)
          name = uri.displayHost.replace(/^www\./, "") + (uri.port > 0 ? `:${uri.port}` : "");
          bare = uri.scheme == "http" && !/^(localhost|127\.|\[::1\])/.test(uri.host) && !uri.host.endsWith(".localhost");
        }
      } catch (e) {
        // (No host.)
      }
      host.textContent = name;
      warning.textContent = bare ? `${say("Not Secure")} — ` : "";
      bar.toggleAttribute("gg-site", !!name);
    };
    gBrowser.addTabsProgressListener({
      onLocationChange: (browser, progress, _, uri) => {
        if (browser == gBrowser.selectedBrowser && progress.isTopLevel) show(uri);
      },
    });
    gBrowser.tabContainer.addEventListener("TabSelect", () => show());
    show();
  }
}
