import { log } from "chrome://goldengate/content/log.sys.mjs";

// What a page tells is only taken if it's what it should be.
export function sound(now) {
  if (!now || ![now.x, now.y, now.wide].every(n => Number.isFinite(n) && Math.abs(n) < 1e7) || now.wide < 1 || now.wide > 20000) return null;
  if (!/^rgb\(\d+, \d+, \d+\)$/.test(now.colour)) return null;
  return { x: now.x, y: Math.max(0, now.y), wide: now.wide, colour: now.colour, inner: now.inner === true, scrolled: now.scrolled === true };
}

export class GoldenGateParent extends JSWindowActorParent {
  receiveMessage(message) {
    try {
      const browser = this.browsingContext?.top.embedderElement;
      // (Called ownerGlobal in older Firefox.)
      const glass = (browser?.documentGlobal ?? browser?.ownerGlobal)?.goldenGate;
      glass?.heard(browser, sound(message.data));
      log(glass ? "a page has told where it is" : "a page has told where it is, but its window wasn't found");
    } catch (e) {
      log("hearing a page: " + e);
    }
  }
}
