// L'interfaccia JavaScript di WebAssembly (https://webassembly.github.io/spec/js-api/), sopra alle funzioni di `lib.rs`.
// Tutto ciò che viene dalla pagina si prende subito, prima che la pagina lo possa cambiare.
(native) => {
  "use strict";
  const { ArrayBuffer, Array, Error, Map, Number, Object, Promise, Reflect, String, Symbol, TypeError, RangeError, Uint8Array } = globalThis;
  const { apply, get, getOwnPropertyDescriptor } = Reflect;
  const { defineProperty, freeze } = Object;
  const make = Object.create;
  const from = Array.from.bind(Array);
  const lookup = Map.prototype.get;
  const store = Map.prototype.set;
  const isView = ArrayBuffer.isView.bind(ArrayBuffer);
  const typed = Object.getPrototypeOf(Uint8Array.prototype);
  const getter = (target, name) => getOwnPropertyDescriptor(target, name).get;
  const viewParts = ["buffer", "byteOffset", "byteLength"];
  const typedGetters = viewParts.map((name) => getter(typed, name));
  const dataGetters = viewParts.map((name) => getter(globalThis.DataView.prototype, name));
  const kindOf = getter(typed, Symbol.toStringTag);
  const lengthOf = getter(ArrayBuffer.prototype, "byteLength");

  const failure = (name) => {
    const own = class extends Error {};
    defineProperty(own, "name", { value: name, configurable: true });
    defineProperty(own.prototype, "name", { value: name, configurable: true, writable: true });
    defineProperty(own.prototype, "message", { value: "", configurable: true, writable: true });
    return own;
  };
  const CompileError = failure("CompileError");
  const LinkError = failure("LinkError");
  const RuntimeError = failure("RuntimeError");
  const errors = { compile: CompileError, link: LinkError, run: RuntimeError, type: TypeError, range: RangeError };
  // Le funzioni di `lib.rs` segnalano così ogni errore.
  native.setup((kind, text) => { throw new errors[kind](text); }, (values) => from(values));

  const key = Symbol();
  const known = { memory: new Map(), table: new Map(), global: new Map() };
  const isObject = (value) => (typeof value === "object" && value !== null) || typeof value === "function";

  /** Un numero intero non negativo, come `[EnforceRange] unsigned long`. */
  const whole = (value, what, most = 0xffffffff) => {
    const number = +value;
    if (!(number > -1 && number < most + 1)) throw new TypeError(`${what}: numero non valido`);
    return number - (number % 1);
  };

  const source = (value) => {
    if (isObject(value)) {
      if (isView(value)) {
        const getters = apply(kindOf, value, []) === undefined ? dataGetters : typedGetters;
        return [apply(getters[0], value, []), apply(getters[1], value, []), apply(getters[2], value, [])];
      }
      let length;
      try { length = apply(lengthOf, value, []); } catch { /* Non è un ArrayBuffer. */ }
      if (length !== undefined) return [value, 0, length];
    }
    throw new TypeError("WebAssembly: serve un ArrayBuffer o una sua vista");
  };

  const compile = (value) => {
    const [buffer, start, length] = source(value);
    if (!native.isAllowed()) throw new CompileError("bloccato dalle regole di sicurezza della pagina (CSP)");
    return native.compile(buffer, start, length);
  };

  const wrap = (kind, id) => {
    let object = apply(lookup, known[kind], [id]);
    if (object === undefined) {
      object = new { memory: Memory, table: Table, global: Global }[kind](key, id);
      apply(store, known[kind], [id, object]);
    }
    return object;
  };

  const describe = (list, isImport) => from(list, (item) => isImport
    ? { module: item[0], name: item[1], kind: item[2] }
    : { name: item[0], kind: item[1] });

  class Module {
    #own;
    constructor(bytes, own) { this.#own = bytes === key ? own : compile(bytes); }
    static own(module) {
      if (!isObject(module) || !(#own in module)) throw new TypeError("serve un WebAssembly.Module");
      return module.#own;
    }
    static imports(module) { return describe(native.imports(ownModule(module)), true); }
    static exports(module) { return describe(native.exports(ownModule(module)), false); }
    static customSections(module, name) {
      const own = ownModule(module);
      if (name === undefined) throw new TypeError("WebAssembly.Module.customSections: manca il nome");
      return native.sections(own, `${name}`);
    }
  }
  const ownModule = Module.own;
  delete Module.own;

  const link = (module, imports) => {
    if (imports !== undefined && !isObject(imports)) throw new TypeError("WebAssembly.Instance: le importazioni devono essere un oggetto");
    const wanted = native.imports(module);
    if (wanted.length > 0 && imports === undefined) throw new TypeError("WebAssembly.Instance: mancano le importazioni");
    const values = [];
    for (let index = 0; index < wanted.length; index++) {
      const [space, name, kind] = wanted[index];
      const from = imports[space];
      if (!isObject(from)) throw new TypeError(`WebAssembly.Instance: importazione «${space}» assente`);
      let value = from[name];
      const wrong = () => { throw new LinkError(`importazione «${space}.${name}»: serve ${kind}`); };
      if (kind === "function") {
        if (typeof value !== "function") wrong();
      } else {
        // Al posto di una variabile può esserci un valore, che non cambia: il tipo lo controlla `lib.rs`.
        const id = idOf(kind, value);
        if (id === undefined && kind !== "global") wrong();
        value = [id, value];
      }
      defineProperty(values, index, { value, configurable: true, enumerable: true, writable: true });
    }
    return values;
  };

  const start = (module, imports) => {
    const list = native.instantiate(module, link(module, imports));
    const exports = make(null);
    for (let index = 0; index < list.length; index++) {
      const [name, kind, value] = list[index];
      defineProperty(exports, name, { value: kind === "function" ? value : wrap(kind, value), enumerable: true });
    }
    return freeze(exports);
  };

  class Instance {
    #exports;
    constructor(module, imports, own) { this.#exports = module === key ? own : start(ownModule(module), imports); }
    get exports() { return this.#exports; }
  }

  const limits = (type, what, most) => {
    if (!isObject(type)) throw new TypeError(`${what}: serve una descrizione`);
    const { initial, minimum, maximum } = type;
    const least = initial ?? minimum;
    if (least === undefined) throw new TypeError(`${what}: manca «initial»`);
    const from = whole(least, what, most);
    const to = maximum === undefined ? undefined : whole(maximum, what, most);
    if (to !== undefined && to < from) throw new RangeError(`${what}: «maximum» è minore di «initial»`);
    return [from, to];
  };

  class Memory {
    #id;
    constructor(type, id) {
      if (type === key) { this.#id = id; return; }
      const [least, most] = limits(type, "WebAssembly.Memory", 65536);
      if (type.shared) throw new TypeError("WebAssembly.Memory: la memoria condivisa non è disponibile");
      this.#id = native.memory(least, most);
      apply(store, known.memory, [this.#id, this]);
    }
    static id(value) { return #id in value ? value.#id : undefined; }
    get buffer() { return native.buffer(this.#id); }
    grow(delta) { const id = this.#id; return native.growMemory(id, whole(delta, "WebAssembly.Memory.grow")); }
  }

  class Table {
    #id;
    constructor(type, value) {
      if (type === key) { this.#id = value; return; }
      const [least, most] = limits(type, "WebAssembly.Table");
      const element = `${type.element}`;
      if (element !== "anyfunc" && element !== "externref") throw new TypeError("WebAssembly.Table: «element» non valido");
      this.#id = native.table(element === "anyfunc", least, most, value === undefined && element === "anyfunc" ? null : value);
      apply(store, known.table, [this.#id, this]);
    }
    static id(value) { return #id in value ? value.#id : undefined; }
    get length() { return native.tableLength(this.#id); }
    get(index) { const id = this.#id; return native.getTable(id, whole(index, "WebAssembly.Table.get")); }
    set(index, ...value) { const id = this.#id; native.setTable(id, whole(index, "WebAssembly.Table.set"), value.length === 0, value[0]); }
    grow(delta, ...value) { const id = this.#id; return native.growTable(id, whole(delta, "WebAssembly.Table.grow"), value.length === 0, value[0]); }
  }

  class Global {
    #id;
    constructor(type, value) {
      if (type === key) { this.#id = value; return; }
      if (!isObject(type)) throw new TypeError("WebAssembly.Global: serve una descrizione");
      const { mutable, value: kind } = type;
      this.#id = native.global(`${kind}`, !!mutable, value);
      apply(store, known.global, [this.#id, this]);
    }
    static id(value) { return #id in value ? value.#id : undefined; }
    get value() { return native.getGlobal(this.#id); }
    set value(value) { native.setGlobal(this.#id, value); }
    valueOf() { return native.getGlobal(this.#id); }
  }

  const ids = { memory: Memory.id, table: Table.id, global: Global.id };
  for (const own of [Memory, Table, Global]) delete own.id;
  const idOf = (kind, value) => (isObject(value) ? ids[kind](value) : undefined);

  const run = (value, imports) => {
    if (isObject(value) && !(value instanceof Module)) {
      const module = compile(value);
      return { module: new Module(key, module), instance: new Instance(key, undefined, start(module, imports)) };
    }
    return new Instance(key, undefined, start(ownModule(value), imports));
  };
  const download = async (value) => {
    // In un programma in secondo piano `Response` arriva dopo di questo.
    const { Response } = globalThis;
    const response = await value;
    if (Response === undefined || !(response instanceof Response)) throw new TypeError("WebAssembly: serve una risposta");
    const kind = `${response.headers.get("content-type") ?? ""}`.split(";")[0].trim().toLowerCase();
    if (!response.ok || kind !== "application/wasm") throw new TypeError("WebAssembly: la risposta non è un programma WebAssembly");
    return response.arrayBuffer();
  };

  const functions = {
    validate(bytes) { const [buffer, start, length] = source(bytes); return native.validate(buffer, start, length); },
    async compile(bytes) { return new Module(key, compile(bytes)); },
    async instantiate(bytes, importObject) { return run(bytes, importObject); },
    async compileStreaming(source) { return new Module(key, compile(await download(source))); },
    async instantiateStreaming(source, importObject) { return run(await download(source), importObject); },
  };
  const space = {};
  const add = (target, name, value) => defineProperty(target, name, { value, configurable: true, writable: true });
  const label = (target, value) => defineProperty(target, Symbol.toStringTag, { value, configurable: true });
  label(space, "WebAssembly");
  for (const name in functions) add(space, name, functions[name]);
  for (const [name, own] of Object.entries({ Module, Instance, Memory, Table, Global })) {
    label(own.prototype, `WebAssembly.${name}`);
    add(space, name, own);
  }
  for (const [name, own] of Object.entries({ CompileError, LinkError, RuntimeError })) add(space, name, own);
  // Le prime versioni avevano un parametro obbligatorio e gli altri facoltativi.
  for (const own of [Module, Instance, Memory, Table, Global]) defineProperty(own, "length", { value: 1, configurable: true });
  add(globalThis, "WebAssembly", space);
}
