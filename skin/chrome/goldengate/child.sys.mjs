// In the page: tells how far it is scrolled, how wide it is and what colour it says it has. It never reads what is on it.
export class GoldenGateChild extends JSWindowActorChild {
  handleEvent(event) {
    const window = this.contentWindow;
    if (!window || !this.document) return;
    let inner = false;
    if (event.type == "scroll" && event.target != this.document) {
      // A part of the page scrolls by itself: only one that reaches up to the bar matters.
      const at = event.target.getBoundingClientRect?.();
      if (!at || at.top > 90 || at.width < window.innerWidth / 2 || at.height < window.innerHeight / 2) return;
      inner = true;
    } else if (event.type != "resize" && event.target != this.document) return;
    // (These come once a frame at most.)
    const now = this.#now();
    if (now) this.sendAsyncMessage("Now", { ...now, inner, scrolled: event.type == "scroll" });
  }

  receiveMessage(message) {
    return message.name == "Where" ? this.#now() : null;
  }

  #now() {
    const window = this.contentWindow;
    if (!window || !this.document?.documentElement) return null;
    return { y: window.scrollY, x: window.scrollX, wide: window.innerWidth, colour: this.#plain(window) };
  }

  // Only what lies under a page that has painted nothing.
  #plain(window) {
    const scheme = window.getComputedStyle(this.document.documentElement)?.colorScheme || "";
    const dark = scheme.includes("dark") && (!scheme.includes("light") || window.matchMedia("(prefers-color-scheme: dark)").matches);
    return dark ? "rgb(28, 27, 34)" : "rgb(255, 255, 255)";
  }
}
