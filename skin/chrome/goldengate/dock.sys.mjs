// Right-click menus, drawn by the dock like every other program's (its firefox.rs is the other end).
//
// Firefox's own menu opens as always, but out of sight, and it does what's chosen itself. The dock is told what's on it and
// says which row was chosen. Without the dock, or if it isn't there within a moment, Firefox's own shows.
//
// The dock has a menu bar at the top of the screen, as a Mac does. Firefox's own menus (File, Edit, View...) are told to it
// too, and open the same way.
//
// They talk within this computer only (127.0.0.1). Where, and the word that has to be said first, is in a file of the
// dock's that only programs of your own account can read. Nothing of it is ever written down.
import { log } from "chrome://goldengate/content/log.sys.mjs";
import { ShortcutUtils } from "resource://gre/modules/ShortcutUtils.sys.mjs";

const WAITS = 400; // ms: this long the dock has to show its menu
const LONGER = 1500; // ...one from the menu bar, which nothing else could show
const TRIES = 3000; // ms between two looks for the dock
const PICTURE = 32; // pixels
const HTML = "http://www.w3.org/1999/xhtml";
const ROWS = ["aboutName", "menu_preferences"]; // that the dock may ask for by name: they're in the app's own menu on a Mac

// ---- The line to the dock: one for the whole of Firefox ----

const decoder = new TextDecoder();

const line = {
  ready: false,
  tried: -TRIES,
  docks: new Set(), // one in each window
  menus: new Map(), // by number
  pictures: new Set(), // those it has
  next: 1,

  async look() {
    const now = ChromeUtils.now();
    if (this.ready || this.opening || now - this.tried < TRIES) return;
    this.tried = now;
    this.opening = true;
    try {
      const file = Services.dirsvc.get("LocalAppData", Ci.nsIFile);
      file.append("glass-lab");
      file.append("firefox.txt");
      const [port, word] = (await IOUtils.readUTF8(file.path)).trim().split(" ");
      if (Number(port) > 0 && word) this.open(Number(port), word);
    } catch (e) {
      // (No dock here.)
    }
    this.opening = false;
  },

  open(port, word) {
    const sockets = Cc["@mozilla.org/network/socket-transport-service;1"].getService(Ci.nsISocketTransportService);
    const socket = sockets.createTransport([], "127.0.0.1", port, null, null);
    socket.connectionFlags |= Ci.nsISocketTransport.DISABLE_IPV6;
    socket.setTimeout(Ci.nsISocketTransport.TIMEOUT_CONNECT, 2);
    this.socket = socket;
    // (Room without end: writing never waits.)
    this.out = socket.openOutputStream(0, 0, 0xffffffff);
    this.in = socket.openInputStream(0, 0, 0);
    this.reader = Cc["@mozilla.org/scriptableinputstream;1"].createInstance(Ci.nsIScriptableInputStream);
    this.reader.init(this.in);
    this.heard = "";
    socket.setEventSink(
      {
        onTransportStatus: (_, status) => {
          if (status != Ci.nsISocketTransport.STATUS_CONNECTED_TO || this.socket != socket) return;
          this.ready = true;
          log("the dock draws the menus");
          for (const dock of this.docks) dock.titles(true);
        },
      },
      Services.tm.mainThread
    );
    this.write(word + "\n");
    this.listen(socket);
  },

  listen(socket) {
    this.in.asyncWait(
      {
        onInputStreamReady: () => {
          if (this.socket != socket) return;
          let said;
          try {
            const n = this.in.available();
            if (!n) throw new Error("the end");
            said = this.reader.read(n);
          } catch (e) {
            return this.gone();
          }
          const lines = (this.heard + said).split("\n");
          this.heard = lines.pop();
          for (const one of lines) {
            try {
              // (It comes in as bytes.)
              this.hear(JSON.parse(decoder.decode(Uint8Array.from(one, c => c.charCodeAt(0)))));
            } catch (e) {
              log("the dock said something odd: " + e);
            }
          }
          this.listen(socket);
        },
      },
      0,
      0,
      Services.tm.mainThread
    );
  },

  gone() {
    this.ready = false;
    this.pictures.clear();
    for (const part of [this.in, this.out]) {
      try {
        part.close();
      } catch (e) {}
    }
    this.socket = null;
    for (const menu of [...this.menus.values()]) menu.native();
  },

  write(text) {
    try {
      this.out.write(text, text.length);
    } catch (e) {
      this.gone();
    }
  },

  // (Plain letters only: the rest as \u....)
  say(what) {
    this.write(JSON.stringify(what).replace(/[\u007f-\uffff]/g, c => "\\u" + c.charCodeAt(0).toString(16).padStart(4, "0")) + "\n");
  },

  hear(said) {
    if ("open" in said || "go" in said) {
      const dock = [...this.docks].find(dock => dock.number == said.window);
      return "open" in said ? dock?.open(said.open) : dock?.go(said.go);
    }
    const menu = this.menus.get(said.up ?? said.do ?? said.shut ?? said.back);
    if (!menu) return;
    if ("up" in said) menu.up = true;
    else if ("do" in said) menu.do(said.row, said.t);
    else if ("shut" in said) menu.popup.hidePopup();
    else menu.native();
  },
};

const clean = text => (text || "").toWellFormed().replace(/[\u0000-\u001f\u007f-\u009f\u200e\u200f\u2066-\u2069]/g, "").trim().slice(0, 300).toWellFormed().replaceAll("...", "…");

// ---- One menu that's open ----

class Open {
  // (`bar`: the name of the menu on the menu bar that the dock asked for.)
  constructor(dock, popup, over, here, bar) {
    Object.assign(this, { dock, popup, over, here, bar, id: line.next++, items: [], up: false });
    this.root = over?.root ?? this;
    this.window = dock.window;
    line.menus.set(this.id, this);
    popup.setAttribute("gg-away", "");
    // (On a Mac a click beside a menu only closes it.)
    if (!over && !popup.hasAttribute("consumeoutsideclicks")) {
      popup.setAttribute("consumeoutsideclicks", "true");
      this.consumes = true;
    }
    this.told();
  }

  async told() {
    const { popup, window } = this;
    try {
      // The words, if Firefox is still looking them up.
      await Promise.race([window.document.l10n?.translateFragment(popup), new Promise(done => window.setTimeout(done, 40))]);
      if (!line.menus.has(this.id)) return;
      if (this.rows() === null) return this.native();
      await Promise.race([this.pictures(), new Promise(done => window.setTimeout(done, 40))]);
      if (!line.menus.has(this.id)) return;
      const rows = this.rows();
      if (!rows?.some(row => !row.line)) return this.native();
      this.last = JSON.stringify(rows);
      // The dock knows where the right button was let go of; for one that a key or a button opened, it's where Firefox has it.
      let at;
      if (this.here) {
        for (let i = 0; popup.state == "showing" && i < 12; i++) await new Promise(done => window.setTimeout(done, 5));
        const { left, top } = popup.getOuterScreenRect();
        at = [left * window.devicePixelRatio, top * window.devicePixelRatio];
      }
      if (!line.menus.has(this.id)) return;
      line.say({ menu: this.id, at, bar: this.bar, rows });
    } catch (e) {
      log("a menu for the dock: " + e);
      return this.native();
    }
    // Some rows are found out while it's open (spelling, passwords, extensions).
    this.watch = new window.MutationObserver(() => {
      this.later ??= window.setTimeout(() => {
        this.later = null;
        this.again();
      }, 16);
    });
    this.watch.observe(popup, { subtree: true, childList: true, attributes: true, attributeFilter: ["label", "aria-label", "hidden", "disabled", "checked", "image", "collapsed"] });
    window.setTimeout(() => {
      if (!this.up && line.menus.has(this.id)) {
        log("the dock was too late for a menu");
        this.native();
      }
    }, this.root.bar ? LONGER : WAITS);
  }

  async again() {
    if (!line.menus.has(this.id)) return;
    await Promise.race([this.pictures(), new Promise(done => this.window.setTimeout(done, 200))]);
    const rows = line.menus.has(this.id) && this.rows();
    const now = rows && JSON.stringify(rows);
    if (!now || now == this.last) return;
    this.last = now;
    line.say({ rows_of: this.id, rows });
  }

  // What's on it, as it's to be seen. (Null: there's something on it that isn't a row.)
  rows() {
    const { window } = this;
    const items = [];
    const rows = [];
    const add = parent => {
      for (const item of parent.children) {
        const style = window.getComputedStyle(item);
        if (item.hidden || item.collapsed || style.display == "none" || style.visibility == "collapse") continue;
        if (item.localName == "menuseparator") {
          items.push(item);
          rows.push({ line: true });
        } else if (item.localName == "menugroup") {
          if (add(item) === null) return null;
        } else if (["menuitem", "menu", "menucaption"].includes(item.localName)) {
          const t = clean(item.getAttribute("label") || item.getAttribute("aria-label"));
          if (!t) continue;
          const row = { t };
          const key = item.getAttribute("acceltext") || this.key(item);
          if (key) row.k = clean(key);
          if (item.hasAttribute("disabled") && item.getAttribute("disabled") != "false") row.off = true;
          if (item.localName == "menucaption") row.off = true;
          if (["checkbox", "radio"].includes(item.getAttribute("type")) && item.hasAttribute("checked") && item.getAttribute("checked") != "false") row.tick = true;
          if (item.localName == "menu") row.sub = true;
          const pic = this.picture(item);
          if (pic && line.pictures.has(pic)) row.pic = pic;
          items.push(item);
          rows.push(row);
        } else if (item.localName != "template") {
          return null;
        }
      }
    };
    if (add(this.popup) === null || rows.length > 100) return null;
    this.items = items.map((item, i) => ({ item, t: rows[i].t }));
    return rows;
  }

  key(item) {
    const key = item.getAttribute("key");
    const its = key && this.window.document.getElementById(key);
    try {
      return its ? ShortcutUtils.prettifyShortcut(its) : "";
    } catch (e) {
      return "";
    }
  }

  // The picture a row has of its own: an extension's, or a website's. (Firefox's signs aren't wanted: the dock has its own.)
  picture(item) {
    let url = item.getAttribute("image") || "";
    if (!url && item.classList.contains("menuitem-with-favicon")) url = /url\("([^"]+)"\)/.exec(this.window.getComputedStyle(item).getPropertyValue("--menuitem-icon"))?.[1] ?? "";
    return /^(moz-extension|page-icon|cached-favicon|data|blob|moz-anno):/.test(url) && url.length < 20000 ? line.name(url) : "";
  }

  async pictures() {
    const { window } = this;
    const wanted = new Map();
    for (const { item } of this.items) {
      const name = this.picture(item);
      if (name && !line.pictures.has(name)) wanted.set(name, line.urls.get(name));
    }
    await Promise.all(
      [...wanted].map(async ([name, url]) => {
        try {
          const image = new window.Image();
          image.src = url;
          await image.decode();
          const canvas = window.document.createElementNS(HTML, "canvas");
          canvas.width = canvas.height = PICTURE;
          const drawing = canvas.getContext("2d", { willReadFrequently: true });
          const k = PICTURE / Math.max(image.naturalWidth || PICTURE, image.naturalHeight || PICTURE);
          const [w, h] = [(image.naturalWidth || PICTURE) * k, (image.naturalHeight || PICTURE) * k];
          drawing.imageSmoothingQuality = "high";
          drawing.drawImage(image, (PICTURE - w) / 2, (PICTURE - h) / 2, w, h);
          const { data } = drawing.getImageData(0, 0, PICTURE, PICTURE);
          line.say({ pic: name, n: PICTURE, rgba: window.btoa(String.fromCharCode(...data)) });
          line.pictures.add(name);
        } catch (e) {
          // (Then without.)
        }
      })
    );
  }

  // The dock: this row was chosen (or its submenu is wanted).
  async do(row, text) {
    const { popup, window } = this;
    const found = this.items[row]?.t == text ? this.items[row] : this.items.find(item => item.t == text);
    try {
      for (let i = 0; popup.state == "showing" && i < 20; i++) await new Promise(done => window.setTimeout(done, 5));
      if (!found?.item.isConnected || popup.state != "open") throw new Error("it isn't there");
      if (found.item.localName == "menu") {
        const its = found.item.menupopup;
        if (its?.state == "open") its.hidePopup();
        found.item.openMenu(true);
        return;
      }
      this.root.popup.activateItem(found.item);
      // (A few stay open after that; a Mac's never do.)
      window.setTimeout(() => {
        if (line.menus.has(this.root.id)) this.root.popup.hidePopup();
      }, 120);
    } catch (e) {
      log("the dock's row: " + e);
      if (line.menus.has(this.id)) line.say({ no: this.id });
    }
  }

  // Firefox's own after all, and those over it. (One from the menu bar just closes: it was asked for at the top of the
  // screen, not here.)
  native() {
    const { root } = this;
    if (root.bar) return void (root.popup.state == "closed" ? root.end() : root.popup.hidePopup());
    for (const menu of [...line.menus.values()].filter(menu => menu.root == root)) {
      menu.end();
      if (["showing", "open"].includes(menu.popup.state)) this.dock.menus?.showing(menu.popup);
    }
  }

  end() {
    const { popup } = this;
    if (!line.menus.delete(this.id)) return;
    this.watch?.disconnect();
    this.window.clearTimeout(this.later);
    popup.removeAttribute("gg-away");
    if (this.consumes) popup.removeAttribute("consumeoutsideclicks");
    if (this.bar) this.dock.leave();
    if (line.ready) line.say({ gone: this.id });
  }
}

// (Long addresses of pictures get short names.)
line.urls = new Map();
line.names = new Map();
line.name = function (url) {
  let name = this.names.get(url);
  if (!name) {
    if (this.names.size > 500) {
      this.names.clear();
      this.urls.clear();
    }
    name = "p" + this.next++;
    this.names.set(url, name);
    this.urls.set(name, url);
  }
  return name;
};

// ---- In each window ----

export class Dock {
  // (`menus`: what gives Firefox's own their glass and icons, for when it comes to that.)
  constructor(window, menus) {
    this.window = window;
    this.menus = menus;
    if (menus) menus.dock = this;
    // (Last of all who listen: what's on the menu is settled then.)
    window.document.addEventListener("popupshowing", event => this.showing(event), { mozSystemGroup: true });
    window.document.addEventListener("popuphidden", event => this.of(event.composedTarget ?? event.target)?.end(), { mozSystemGroup: true });
    window.addEventListener("activate", () => {
      line.look();
      this.titles();
    });
    window.addEventListener("unload", () => {
      line.docks.delete(this);
      if (line.ready && this.last) line.say({ window: this.number, titles: [] });
    }, { once: true });
    line.docks.add(this);
    line.look();
    this.titles();
  }

  // What Windows calls this window.
  get number() {
    return (this.its ||= this.window.docShell.treeOwner.QueryInterface(Ci.nsIBaseWindow).nativeHandle);
  }

  // The names on the menu bar, for the dock's.
  titles(again) {
    if (!line.ready) return;
    try {
      const titles = [];
      for (const menu of this.window.document.getElementById("main-menubar").children) {
        const t = clean(menu.getAttribute("label"));
        if (menu.localName == "menu" && !menu.hidden && menu.id && t) titles.push({ id: menu.id, t });
      }
      const now = JSON.stringify(titles);
      if (!again && now == this.last) return;
      this.last = now;
      line.say({ window: this.number, titles });
    } catch (e) {
      log("the menu bar for the dock: " + e);
    }
  }

  // The dock: this menu of the menu bar is wanted.
  open(id) {
    const { document } = this.window;
    const menu = document.getElementById(id);
    if (menu?.parentNode?.id != "main-menubar" || menu.menupopup?.state != "closed") return;
    // (Firefox would show its menu bar for it.)
    this.window.clearTimeout(this.leaves);
    document.getElementById("toolbar-menubar").setAttribute("gg-away", "");
    this.wanted = menu;
    try {
      menu.openMenu(true);
    } finally {
      this.wanted = null;
      if (menu.menupopup.state == "closed") this.leave();
    }
  }

  leave() {
    this.leaves = this.window.setTimeout(() => this.window.document.getElementById("toolbar-menubar").removeAttribute("gg-away"), 200);
  }

  // The dock: do this row of the menu bar.
  go(id) {
    if (ROWS.includes(id)) this.window.document.getElementById(id)?.doCommand();
  }

  of(popup) {
    for (const menu of line.menus.values()) if (menu.popup == popup) return menu;
    return null;
  }

  // Only right-click menus, and what opens from them: not what drops down from a button, a field or the menu bar.
  takes(popup) {
    if (popup.localName != "menupopup" || !line.ready) return false;
    const row = popup.parentNode;
    if (row && row == this.wanted) return true;
    return row?.localName == "menu" ? !!this.of(row.closest("menupopup")) : !["menulist", "toolbarbutton", "button", "toolbaritem"].includes(row?.localName);
  }

  showing(event) {
    const popup = event.composedTarget ?? event.target;
    if (popup.localName != "menupopup" || event.defaultPrevented) return;
    if (!line.ready) return void line.look();
    try {
      this.of(popup)?.end();
      if (!this.takes(popup)) return;
      const row = popup.parentNode;
      const by_key = (event.inputSource ?? event.mozInputSource) == this.window.MouseEvent.MOZ_SOURCE_KEYBOARD;
      const bar = row && row == this.wanted ? row.id : undefined;
      new Open(this, popup, row?.localName == "menu" && !bar ? this.of(row.closest("menupopup")) : null, !bar && (by_key || !!popup.anchorNode), bar);
    } catch (e) {
      log("a menu for the dock: " + e);
      popup.removeAttribute("gg-away");
    }
  }
}
