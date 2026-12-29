// Funzioni che i siti danno per scontate e Servo 0.9 non ha. Senza, i loro programmi si fermano a metà.
(() => {
  const define = (target, functions) => {
    for (const [name, value] of Object.entries(functions)) {
      if (!(name in target)) Object.defineProperty(target, name, { value, writable: true, configurable: true });
    }
  };

  // https://w3c.github.io/requestidlecallback/
  define(self, {
    requestIdleCallback(callback, options) {
      const start = performance.now();
      return setTimeout(() => callback({
        didTimeout: false,
        timeRemaining: () => Math.max(0, 50 - (performance.now() - start - wait)),
      }), wait);
    },
    cancelIdleCallback: (id) => clearTimeout(id),
  });
  const wait = 1;

  // https://html.spec.whatwg.org/multipage/#the-htmlallcollection-interface
  // Il motore la fa poi risultare `undefined`, come in ogni browser: vedere `userscripts.rs` di Servo. YouTube, senza,
  // nasconde i risultati di una ricerca.
  if (!("all" in document)) {
    const elements = document.getElementsByTagName("*");
    const item = (name) => name === undefined ? null
      : (/^\d+$/.test(name) ? elements[name] : elements.namedItem(name)) ?? null;
    const own = { item, namedItem: item, [Symbol.toStringTag]: "HTMLAllCollection" };
    const value = new Proxy(own, {
      get: (_, key) => key in own ? own[key] : key === "length" ? elements.length
        : key === Symbol.iterator ? () => elements[key]() : typeof key === "string" ? item(key) ?? undefined : undefined,
      has: (_, key) => key in own || key === "length" || key === Symbol.iterator || typeof key === "string" && item(key) !== null,
    });
    Object.defineProperty(document, "all", { value, configurable: true });
  }

  // https://drafts.csswg.org/web-animations-1/, per ciò che usano i siti. Le animazioni le fa il CSS, che Servo conosce.
  if ("animate" in Element.prototype) return;
  const running = new WeakMap();
  const live = new Set();
  let last = 0;

  const kebab = (name) => name === "cssFloat" ? "float" : name === "cssOffset" ? "offset"
    : name.startsWith("--") ? name : name.replace(/[A-Z]/g, (letter) => "-" + letter.toLowerCase());
  const SPECIAL = ["offset", "easing", "composite", "computedOffset"];

  // Da `{ opacity: [0, 1] }` all'elenco dei fotogrammi, ognuno con il suo posto tra 0 e 1.
  const list = (given) => {
    let frames = [];
    if (given && typeof given === "object") {
      if (typeof given[Symbol.iterator] === "function") {
        frames = Array.from(given, (frame) => ({ ...frame }));
      } else {
        const places = [].concat(given.offset ?? []), easings = [].concat(given.easing ?? []);
        const at = new Map();
        for (const [name, values] of Object.entries(given)) {
          if (SPECIAL.includes(name)) continue;
          const all = [].concat(values);
          all.forEach((value, index) => {
            const offset = places[index] ?? (all.length === 1 ? 1 : index / (all.length - 1));
            if (!at.has(offset)) at.set(offset, { offset, easing: easings.length ? easings[index % easings.length] : undefined });
            at.get(offset)[name] = value;
          });
        }
        frames = [...at.values()].sort((one, other) => one.offset - other.offset);
      }
    }
    const count = frames.length;
    if (count && frames[count - 1].offset == null) frames[count - 1].offset = 1;
    if (count > 1 && frames[0].offset == null) frames[0].offset = 0;
    for (let index = 1; index < count; index++) {
      if (frames[index].offset != null) continue;
      let next = index;
      while (frames[next].offset == null) next++;
      const start = frames[index - 1].offset;
      frames[index].offset = start + (frames[next].offset - start) / (next - index + 1);
    }
    return frames;
  };

  // Un valore non può chiudere la regola: passa prima da uno stile vero.
  const rule = (name, frames) => {
    const probe = document.createElement("i").style;
    const parts = frames.map((frame) => {
      probe.cssText = "";
      for (const [key, value] of Object.entries(frame)) {
        if (!SPECIAL.includes(key) && value != null) probe.setProperty(kebab(key), String(value));
      }
      if (frame.easing) probe.setProperty("animation-timing-function", String(frame.easing));
      return `${Math.min(1, Math.max(0, frame.offset)) * 100}% { ${probe.cssText} }`;
    });
    return `@keyframes ${name} { ${parts.join(" ")} }`;
  };

  const apply = (element) => {
    const entry = running.get(element);
    if (!entry) return;
    if (entry.list.length) {
      element.style.setProperty("animation", [entry.before, ...entry.list.map((one) => one._css())].filter(Boolean).join(", "));
    } else {
      if (entry.before) element.style.setProperty("animation", entry.before);
      else element.style.removeProperty("animation");
      running.delete(element);
    }
  };

  class Animation extends EventTarget {
    constructor(element, given, options) {
      super();
      const timing = typeof options === "number" ? { duration: options } : { ...options };
      const number = (value, other) => Number.isFinite(+value) ? +value : other;
      this._timing = {
        delay: number(timing.delay, 0), endDelay: number(timing.endDelay, 0),
        duration: timing.duration === "auto" ? 0 : Math.max(0, number(timing.duration, 0)),
        iterations: timing.iterations === Infinity ? Infinity : Math.max(0, number(timing.iterations, 1)),
        direction: String(timing.direction ?? "normal"), easing: String(timing.easing ?? "linear"),
        fill: String(timing.fill ?? "auto"), iterationStart: number(timing.iterationStart, 0),
      };
      this.id = String(timing.id ?? "");
      this.onfinish = this.oncancel = this.onremove = null;
      this.timeline = document.timeline ?? null;
      this.replaceState = "active";
      this.pending = false;
      this._rate = 1;
      this._element = element;
      this._frames = list(given);
      this._name = `nova-${++last}`;
      const frames = this._frames;
      this.effect = {
        target: element, pseudoElement: timing.pseudoElement ?? null, composite: "replace",
        getTiming: () => ({ ...this._timing }),
        getComputedTiming: () => ({ ...this._timing, activeDuration: this._length(), endTime: this._end(), localTime: this.currentTime }),
        getKeyframes: () => frames.map((frame) => ({ ...frame, computedOffset: frame.offset })),
        updateTiming: (changes) => { Object.assign(this._timing, changes); this._start(this.currentTime ?? 0); },
      };
      this._renew();
      this.ready = Promise.resolve(this);
      this._held = null;
      this._state = "idle";
      this.play();
    }
    _renew() {
      this.finished = new Promise((resolve, reject) => { this._resolve = resolve; this._reject = reject; });
      // Chi non ascolta non deve vedere un errore.
      this.finished.catch(() => {});
    }
    _length() { return this._timing.duration * this._timing.iterations || 0; }
    _end() { return Math.max(0, this._timing.delay + this._length() + this._timing.endDelay); }
    _css() {
      const { duration, iterations, direction, fill, easing, delay } = this._timing;
      const speed = Math.abs(this._rate) || 1;
      const passed = this._held ?? this._from;
      const probe = document.createElement("i").style;
      probe.setProperty("animation-timing-function", easing);
      const back = { normal: "reverse", reverse: "normal", alternate: "alternate-reverse", "alternate-reverse": "alternate" };
      return [`${duration / speed}ms`, probe.getPropertyValue("animation-timing-function") || "linear",
        `${(delay - passed) / speed}ms`, iterations === Infinity ? "infinite" : iterations,
        this._rate < 0 ? back[direction] ?? "reverse" : direction, fill === "auto" ? "none" : fill,
        this._held === null ? "running" : "paused", this._name].join(" ");
    }
    _show() {
      const element = this._element, root = element.getRootNode();
      if (!this._sheet && root.adoptedStyleSheets) {
        this._sheet = new CSSStyleSheet();
        try { this._sheet.replaceSync(rule(this._name, this._frames)); } catch {}
        root.adoptedStyleSheets = [...root.adoptedStyleSheets, this._sheet];
        this._root = root;
      }
      if (!running.has(element)) running.set(element, { before: element.style.getPropertyValue("animation"), list: [] });
      const entry = running.get(element);
      if (!entry.list.includes(this)) entry.list.push(this);
      live.add(this);
      apply(element);
    }
    _hide() {
      const entry = running.get(this._element);
      if (entry) { entry.list = entry.list.filter((one) => one !== this); apply(this._element); }
      if (this._sheet) {
        this._root.adoptedStyleSheets = [...this._root.adoptedStyleSheets].filter((sheet) => sheet !== this._sheet);
        this._sheet = null;
      }
      live.delete(this);
    }
    _start(from) {
      this._from = from;
      this._begin = performance.now();
      this._show();
      clearTimeout(this._timer);
      const left = (this._rate < 0 ? from : this._end() - from) / (Math.abs(this._rate) || 1);
      if (this._held === null && Number.isFinite(left)) this._timer = setTimeout(() => this._finish(), Math.max(0, left));
    }
    _finish() {
      clearTimeout(this._timer);
      this._state = "finished";
      this._held = null;
      const { fill } = this._timing;
      const stays = this._rate < 0 ? fill === "backwards" || fill === "both" : fill === "forwards" || fill === "both";
      if (stays) { this._from = this._rate < 0 ? 0 : this._end(); live.delete(this); } else this._hide();
      this._resolve(this);
      this._tell("finish");
    }
    _tell(name) {
      const event = new Event(name);
      event.currentTime = this.currentTime;
      const own = this["on" + name];
      if (typeof own === "function") try { own.call(this, event); } catch (error) { reportError(error); }
      this.dispatchEvent(event);
    }
    get playState() { return this._state; }
    get playbackRate() { return this._rate; }
    set playbackRate(rate) { this.updatePlaybackRate(rate); }
    get startTime() { return this._state === "running" ? this._begin - this._from / this._rate : null; }
    set startTime(_) {}
    get currentTime() {
      if (this._state === "idle") return null;
      if (this._state === "finished") return this._rate < 0 ? 0 : this._end();
      if (this._held !== null) return this._held;
      return Math.max(0, this._from + (performance.now() - this._begin) * this._rate);
    }
    set currentTime(time) {
      if (time == null) return;
      if (this._held !== null) { this._held = +time; this._start(+time); }
      else if (this._rate > 0 && time >= this._end()) this._finish();
      else { this._state = "running"; this._start(+time); }
    }
    play() {
      if (this._state === "running") return;
      if (this._state === "finished") this._renew();
      const from = this._held ?? (this._rate < 0 ? this._end() : 0);
      this._held = null;
      this._state = "running";
      this._start(from);
    }
    pause() {
      if (this._state === "paused") return;
      this._held = this.currentTime ?? 0;
      this._state = "paused";
      this._start(this._held);
    }
    finish() { if (this._rate !== 0 && this._end() !== Infinity) this._finish(); }
    cancel() {
      clearTimeout(this._timer);
      this._hide();
      if (this._state === "idle") return;
      const was = this._state;
      this._state = "idle";
      this._held = null;
      if (was !== "finished") {
        this._reject(new DOMException("L'animazione è stata annullata.", "AbortError"));
        this._renew();
      }
      this._tell("cancel");
    }
    reverse() { const now = this.currentTime; this._rate = -this._rate; this._held = null; this._state = "running"; this._start(now || (this._rate < 0 ? this._end() : 0)); }
    updatePlaybackRate(rate) { const now = this.currentTime ?? 0; this._rate = +rate || 0; if (this._state === "running") { if (this._rate === 0) this.pause(); else this._start(now); } }
    persist() { this.replaceState = "persisted"; }
    commitStyles() {
      const now = getComputedStyle(this._element);
      const names = new Set(this._frames.flatMap((frame) => Object.keys(frame)).filter((name) => !SPECIAL.includes(name)));
      for (const name of names) this._element.style.setProperty(kebab(name), now.getPropertyValue(kebab(name)));
    }
  }

  define(self, { Animation });
  define(Element.prototype, {
    animate(frames, options) { return new Animation(this, frames, options); },
    getAnimations(options) {
      const inside = (one) => one._element === this || options?.subtree && this.contains(one._element);
      return [...live].filter(inside);
    },
  });
  for (const place of [Document, ShadowRoot]) {
    define(place.prototype, { getAnimations() { return [...live].filter((one) => one._element.getRootNode() === this); } });
  }
})();
