// The answer to a sum, behind what you type in the address: 67x67 = 4,489.
const HTML = "http://www.w3.org/1999/xhtml";

// Numbers, + - * / ^ %, and brackets. (Nothing is run: it's read letter by letter.)
export function sum(text) {
  let s = text.trim().replace(/[x\u00d7\u00b7]/gi, "*").replace(/[\u00f7:]/g, "/").replace(/\u2212/g, "-").replace(/=\s*$/, "").trim();
  if (s.length > 80 || !/^[\d\s.,+\-*/^%()]+$/.test(s) || !/\d\s*%?\s*\)*\s*[+\-*/^]\s*\(*\s*-?\s*[\d.,(]/.test(s)) return null;
  // (A date or a phone number isn't a sum.)
  if (/^\d{1,4}([\/-])\d{1,2}\1\d{1,4}$/.test(s) || /^\+?\d[\d\s]*(-\d+){2,}$/.test(s)) return null;
  s = s.replace(/(?<=\d),(?=\d{3}(\D|$))/g, "").replace(/,/g, ".").replace(/\s+/g, "");
  let at = 0;
  const eat = c => (s[at] == c ? (at++, true) : false);
  const one = () => {
    if (eat("-")) return -one();
    if (eat("+")) return one();
    let value;
    if (eat("(")) {
      value = all();
      if (!eat(")")) throw new Error();
    } else {
      const n = /^\d*\.?\d+|^\d+\.?/.exec(s.slice(at));
      if (!n) throw new Error();
      at += n[0].length;
      value = parseFloat(n[0]);
    }
    if (eat("%")) value /= 100;
    return value;
  };
  const power = () => {
    const base = one();
    return eat("^") ? base ** power() : base;
  };
  const times = () => {
    let value = power();
    for (;;) {
      if (eat("*")) value *= power();
      else if (eat("/")) value /= power();
      else return value;
    }
  };
  const all = () => {
    let value = times();
    for (;;) {
      if (eat("+")) value += times();
      else if (eat("-")) value -= times();
      else return value;
    }
  };
  try {
    const value = all();
    return at == s.length && Number.isFinite(value) ? parseFloat(value.toPrecision(12)) : null;
  } catch (e) {
    return null;
  }
}

export class Sums {
  constructor(window) {
    const doc = window.document;
    const bar = doc.getElementById("urlbar");
    const input = bar.querySelector(".urlbar-input");
    const box = input.closest(".urlbar-input-box");
    const answer = doc.createElementNS(HTML, "span");
    answer.id = "gg-answer";
    const value = doc.createElementNS(HTML, "span");
    answer.append("= ", value);
    box.append(answer);
    const ruler = doc.createElementNS(HTML, "canvas").getContext("2d");
    const show = () => {
      const is = bar.hasAttribute("focused") ? sum(input.value) : null;
      answer.hidden = is === null;
      if (is === null) return;
      value.textContent = is.toLocaleString(undefined, { maximumFractionDigits: 10 });
      const style = window.getComputedStyle(input);
      ruler.font = `${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
      const from = input.getBoundingClientRect().left - box.getBoundingClientRect().left + parseFloat(style.paddingLeft);
      answer.style.left = `${from + ruler.measureText(input.value).width + 3}px`;
    };
    show();
    input.addEventListener("input", show);
    input.addEventListener("focus", () => window.setTimeout(show, 0));
    input.addEventListener("blur", () => (answer.hidden = true));
  }
}
