// What has scrolled up under the bar, blurred, as in Safari.
//
// A picture of the page from a little above the bar to well below it is taken at an eighth of the size
// (it's blurred anyway), and moved as the page scrolls. A new one is only taken when the page has come near its end,
// or has come to rest. Where only a part of the page scrolls there's nothing above it to take a picture of: then
// what's just below the bar is mirrored up into it. The colour is what's really seen at the page's upper edge.
import { log } from "chrome://goldengate/content/log.sys.mjs";
import { sound } from "chrome://goldengate/content/parent.sys.mjs";

const SMALL = 1 / 8;
// How much of the page is in the picture: far ahead the way it's scrolling, a little the other way. (As much both ways
// made the page paint three times as much as went by.)
const AHEAD = 1400;
const BEHIND = 200;
const NEAR = 300; // how near its end a new one is taken
const BACK = 100; // the same at its other end
const EDGE = 48; // round the bar, for the blur to take from
const REST = 220; // ms
const OFTEN = 90; // ms, between pictures for the mirror
const LATE = 3000; // ms
const AGAIN = 1000; // ms: at rest, no new picture of the same place sooner than this
const BLUR = 1.7; // small pixels
const STEP = 12; // ms: what's this soft needn't follow a fast screen's every picture

export class Glass {
  constructor(window) {
    this.window = window;
    const doc = window.document;
    this.root = doc.documentElement;
    this.toolbox = doc.getElementById("navigator-toolbox");
    const make = (name, id) => {
      const it = doc.createElementNS("http://www.w3.org/1999/xhtml", name);
      if (id) it.id = id;
      return it;
    };
    this.under = make("div", "gg-under");
    this.sheet = make("canvas", "gg-sheet");
    this.under.append(this.sheet);
    this.toolbox.prepend(this.under);
    this.ink = this.sheet.getContext("2d", { willReadFrequently: true });
    // (The picture is blurred once, small, as it comes: far lighter than the graphics card doing it for the whole bar.)
    this.make = make;
    this.probe = make("canvas").getContext("2d", { willReadFrequently: true });
    this.high = this.toolbox.getBoundingClientRect().height;
    new window.ResizeObserver(() => {
      const high = this.toolbox.getBoundingClientRect().height;
      if (high != this.high) {
        this.high = high;
        this.place();
        this.paint();
      }
    }).observe(this.toolbox);
    window.gBrowser.tabContainer.addEventListener("TabSelect", () => this.ask());
    window.gBrowser.addTabsProgressListener({
      onLocationChange: (browser, progress, request, uri, flags) => {
        if (browser == window.gBrowser.selectedBrowser && progress.isTopLevel && !(flags & 1)) this.ask();
      },
    });
    this.ask();
  }

  // Another page has come in front.
  async ask() {
    const browser = this.window.gBrowser.selectedBrowser;
    this.drop();
    const turn = this.turn;
    let now = null;
    try {
      now = sound(await browser.browsingContext.currentWindowGlobal.getActor("GoldenGate").sendQuery("Where"));
    } catch (e) {
      // (Firefox's own pages have none.)
      if (/^https?$/.test(browser.currentURI?.scheme)) log("asking a page: " + e);
    }
    if (turn != this.turn) return;
    if (now) this.heard(browser, now);
    else if (!this.now) {
      this.toolbox.removeAttribute("gg-page");
      for (const it of [this.toolbox, this.root]) it.removeAttribute("gg-over");
    }
  }

  drop() {
    for (const timer of [this.resting, this.soon, this.later, this.following]) this.window.clearTimeout(timer);
    this.soon = null;
    this.following = null;
    this.picture = null;
    this.mirror = null;
    this.now = null;
    this.colour = null;
    this.failed = false;
    this.up = false;
    this.turn = (this.turn ?? 0) + 1;
  }

  heard(browser, now) {
    if (!now) return log("what a page told was not sound");
    if (browser != this.window.gBrowser.selectedBrowser) return;
    const { window } = this;
    const wide = this.now?.wide;
    if (now.scrolled && !now.inner && this.now && now.y == this.now.y && now.x == this.now.x && now.wide == wide) return;
    const inner = now.inner || (this.now?.inner && now.y == this.now.y);
    if (this.now && now.y != this.now.y) this.up = now.y < this.now.y;
    this.now = { ...now, inner };
    if (now.wide != wide) this.place();
    if (now.scrolled) {
      log(now.inner ? "a part of a page scrolls by itself" : "a page scrolls");
      this.follow();
    } else this.paint();
    if (!now.scrolled) {
      // A page often only gets its colours after a while.
      this.look();
      window.clearTimeout(this.later);
      this.later = window.setTimeout(() => {
        this.look();
        this.later = window.setTimeout(() => {
          this.look();
          this.later = window.setTimeout(() => this.look(), 3000);
        }, 1500);
      }, 400);
    } else if (this.mirrored()) {
      this.soon ??= window.setTimeout(() => {
        this.soon = null;
        this.look();
      }, OFTEN);
    } else {
      const p = this.picture;
      const above = p?.from > 0 ? now.y - this.tall() - p.from : Infinity;
      const below = p ? p.to - now.y : 0;
      if (now.y > 0 && (!p || p.wide != now.wide || p.x != now.x || above < (this.up ? NEAR : BACK) || below < (this.up ? BACK : NEAR))) this.take();
    }
    window.clearTimeout(this.resting);
    this.resting = window.setTimeout(() => {
      if (!this.now) return;
      const time = this.window.performance.now();
      if (this.mirrored() || !this.colour) this.look();
      else if (time - (this.looked ?? -1e9) > 4 * AGAIN) this.look();
      // (What only loads as you come to it is in the next one.)
      const p = this.picture;
      if (this.now.y > 0 && !this.mirrored() && !(p && time - p.time < AGAIN && Math.abs(p.y - this.now.y) < 80)) this.take();
    }, REST);
  }

  follow() {
    if (this.following) return;
    const due = STEP - (this.window.performance.now() - (this.painted ?? -1e9));
    if (due <= 0) return this.paint();
    this.following = this.window.setTimeout(() => {
      this.following = null;
      this.paint();
    }, due);
  }

  mirrored() {
    return this.now?.inner || (this.failed && this.now?.y > 0);
  }

  // The bar's height in the page's own measure.
  tall() {
    return this.high / (this.zoom || 1);
  }

  place() {
    if (!this.now) return;
    const at = this.window.gBrowser.selectedBrowser.getBoundingClientRect();
    const bar = this.toolbox.getBoundingClientRect();
    this.zoom = at.width / this.now.wide || 1;
    this.sheet.width = Math.max(1, Math.ceil((this.now.wide + 2 * EDGE) * SMALL));
    this.sheet.height = Math.max(1, Math.ceil((this.tall() + 2 * EDGE) * SMALL));
    const style = this.sheet.style;
    style.left = `${at.left - bar.left - EDGE * this.zoom}px`;
    style.width = `${(this.sheet.width / SMALL) * this.zoom}px`;
    style.top = `${-EDGE * this.zoom}px`;
    style.height = `${(this.sheet.height / SMALL) * this.zoom}px`;
  }

  async shot(x, y, wide, high, options) {
    const { window } = this;
    const page = window.gBrowser.selectedBrowser.browsingContext.currentWindowGlobal;
    let timer;
    const late = new Promise((_, no) => {
      timer = window.setTimeout(() => no(new Error("none within 3 seconds")), LATE);
    });
    try {
      return await Promise.race([page.drawSnapshot(new window.DOMRect(x, y, wide, high), SMALL, this.now.colour, options), late]);
    } finally {
      window.clearTimeout(timer);
    }
  }

  // What's seen just below the bar: for the colour, and for the mirror.
  async look() {
    if (!this.now || this.looking) return;
    const { turn, now } = this;
    this.looking = true;
    try {
      const strip = await this.shot(0, 0, now.wide, Math.ceil(this.tall() + EDGE), { drawView: true });
      if (turn == this.turn) {
        this.looked = this.window.performance.now();
        this.colour = this.most(strip);
        this.mirror = this.mirrored() ? this.soften(strip) : null;
        log(`a look at a page's upper edge: ${strip.width} x ${strip.height}`);
        this.paint(true);
        this.toolbox.setAttribute("gg-page", "");
      }
      strip.close();
    } catch (e) {
      log("looking at a page's upper edge: " + e);
    }
    this.looking = false;
  }

  soften(is) {
    const { width, height } = is;
    const ink = this.make("canvas").getContext("2d", { willReadFrequently: true });
    ink.canvas.width = width;
    ink.canvas.height = height;
    // (First a little bigger, so that the blur doesn't fade at the edges.)
    ink.filter = `blur(${BLUR}px) saturate(1.35)`;
    ink.drawImage(is, -3, -3, width + 6, height + 6);
    ink.drawImage(is, 0, 0);
    return ink.canvas;
  }

  // The colour there's most of along the upper edge.
  most(strip) {
    const { probe } = this;
    probe.canvas.width = strip.width;
    probe.canvas.height = 2;
    probe.drawImage(strip, 0, 0);
    const px = probe.getImageData(0, 0, strip.width, 2).data;
    const count = new Map();
    let best = 0;
    let of = 0;
    for (let i = 0; i < px.length; i += 4) {
      const key = ((px[i] >> 3) << 10) | ((px[i + 1] >> 3) << 5) | (px[i + 2] >> 3);
      const n = (count.get(key) ?? 0) + 1;
      count.set(key, n);
      if (n > best) {
        best = n;
        of = i;
      }
    }
    // (Nothing painted yet.)
    if (px[of + 3] < 128) return this.now.colour;
    return `rgb(${px[of]}, ${px[of + 1]}, ${px[of + 2]})`;
  }

  async take() {
    if (this.taking) {
      this.again = true;
      return;
    }
    const { now, turn } = this;
    const from = Math.max(0, Math.floor(now.y - this.tall() - (this.up ? AHEAD : BEHIND)));
    const to = Math.ceil(now.y + (this.up ? BEHIND : AHEAD));
    this.taking = true;
    try {
      const picture = await this.shot(now.x, from, now.wide, to - from);
      if (turn == this.turn) {
        this.picture = { is: this.soften(picture), from, to, wide: now.wide, x: now.x, y: now.y, time: this.window.performance.now() };
        this.paint();
        log("a picture of a page has come");
      }
      picture.close();
    } catch (e) {
      // (The page may have gone meanwhile. If not, the mirror does instead.)
      if (turn == this.turn) this.failed = true;
      log("a picture of a page: " + e);
    }
    this.taking = false;
    if (this.again) {
      this.again = false;
      if (this.now && !this.mirrored()) this.take();
    }
  }

  paint(surely) {
    if (!this.now) return;
    this.painted = this.window.performance.now();
    const { ink, sheet, now } = this;
    const colour = this.colour;
    if (!colour) return;
    ink.fillStyle = colour;
    ink.fillRect(0, 0, sheet.width, sheet.height);
    const side = EDGE * SMALL;
    // (The outermost columns go on past the window's sides, so that the blur doesn't fade there.)
    const put = (is, y) => {
      const { width, height } = is;
      ink.drawImage(is, 0, 0, 1, height, 0, y, side + 1, height);
      ink.drawImage(is, width - 1, 0, 1, height, side + width - 1, y, side + 2, height);
      ink.drawImage(is, side, y);
    };
    if (this.mirrored()) {
      if (this.mirror) {
        const low = (EDGE + this.tall()) * SMALL;
        put(this.mirror, low);
        ink.save();
        ink.translate(0, low);
        ink.scale(1, -1);
        put(this.mirror, 0);
        ink.restore();
      }
    } else if (this.picture && now.y > 0) put(this.picture.is, (this.picture.from - (now.y - this.tall() - EDGE)) * SMALL);
    this.weigh(surely);
  }

  // Dark writing over a light page and light over a dark one.
  weigh(surely) {
    const time = this.window.performance.now();
    if (!surely && time - (this.weighed ?? -1e9) < 120) return;
    this.weighed = time;
    const top = Math.floor(EDGE * SMALL);
    const px = this.ink.getImageData(0, top, this.sheet.width, Math.max(1, this.sheet.height - 2 * top)).data;
    let sum = 0;
    let n = 0;
    for (let i = 0; i < px.length; i += 16) {
      sum += px[i] * 0.299 + px[i + 1] * 0.587 + px[i + 2] * 0.114;
      n++;
    }
    const light = sum / n / 255;
    const was = this.toolbox.getAttribute("gg-over");
    const is = light > 0.65 ? "light" : light < 0.5 ? "dark" : was || "dark";
    // (The window's root has it for the line between the bar and the page.)
    if (is != was) for (const it of [this.toolbox, this.root]) it.setAttribute("gg-over", is);
  }
}
