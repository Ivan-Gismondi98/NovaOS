// Media Source Extensions (https://www.w3.org/TR/media-source-2/): la pagina consegna un film a tratti. Le funzioni che
// contano stanno in `film.rs`, e qui c'è solo ciò che vede la pagina. Servo 0.9 non ne ha nulla.
(() => {
  const native = self.novaFilm;
  delete self.novaFilm;
  if (!native || self.MediaSource) return;
  const later = self.setTimeout.bind(self);
  const refuse = (name, text) => new DOMException(text, name);
  const { createObjectURL, revokeObjectURL } = URL;
  const { defineProperty: define, getOwnPropertyDescriptor: describe } = Object;
  // Chi ha questa chiave può usare le parti interne: la pagina non la vede.
  const key = Symbol();
  const urls = new Map();
  /** Il film che un elemento sta mostrando. */
  const shown = new WeakMap();

  /** Aggiunge `onnome` per ogni evento, come se fosse scritto nell'interfaccia. */
  const handlers = (target, names) => {
    for (const name of names) {
      const own = new WeakMap();
      define(target.prototype, "on" + name, {
        get() { return own.get(this)?.call ?? null; },
        set(call) {
          const old = own.get(this);
          if (old) this.removeEventListener(name, old.listen);
          own.delete(this);
          if (typeof call !== "function") return;
          const entry = { call, listen: (event) => call.call(this, event) };
          own.set(this, entry);
          this.addEventListener(name, entry.listen);
        },
        enumerable: true, configurable: true,
      });
    }
  };
  const fire = (target, ...names) => { for (const name of names) target.dispatchEvent(new Event(name)); };
  const only = (given) => { if (given !== key) throw new TypeError("Illegal constructor"); };

  /** Un `TimeRanges` con questi istanti: inizio, fine, inizio, fine… */
  const ranges = (times) => {
    const at = (offset) => (index) => {
      const place = index >>> 0;
      if (place * 2 >= times.length) throw refuse("IndexSizeError", "Quel tratto non c'è");
      return times[place * 2 + offset];
    };
    return Object.create(self.TimeRanges?.prototype ?? null, {
      length: { value: times.length / 2, enumerable: true },
      start: { value: at(0) },
      end: { value: at(1) },
    });
  };

  class SourceBufferList extends EventTarget {
    #list = [];
    constructor(given) { only(given); super(); }
    get length() { return this.#list.length; }
    [Symbol.iterator]() { return this.#list[Symbol.iterator](); }
    /** Cambia l'elenco, e lo dice con un evento. */
    _set(given, list, event) {
      only(given);
      for (let index = list.length; index < this.#list.length; index++) delete this[index];
      this.#list = list;
      list.forEach((value, index) => define(this, index, { value, enumerable: true, configurable: true }));
      later(() => fire(this, event));
    }
  }
  handlers(SourceBufferList, ["addsourcebuffer", "removesourcebuffer"]);

  class SourceBuffer extends EventTarget {
    #source; #film; #id;
    #mode = "segments";
    #window = [0, Infinity];
    /** Il lavoro in corso: cambia a ogni lavoro, e così uno interrotto non finisce. */
    #work = null;
    #isRemoving = false;

    constructor(given, source, film, id) {
      only(given);
      super();
      this.#source = source;
      this.#film = film;
      this.#id = id;
    }
    _id(given) { only(given); return this.#id; }

    /** Si può toccare solo se è ancora nel film e non sta lavorando. */
    #check(isBusyFine = false) {
      if (!this.#source._has(key, this)) throw refuse("InvalidStateError", "Questa consegna è stata tolta");
      if (this.#work && !isBusyFine) throw refuse("InvalidStateError", "Una consegna è ancora in corso");
    }
    #begin(finish) {
      const work = this.#work = {};
      later(() => {
        if (this.#work !== work) return;
        fire(this, "updatestart");
        later(() => {
          if (this.#work !== work) return;
          const isGood = finish();
          this.#work = null;
          this.#isRemoving = false;
          fire(this, isGood ? "update" : "error", "updateend");
          if (!isGood) this.#source._fail(key);
        });
      });
    }

    get updating() { return this.#work !== null; }
    get buffered() {
      this.#check(true);
      return ranges(native("buffered", this.#film, this.#id));
    }
    get mode() { return this.#mode; }
    set mode(mode) {
      if (mode !== "segments" && mode !== "sequence") return;
      this.#check();
      this.#source._open(key);
      this.#mode = mode;
      native("sequence", this.#film, this.#id, mode === "sequence");
    }
    get timestampOffset() { return native("offset", this.#film, this.#id); }
    set timestampOffset(offset) {
      if (!Number.isFinite(+offset)) throw new TypeError("Istante non valido");
      this.#check();
      this.#source._open(key);
      native("move", this.#film, this.#id, +offset);
    }
    get appendWindowStart() { return this.#window[0]; }
    set appendWindowStart(time) {
      this.#check();
      if (!(+time >= 0 && +time < this.#window[1])) throw new TypeError("Istante non valido");
      this.#setWindow(+time, this.#window[1]);
    }
    get appendWindowEnd() { return this.#window[1]; }
    set appendWindowEnd(time) {
      this.#check();
      if (!(+time > this.#window[0])) throw new TypeError("Istante non valido");
      this.#setWindow(this.#window[0], +time);
    }
    #setWindow(start, end) {
      this.#window = [start, end];
      native("window", this.#film, this.#id, start, end);
    }

    appendBuffer(data) {
      if (!(data instanceof ArrayBuffer) && !ArrayBuffer.isView(data)) throw new TypeError("Serve un ArrayBuffer o una sua vista");
      this.#check();
      this.#source._open(key);
      const result = native("append", this.#film, this.#id, data);
      if (result === "full") throw refuse("QuotaExceededError", "Non c'è posto per altro: togliere ciò che si è già visto");
      this.#begin(() => result === "done");
    }
    remove(start, end) {
      this.#check();
      const { duration } = this.#source;
      if (!(+start >= 0 && +start <= duration) || !(+end > +start)) throw new TypeError("Istanti non validi");
      this.#source._open(key);
      this.#isRemoving = true;
      this.#begin(() => {
        native("remove", this.#film, this.#id, +start, +end);
        return true;
      });
    }
    abort() {
      this.#check(true);
      if (this.#source.readyState !== "open") throw refuse("InvalidStateError", "Il film non è aperto");
      if (this.#isRemoving) throw refuse("InvalidStateError", "Si sta togliendo un tratto");
      if (this.#work) {
        this.#work = null;
        later(() => fire(this, "abort", "updateend"));
      }
      native("abort", this.#film, this.#id);
      this.#setWindow(0, Infinity);
    }
    changeType(type) {
      if (`${type}` === "") throw new TypeError("Manca il tipo");
      this.#check();
      if (!native("support", `${type}`)) throw refuse("NotSupportedError", "Tipo che non si conosce");
      this.#source._open(key);
      if (!native("change", this.#film, this.#id, `${type}`)) throw refuse("NotSupportedError", "Tipo diverso da ciò che c'è già");
    }
    _stop(given) { only(given); this.#work = null; }
  }
  handlers(SourceBuffer, ["updatestart", "update", "updateend", "error", "abort"]);

  class MediaSource extends EventTarget {
    #film = native("create");
    #state = "closed";
    #buffers = new SourceBufferList(key);
    #active = new SourceBufferList(key);

    static isTypeSupported(type) { return native("support", `${type}`); }
    static get canConstructInDedicatedWorker() { return false; }

    get sourceBuffers() { return this.#buffers; }
    get activeSourceBuffers() { return this.#active; }
    get readyState() { return this.#state; }
    get duration() { return this.#state === "closed" ? NaN : native("duration", this.#film); }
    set duration(duration) {
      const wanted = +duration;
      if (!(wanted >= 0)) throw new TypeError("Durata non valida");
      this.#check();
      const isLonger = [...this.#buffers].some((buffer) => {
        const { buffered } = buffer;
        return buffered.length && buffered.end(buffered.length - 1) > wanted + 0.1;
      });
      if (isLonger) throw refuse("InvalidStateError", "Togliere prima ciò che c'è dopo la nuova fine");
      native("length", this.#film, wanted);
    }
    #check() {
      if (this.#state !== "open") throw refuse("InvalidStateError", "Il film non è aperto");
      if ([...this.#buffers].some((buffer) => buffer.updating)) throw refuse("InvalidStateError", "Una consegna è ancora in corso");
    }
    addSourceBuffer(type) {
      if (`${type}` === "") throw new TypeError("Manca il tipo");
      if (!native("support", `${type}`)) throw refuse("NotSupportedError", "Tipo che non si conosce");
      if (this.#state !== "open") throw refuse("InvalidStateError", "Il film non è aperto");
      const id = native("add", this.#film, `${type}`);
      if (!id) throw refuse("QuotaExceededError", "Troppe consegne");
      const buffer = new SourceBuffer(key, this, this.#film, id);
      this.#buffers._set(key, [...this.#buffers, buffer], "addsourcebuffer");
      this.#active._set(key, [...this.#active, buffer], "addsourcebuffer");
      return buffer;
    }
    removeSourceBuffer(buffer) {
      if (!this._has(key, buffer)) throw refuse("NotFoundError", "Questa consegna non è del film");
      if (buffer.updating) {
        buffer._stop(key);
        later(() => fire(buffer, "abort", "updateend"));
      }
      native("drop", this.#film, buffer._id(key));
      const rest = [...this.#buffers].filter((other) => other !== buffer);
      this.#buffers._set(key, rest, "removesourcebuffer");
      this.#active._set(key, rest, "removesourcebuffer");
    }
    endOfStream(error) {
      if (error !== undefined && error !== "network" && error !== "decode") throw new TypeError("Errore che non si conosce");
      this.#check();
      this.#end(error === undefined ? "complete" : "failed");
    }
    #end(how) {
      this.#state = "ended";
      native("end", this.#film, how);
      later(() => fire(this, "sourceended"));
    }
    setLiveSeekableRange(start, end) {
      this.#check();
      if (!(+start >= 0 && +end >= +start)) throw new TypeError("Istanti non validi");
    }
    clearLiveSeekableRange() { this.#check(); }

    _has(given, buffer) { only(given); return [...this.#buffers].includes(buffer); }
    _link(given) { only(given); return new Blob([native("link", this.#film)], { type: "video/webm" }); }
    /** Dopo la fine può arrivare altro. */
    _open(given) {
      only(given);
      if (this.#state !== "ended") return;
      this.#state = "open";
      native("end", this.#film, "open");
      later(() => fire(this, "sourceopen"));
    }
    _fail(given) {
      only(given);
      if (this.#state === "open") this.#end("failed");
    }
    _attach(given, media) {
      only(given);
      later(() => {
        if (this.#state !== "closed" || shown.get(media)?.source !== this) return;
        this.#state = "open";
        fire(this, "sourceopen");
      });
    }
    _detach(given) {
      only(given);
      if (this.#state === "closed") return;
      this.#state = "closed";
      for (const buffer of this.#buffers) buffer._stop(key);
      if (this.#buffers.length) {
        this.#buffers._set(key, [], "removesourcebuffer");
        this.#active._set(key, [], "removesourcebuffer");
      }
      native("clear", this.#film);
      later(() => fire(this, "sourceclose"));
    }
  }
  handlers(MediaSource, ["sourceopen", "sourceended", "sourceclose"]);

  for (const own of [MediaSource, SourceBuffer, SourceBufferList]) {
    define(own.prototype, Symbol.toStringTag, { value: own.name, configurable: true });
    for (const name of Object.getOwnPropertyNames(own.prototype)) {
      const entry = describe(own.prototype, name);
      if (name !== "constructor") define(own.prototype, name, { ...entry, enumerable: !name.startsWith("_") });
    }
    define(self, own.name, { value: own, writable: true, configurable: true });
  }

  // Un film ha un indirizzo come un file. Il lettore vi trova il nome del film.
  URL.createObjectURL = function (value) {
    if (!(value instanceof MediaSource)) return createObjectURL.call(URL, value);
    const url = createObjectURL.call(URL, value._link(key));
    urls.set(url, value);
    return url;
  };
  URL.revokeObjectURL = function (url) {
    urls.delete(`${url}`);
    return revokeObjectURL.call(URL, url);
  };

  const release = (media) => {
    const old = shown.get(media);
    shown.delete(media);
    old?.source._detach(key);
  };
  const attach = (media, source, url) => {
    release(media);
    if (!source) return;
    shown.set(media, { source, url });
    source._attach(key, media);
  };
  const element = HTMLMediaElement.prototype;
  const src = describe(element, "src");
  const object = describe(element, "srcObject");
  const watched = new WeakSet();
  const watch = (media) => {
    if (watched.has(media)) return;
    watched.add(media);
    // Se la pagina toglie l'indirizzo, l'elemento lo dice così.
    media.addEventListener("emptied", () => {
      const now = shown.get(media);
      if (now?.url && src.get.call(media) !== now.url) release(media);
    });
  };
  define(element, "src", {
    ...src,
    set(url) {
      src.set.call(this, url);
      const source = urls.get(`${url}`);
      if (source) watch(this);
      attach(this, source, `${url}`);
    },
  });
  define(element, "setAttribute", {
    value: function setAttribute(name, value) {
      if (`${name}`.toLowerCase() === "src") this.src = value;
      else Element.prototype.setAttribute.call(this, name, value);
    },
    writable: true, configurable: true,
  });
  if (object) {
    define(element, "srcObject", {
      ...object,
      get() {
        const now = shown.get(this);
        return now && !now.url ? now.source : object.get.call(this);
      },
      set(value) {
        const source = value instanceof MediaSource ? value : null;
        object.set.call(this, source ? source._link(key) : value);
        attach(this, source, null);
      },
    });
  }
})();
