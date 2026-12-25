// Menus and what drops down from the bar: sheets of glass over the page, with the desktop's icons before their rows.
//
// Each of them is a window of its own, so it can't blur what's under it by itself. A small picture of the page is taken as
// it opens and laid behind it, blurred, where the page really is.
import { iconFor } from "chrome://goldengate/content/icons.sys.mjs";
import { log } from "chrome://goldengate/content/log.sys.mjs";

const HTML = "http://www.w3.org/1999/xhtml";
const SMALL = 1 / 8;
const ROUND = 16; // small pixels of what's at the page's edge, all round it
const FRESH = 1200; // ms

export class Menus {
  constructor(window) {
    this.window = window;
    const doc = window.document;
    this.small = doc.createElementNS(HTML, "canvas").getContext("2d", { willReadFrequently: true });
    // (What the dock draws needs nothing of this, see dock.sys.mjs.)
    window.addEventListener("popupshowing", event => this.dock?.takes(event.target) || this.showing(event.target), true);
    window.addEventListener("popupshown", event => event.target.hasAttribute?.("gg-away") || this.lay(event.target), true);
    // Its picture goes with it.
    window.addEventListener("popuphidden", event => {
      event.target.style?.removeProperty("--gg-behind");
      window.clearTimeout(this.over);
      this.over = window.setTimeout(() => (this.got = null), FRESH);
    }, true);
  }

  showing(popup) {
    const { localName } = popup;
    if (localName != "menupopup" && localName != "panel") return;
    try {
      if (localName == "menupopup") {
        const icons = () => this.rows(popup, "menuitem, menu");
        icons();
        // (Some get their rows, or the words on them, only while they open.)
        const watch = new this.window.MutationObserver(icons);
        watch.observe(popup, { subtree: true, childList: true, attributeFilter: ["label", "aria-label"] });
        popup.addEventListener("popuphidden", function gone(event) {
          if (event.target != popup) return;
          popup.removeEventListener("popuphidden", gone);
          watch.disconnect();
        });
      } else this.window.setTimeout(() => this.rows(popup, "toolbarbutton.subviewbutton"), 0);
    } catch (e) {
      log("a menu's icons: " + e);
    }
    this.lay(popup);
  }

  // The icons. (What has a picture of its own keeps it.)
  rows(popup, which) {
    if (popup.id == "context-navigation" || popup.closest("#PlacesToolbar, #history-menu, #bookmarksMenu")) return;
    const rows = [...popup.querySelectorAll(which)].filter(row => row.closest("menupopup, panel") == popup);
    let some = false;
    for (const row of rows) {
      if (row.parentNode.id == "context-navigation" && row.getAttribute("aria-label") && row.getAttribute("label") != row.getAttribute("aria-label")) row.setAttribute("label", row.getAttribute("aria-label"));
      const own = row.parentNode.id != "context-navigation" && (row.hasAttribute("image") || row.classList.contains("menuitem-iconic") || row.classList.contains("menu-iconic") || row.classList.contains("subviewbutton-iconic") || row.classList.contains("bookmark-item") || row.closest(".unified-extensions-item, #appMenu-zoom-controls") || ["checkbox", "radio"].includes(row.getAttribute("type")));
      const icon = own ? "" : iconFor(row.getAttribute("label") || "");
      if (icon) some = true;
      if (row.getAttribute("gg-icon") != icon) row.setAttribute("gg-icon", icon);
      row.toggleAttribute("gg-own", !!own);
    }
    popup.toggleAttribute("gg-icons", some);
  }

  // The page as it's now, small.
  async page() {
    const { window } = this;
    const time = window.performance.now();
    if (this.got && time - this.got.time < FRESH) return this.got.picture;
    const browser = window.gBrowser.selectedBrowser;
    const at = browser.getBoundingClientRect();
    const zoom = browser.fullZoom || 1;
    const picture = (async () => {
      const is = await browser.browsingContext.currentWindowGlobal.drawSnapshot(new window.DOMRect(0, 0, at.width / zoom, at.height / zoom), SMALL * zoom, "rgb(60, 60, 64)", { drawView: true });
      const { small } = this;
      const { width, height } = is;
      small.canvas.width = width + 2 * ROUND;
      small.canvas.height = height + 2 * ROUND;
      small.filter = "blur(2.2px) saturate(1.4)";
      small.drawImage(is, 0, 0, small.canvas.width, small.canvas.height);
      small.drawImage(is, ROUND, ROUND);
      small.filter = "none";
      is.close();
      return { url: small.canvas.toDataURL(), at, wide: at.width * (small.canvas.width / width), high: at.height * (small.canvas.height / height), left: at.width * (ROUND / width), top: at.height * (ROUND / height) };
    })();
    this.got = { time, picture };
    return picture;
  }

  async lay(popup) {
    if (popup.localName != "menupopup" && popup.localName != "panel") return;
    try {
      const page = await this.page();
      if (popup.state != "open" && popup.state != "showing") return;
      const { window } = this;
      const is = popup.getOuterScreenRect();
      if (!is.width) return;
      const content = popup.openOrClosedShadowRoot?.querySelector('[part~="content"]');
      const margin = content ? parseFloat(window.getComputedStyle(content).marginLeft) || 0 : 0;
      const x = page.at.left - page.left + window.mozInnerScreenX - is.left - margin;
      const y = page.at.top - page.top + window.mozInnerScreenY - is.top - margin;
      popup.style.setProperty("--gg-behind", `url("${page.url}")`);
      popup.style.setProperty("--gg-size", `${page.wide}px ${page.high}px`);
      popup.style.setProperty("--gg-at", `${x}px ${y}px`);
      log("a menu has the page behind it");
    } catch (e) {
      log("the page behind a menu: " + e);
    }
  }
}
