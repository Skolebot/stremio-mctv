// Tab overview: the page draws back into its place among all the others, and the one you choose comes forward.
import { log } from "chrome://goldengate/content/log.sys.mjs";
import { say } from "chrome://goldengate/content/words.sys.mjs";

const HTML = "http://www.w3.org/1999/xhtml";
const GAP = 30;
const SIDE = 44;
const TOP = 30;
const TITLE = 38; // under each picture
const LEAST = 230; // no picture is narrower than this: then you scroll
const MOST = 0.56; // of the page's width, for only one or two
const ROUND = 14;
const AT_ONCE = 3; // pictures taken side by side
const IN = 460; // ms
const OUT = 380;
// Quick off the mark and softly to rest, with next to no overshoot.
const EASE = "linear(0, 0.1 5%, 0.36 13%, 0.66 23%, 0.87 34%, 0.97 45%, 1.004 56%, 1.007 68%, 1.002 84%, 1)";

export class Overview {
  constructor(window) {
    this.window = window;
    const doc = (this.doc = window.document);
    this.box = doc.getElementById("tabbrowser-tabbox");
    this.panels = doc.getElementById("tabbrowser-tabpanels");
    this.tiles = [];
    this.keys = event => this.key(event);
    this.changed = event => this.tabs(event);
  }

  make(name, attributes, ...children) {
    const it = this.doc.createElementNS(HTML, name);
    for (const [key, value] of Object.entries(attributes ?? {})) it.setAttribute(key, value);
    it.append(...children);
    return it;
  }

  toggle() {
    if (this.busy) return;
    if (this.open) this.leave(this.window.gBrowser.selectedTab);
    else this.enter().catch(e => this.fail(e));
  }

  // (Whatever goes wrong: back to the page.)
  fail(e) {
    log("tab overview: " + e);
    this.clear();
  }

  calm() {
    return this.window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  }

  // ---- In ----

  async enter() {
    const { window, doc } = this;
    const { gBrowser } = window;
    if (gBrowser.tabContainer.hasAttribute("movingtab") || doc.fullscreenElement || doc.documentElement.hasAttribute("inDOMFullscreen")) return;
    this.busy = this.open = true;
    this.back = this.make("div", { id: "gg-overview-back" });
    this.front = this.make("div", { id: "gg-overview", role: "listbox", "aria-label": say("Tab Overview"), tabindex: "-1" });
    this.inner = this.make("div", { class: "gg-inner" });
    this.front.append(this.inner);
    this.box.prepend(this.back);
    this.box.append(this.front);
    this.find();
    this.tiles = gBrowser.openTabs.filter(tab => !tab.hidden && !tab.closing).map(tab => this.tile(tab));
    this.inner.append(...this.tiles.map(tile => tile.at));
    this.lit = this.tiles.find(tile => tile.tab == gBrowser.selectedTab) ?? this.tiles[0];
    this.front.addEventListener("mousedown", event => event.target.closest(".gg-tile") || (event.button == 0 && this.leave(gBrowser.selectedTab)));
    window.addEventListener("keydown", this.keys, true);
    for (const what of ["TabOpen", "TabClose", "TabSelect", "TabAttrModified"]) gBrowser.tabContainer.addEventListener(what, this.changed);
    this.sized = new window.ResizeObserver(() => this.open && this.layout());
    this.layout(true);
    this.sized.observe(this.back);
    this.lit?.at.scrollIntoView({ block: "nearest" });
    doc.documentElement.setAttribute("gg-overview", "in");
    this.search.focus({ preventScroll: true });
    // The page itself goes to its place; its picture takes over there.
    const there = this.shoot();
    const mine = this.tiles.find(tile => tile.tab == gBrowser.selectedTab);
    mine?.at.setAttribute("here", "");
    if (mine) await this.zoom(mine, false);
    await Promise.race([there, new Promise(done => window.setTimeout(done, 2500))]);
    if (!this.open || this.leaving) return;
    doc.documentElement.setAttribute("gg-overview", "open");
    this.move?.cancel();
    this.busy = false;
    log("the tab overview works");
  }

  // The live page from all of its room to a tile's, or the other way.
  zoom(tile, away) {
    const all = this.back.getBoundingClientRect();
    const at = tile.shot.getBoundingClientRect();
    const k = at.width / all.width;
    const small = { transform: `translate(${at.left - all.left}px, ${at.top - all.top}px) scale(${k})`, clipPath: `inset(0px round ${ROUND / k}px)` };
    const big = { transform: "translate(0px, 0px) scale(1)", clipPath: "inset(0px round 0px)" };
    this.move?.cancel();
    this.move = this.panels.animate(away ? [small, big] : [big, small], { duration: this.calm() ? 1 : away ? OUT : IN, easing: EASE, fill: "both" });
    return this.move.finished.catch(() => {});
  }

  // Pictures of them all, the one in front first.
  async shoot() {
    const { selectedTab } = this.window.gBrowser;
    const list = [...this.tiles].sort((a, b) => (b.tab == selectedTab) - (a.tab == selectedTab));
    const first = this.picture(list.shift());
    const work = async () => {
      while (list.length && this.open) await this.picture(list.shift());
    };
    first.then(() => Promise.all(Array.from({ length: AT_ONCE }, work)));
    return first;
  }

  async picture(tile) {
    if (!tile?.tab.linkedPanel) return; // (it's asleep: its icon does)
    try {
      const { window } = this;
      const page = tile.tab.linkedBrowser.browsingContext?.currentWindowGlobal;
      if (!page) return;
      const scale = Math.min(1, this.wide / this.back.getBoundingClientRect().width) * window.devicePixelRatio;
      const late = new Promise(done => window.setTimeout(done, 2000));
      const is = await Promise.race([page.drawSnapshot(null, Math.max(0.12, scale), "white"), late]);
      if (!is || !this.open) return is?.close();
      const canvas = this.make("canvas", { class: "gg-picture" });
      canvas.width = is.width;
      canvas.height = is.height;
      canvas.getContext("bitmaprenderer").transferFromImageBitmap(is);
      tile.shot.querySelector(".gg-picture")?.remove();
      tile.shot.prepend(canvas);
      tile.at.setAttribute("seen", "");
    } catch (e) {
      log("a tab's picture: " + e);
    }
  }

  // ---- The tiles ----

  tile(tab) {
    const { gBrowser } = this.window;
    const tile = { tab };
    tile.icon = this.make("img", { class: "gg-icon", alt: "" });
    tile.big = this.make("img", { class: "gg-big", alt: "" });
    tile.name = this.make("span", {});
    tile.x = this.make("button", { class: "gg-x", title: say("Close Tab"), tabindex: "-1" });
    tile.shot = this.make("div", { class: "gg-shot" }, tile.big, tile.x);
    tile.at = this.make("div", { class: "gg-tile", role: "option" }, tile.shot, this.make("div", { class: "gg-title" }, tile.icon, tile.name));
    this.names(tile);
    tile.at.addEventListener("click", event => {
      if (event.button) return;
      if (event.target == tile.x) gBrowser.removeTab(tab, { animate: false });
      else this.leave(tab);
    });
    tile.at.addEventListener("auxclick", event => event.button == 1 && gBrowser.removeTab(tab, { animate: false }));
    return tile;
  }

  names(tile) {
    const { tab } = tile;
    const icon = this.window.gBrowser.getIcon(tab) || "chrome://global/skin/icons/defaultFavicon.svg";
    if (tile.icon.getAttribute("src") != icon) for (const one of [tile.icon, tile.big]) one.setAttribute("src", icon);
    tile.name.textContent = tab.label;
    tile.at.setAttribute("aria-label", tab.label);
    const colour = tab.group?.color;
    if (colour) tile.at.setAttribute("group", colour);
    else tile.at.removeAttribute("group");
  }

  shown() {
    const word = this.search?.value.trim().toLowerCase();
    if (!word) return this.tiles;
    return this.tiles.filter(({ tab }) => `${tab.label} ${tab.linkedBrowser.currentURI?.spec ?? ""}`.toLowerCase().includes(word));
  }

  // As big as they can be with all of them to be seen.
  layout(afresh) {
    const { width, height } = this.back.getBoundingClientRect();
    if (!width || !height) return;
    const shown = this.shown();
    const n = Math.max(1, shown.length);
    const ratio = height / width;
    let best = { w: 0, cols: 1 };
    for (let cols = 1; cols <= Math.min(n, 9); cols++) {
      const rows = Math.ceil(n / cols);
      const across = (width - 2 * SIDE - (cols - 1) * GAP) / cols;
      const down = ((height - 2 * TOP - (rows - 1) * GAP) / rows - TITLE) / ratio;
      const w = Math.min(across, down, MOST * width);
      if (w > best.w) best = { w, cols };
    }
    if (best.w < LEAST) {
      const cols = Math.max(1, Math.floor((width - 2 * SIDE + GAP) / (LEAST + GAP)));
      best = { cols, w: (width - 2 * SIDE - (cols - 1) * GAP) / cols };
    }
    const w = Math.floor(best.w);
    const h = Math.round(w * ratio);
    const rows = Math.ceil(n / best.cols);
    const all = rows * (h + TITLE) + (rows - 1) * GAP;
    const top = Math.max(TOP, (height - all) / 2);
    this.wide = w;
    this.cols = best.cols;
    this.inner.style.height = `${Math.max(height, all + 2 * TOP)}px`;
    this.inner.toggleAttribute("still", !!afresh);
    shown.forEach((tile, i) => {
      const row = Math.floor(i / best.cols);
      const inRow = Math.min(best.cols, n - row * best.cols);
      // (The last row, if it isn't full, begins where the others do; one row alone is in the middle.)
      const count = rows == 1 ? inRow : best.cols;
      const left = (width - count * w - (count - 1) * GAP) / 2;
      const x = Math.round(left + (i % best.cols) * (w + GAP));
      const y = Math.round(top + row * (h + TITLE + GAP));
      Object.assign(tile.at.style, { width: `${w}px`, translate: `${x}px ${y}px` });
      tile.shot.style.height = `${h}px`;
      tile.at.style.setProperty("--late", `${Math.min(i, 14) * 12}ms`);
    });
    for (const tile of this.tiles) tile.at.toggleAttribute("gone", !shown.includes(tile));
    if (!shown.includes(this.lit)) this.lit = shown[0];
    this.light();
    this.none?.remove();
    if (!shown.length && this.tiles.length) this.inner.append((this.none = this.make("div", { class: "gg-none" }, say("Nothing Found"))));
  }

  light() {
    for (const tile of this.tiles) {
      tile.at.toggleAttribute("lit", tile == this.lit && !!this.moved);
      tile.at.setAttribute("aria-selected", tile == this.lit);
    }
  }

  // ---- The field: in the place of the address ----

  find() {
    this.search = this.make("input", { id: "gg-find", type: "text", placeholder: say("Search Tabs"), spellcheck: "false" });
    this.search.addEventListener("input", () => {
      this.moved = !!this.search.value;
      this.layout();
    });
    this.doc.getElementById("urlbar-container").append(this.search);
  }

  key(event) {
    const { gBrowser } = this.window;
    if (event.ctrlKey || event.altKey || event.metaKey) return;
    const shown = this.shown();
    const i = shown.indexOf(this.lit);
    const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -this.cols, ArrowDown: this.cols }[event.key];
    if (event.key == "Escape") {
      if (this.search.value) {
        this.search.value = "";
        this.layout();
      } else this.leave(gBrowser.selectedTab);
    } else if (event.key == "Enter") {
      if (this.lit) this.leave(this.lit.tab);
    } else if (step && !(this.search.value && Math.abs(step) == 1 && this.search.selectionStart != this.search.value.length)) {
      const to = shown[i + step];
      if (to) {
        this.lit = to;
        this.moved = true;
        this.light();
        to.at.scrollIntoView({ block: "nearest", behavior: "smooth" });
      }
    } else return;
    event.preventDefault();
    event.stopPropagation();
  }

  // Tabs come and go meanwhile.
  tabs(event) {
    if (!this.open || this.leaving) return;
    const { gBrowser } = this.window;
    const tab = event.target;
    if (event.type == "TabOpen") {
      // (A new one in front: that's what's wanted now.)
      this.window.setTimeout(() => {
        if (!this.open || this.leaving) return;
        if (gBrowser.selectedTab == tab) return this.clear();
        const tile = this.tile(tab);
        this.tiles.push(tile);
        this.inner.append(tile.at);
        this.layout();
      }, 0);
    } else if (event.type == "TabClose") {
      const tile = this.tiles.find(one => one.tab == tab);
      if (!tile) return;
      this.tiles = this.tiles.filter(one => one != tile);
      tile.at.setAttribute("gone", "");
      this.window.setTimeout(() => tile.at.remove(), 260);
      if (!this.tiles.length) return this.clear();
      this.layout();
    } else if (event.type == "TabSelect") {
      if (!this.tiles.some(tile => tile.tab == tab)) this.window.setTimeout(() => this.open && !this.leaving && this.clear(), 0);
    } else {
      const tile = this.tiles.find(one => one.tab == tab);
      if (tile) this.names(tile);
    }
  }

  // ---- Out ----

  async leave(tab) {
    if (!this.open || this.leaving) return;
    this.leaving = true;
    const { window, doc } = this;
    const { gBrowser } = window;
    try {
      const tile = this.tiles.find(one => one.tab == tab);
      if (gBrowser.selectedTab != tab) {
        // Its page has to be there before it comes forward. (Not for long: a sleeping one has to load.)
        const there = new Promise(done => window.addEventListener("TabSwitchDone", done, { once: true, capture: true }));
        gBrowser.selectedTab = tab;
        await Promise.race([there, new Promise(done => window.setTimeout(done, 140))]);
      }
      tab.linkedBrowser.focus();
      if (tile && !tile.at.hasAttribute("gone")) {
        tile.at.setAttribute("chosen", "");
        const coming = this.zoom(tile, true);
        doc.documentElement.setAttribute("gg-overview", "out");
        await coming;
      }
    } catch (e) {
      log("leaving the tab overview: " + e);
    }
    this.clear();
  }

  clear() {
    const { window, doc } = this;
    doc.documentElement.removeAttribute("gg-overview");
    this.move?.cancel();
    this.sized?.disconnect();
    window.removeEventListener("keydown", this.keys, true);
    for (const what of ["TabOpen", "TabClose", "TabSelect", "TabAttrModified"]) window.gBrowser.tabContainer.removeEventListener(what, this.changed);
    for (const one of [this.back, this.front, this.search]) one?.remove();
    this.tiles = [];
    this.back = this.front = this.search = this.none = this.lit = this.move = null;
    this.open = this.busy = this.leaving = this.moved = false;
    // (The blur under the bar measures the page, which was small meanwhile.)
    window.goldenGate?.ask?.();
  }
}
