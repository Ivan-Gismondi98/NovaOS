// Le prove di WebAssembly, eseguite come una pagina.
const esito = [];
const check = (is, text) => { if (!is) throw new Error(text); };
const same = (one, other, text = "") => check(Object.is(one, other), `${text} ${String(one)} invece di ${String(other)}`);
const throws = (kind, act, text = act) => {
  try { act(); } catch (error) { check(error instanceof kind, `${text}: ${error}`); return error; }
  check(false, `${text}: nessun errore`);
};
const { Module, Instance, Memory, Table, Global, CompileError, LinkError, RuntimeError } = WebAssembly;
const start = (text, imports) => new Instance(new Module(wat(text)), imports).exports;

const prove = {
  numeri() {
    const e = start(`(module
      (func (export "somma") (param i32 i32) (result i32) local.get 0 local.get 1 i32.add)
      (func (export "lungo") (param i64) (result i64) local.get 0 i64.const 1 i64.add)
      (func (export "mezzo") (param f32) (result f32) local.get 0 f32.const 2 f32.div)
      (func (export "radice") (param f64) (result f64) local.get 0 f64.sqrt)
      (func (export "due") (param i32) (result i32 f64) local.get 0 f64.const 0.5)
      (func (export "niente")))`);
    same(e.somma(2, 40), 42); same(e.somma(0x7fffffff, 1), -0x80000000); same(e.somma("3", { valueOf: () => 4 }), 7);
    same(e.lungo(0x7fffffffffffffffn), -0x8000000000000000n); throws(TypeError, () => e.lungo(1));
    same(e.mezzo(3), 1.5); same(e.radice(2), Math.SQRT2);
    same(JSON.stringify(e.due(7)), "[7,0.5]"); same(e.niente(), undefined);
    same(e.somma.length, 2); check(Object.isFrozen(e), "esportazioni modificabili");
    throws(TypeError, () => new e.somma(1, 2));
  },
  forme_di_nan() {
    // Un valore non numerico con dentro un indirizzo finto non deve arrivare alla pagina così com'è.
    let arrived;
    const e = start(`(module (import "a" "b" (func $b (param f64 f32)))
      (global (export "g") f64 (f64.reinterpret_i64 (i64.const 0xfffe000041414141)))
      (func (export "f") (param i64) (result f64) local.get 0 f64.reinterpret_i64)
      (func (export "h") (param i32) (result f32) local.get 0 f32.reinterpret_i32)
      (func (export "i") f64.const nan:0xe000041414141 f32.const nan:0x7fffff call $b))`.replace("(f64.reinterpret_i64 (i64.const 0xfffe000041414141))", "(f64.const -nan:0xe000041414141)"),
      { a: { b: (...values) => { arrived = values; } } });
    for (const bits of [0xfffe000041414141n, 0xffffffffffffffffn, 0xfff9000000000001n, 0x7ff8000000000001n, 0xfffa800000000000n]) {
      const value = e.f(BigInt.asIntN(64, bits));
      same(typeof value, "number"); same(value, NaN);
    }
    same(e.h(-1), NaN); e.i(); same(arrived[0], NaN); same(arrived[1], NaN); same(e.g.value, NaN);
    const bytes = new BigUint64Array(new Float64Array([e.f(-1n)]).buffer);
    same(bytes[0], 0x7ff8000000000000n);
  },
  chiamate_alla_pagina() {
    const seen = [];
    const e = start(`(module
      (import "pagina" "scrivi" (func $scrivi (param i32 i64 f64) (result i32)))
      (import "pagina" "due" (func $due (result i32 i32)))
      (func (export "vai") (param i32) (result i32) local.get 0 i64.const 5 f64.const 1.5 call $scrivi)
      (func (export "due") (result i32) call $due i32.sub))`, {
      pagina: { scrivi(...values) { seen.push(this, ...values); return "12"; }, due: () => new Set([50, 8]) },
    });
    same(e.vai(3), 12); same(e.due(), 42);
    same(seen[1], 3); same(seen[2], 5n); same(seen[3], 1.5);
  },
  errori_della_pagina() {
    const own = { è: "mio" };
    let what = () => { throw own; };
    const e = start(`(module (import "a" "b" (func $b (result i64))) (func (export "f") (result i64) call $b))`, { a: { b: () => what() } });
    try { e.f(); check(false, "nessun errore"); } catch (error) { same(error, own); }
    what = () => 3; throws(TypeError, () => e.f());
    what = () => 3n; same(e.f(), 3n);
  },
  fermate() {
    const e = start(`(module (memory 1) (table 1 funcref)
      (func (export "vuoto") unreachable)
      (func (export "zero") (result i32) i32.const 1 i32.const 0 i32.div_s)
      (func (export "fuori") (result i32) i32.const 65536 i32.load)
      (func (export "nulla") i32.const 0 call_indirect)
      (func $senza (export "senza_fine") call $senza))`);
    for (const name of ["vuoto", "zero", "fuori", "nulla"]) check(throws(RuntimeError, e[name]) instanceof Error, name);
    throws(RangeError, e.senza_fine);
    throws(RuntimeError, () => start("(module (func $s unreachable) (start $s))"));
  },
  una_dentro_l_altra() {
    let e;
    const imports = { a: { b: (n) => (n > 0 ? e.f(n - 1) + 1 : 0) } };
    e = start(`(module (import "a" "b" (func $b (param i32) (result i32))) (func (export "f") (param i32) (result i32) local.get 0 call $b))`, imports);
    same(e.f(100), 100);
    // Senza fine: si deve fermare con un errore, e poi funzionare ancora.
    imports.a.b = null;
    let depth = 0;
    const g = start(`(module (import "a" "b" (func $b)) (func (export "f") call $b))`, { a: { b: () => { depth++; g.f(); } } });
    let error; try { g.f(); } catch (e) { error = e; }
    check(error !== undefined && depth > 50, `profondità ${depth}`);
    same(e.f(10), 10);
  },
  memoria() {
    const e = start(`(module (memory (export "m") 1 4) (data (i32.const 8) "NOVA")
      (func (export "leggi") (param i32) (result i32) local.get 0 i32.load8_u)
      (func (export "cresci") (param i32) (result i32) local.get 0 memory.grow))`);
    const { m } = e;
    check(m instanceof Memory, "non è una memoria"); same(m.buffer, m.buffer);
    same(String.fromCharCode(...new Uint8Array(m.buffer, 8, 4)), "NOVA");
    const old = new Uint8Array(m.buffer); old[100] = 77; same(e.leggi(100), 77);
    same(e.cresci(1), 1); same(old.length, 0, "vista vecchia"); same(m.buffer.byteLength, 131072);
    same(new Uint8Array(m.buffer)[100], 77);
    const second = m.buffer; same(m.grow(0), 2); same(second.byteLength, 0); same(m.grow(2), 2);
    throws(RangeError, () => m.grow(1)); same(e.cresci(1), -1); same(m.buffer.byteLength, 262144);
    // Ceduta con `transfer`: la pagina riceve una copia, il programma tiene la sua.
    const moved = m.buffer.transfer(); new Uint8Array(moved).fill(1); same(e.leggi(100), 77);
    same(new Uint8Array(m.buffer)[100], 77);
  },
  memoria_che_cresce_mentre_la_pagina_guarda() {
    let view; const seen = [];
    const e = start(`(module (import "a" "b" (func $b)) (memory (export "m") 1)
      (func (export "f") i32.const 200 memory.grow drop i32.const 0 i32.const 9 i32.store8 call $b))`,
      { a: { b: () => { seen.push(view.length); view = new Uint8Array(e.m.buffer); seen.push(view[0]); e.m.grow(1); seen.push(view.length); } } });
    view = new Uint8Array(e.m.buffer); e.f();
    same(seen.join(), "0,9,0"); same(e.m.buffer.byteLength, 202 * 65536);
  },
  memoria_dopo_la_pulizia() {
    const views = [];
    for (let i = 0; i < 20; i++) {
      const view = new Uint8Array(start(`(module (memory (export "m") 1) (data (i32.const 0) "\\2a"))`).m.buffer);
      views.push(view);
    }
    gc(); gc();
    for (const view of views) { same(view[0], 42); view.fill(3); }
  },
  limiti() {
    throws(RangeError, () => { const all = []; for (;;) all.push(new Memory({ initial: 1000 })); });
    throws(RangeError, () => new Table({ element: "anyfunc", initial: 0xffffffff }));
    throws(TypeError, () => new Memory({ initial: 70000 })); throws(TypeError, () => new Memory({}));
    throws(TypeError, () => new Memory({ initial: 1, maximum: 2, shared: true }));
    throws(RangeError, () => new Memory({ initial: 2, maximum: 1 }));
    // La memoria della pagina è finita, ma il resto va avanti.
    same(start(`(module (func (export "f") (result i32) i32.const 1))`).f(), 1);
  },
  tabelle() {
    const table = new Table({ element: "anyfunc", initial: 2, maximum: 4 });
    const e = start(`(module (import "a" "t" (table 2 funcref)) (type $t (func (result i32)))
      (func $uno (export "uno") (result i32) i32.const 1) (elem (i32.const 1) $uno)
      (func (export "chiama") (param i32) (result i32) local.get 0 call_indirect (type $t)))`, { a: { t: table } });
    same(table.length, 2); same(table.get(0), null); same(table.get(1), e.uno); same(e.chiama(1), 1);
    table.set(0, e.uno); same(e.chiama(0), 1); table.set(0); throws(RuntimeError, () => e.chiama(0));
    throws(TypeError, () => table.set(0, () => 1)); throws(RangeError, () => table.get(2));
    same(table.grow(2, e.uno), 2); same(table.get(3), e.uno); throws(RangeError, () => table.grow(1));
    const things = new Table({ element: "externref", initial: 1 }); same(things.get(0), undefined);
    const own = {}; things.set(0, own); gc(); same(things.get(0), own);
  },
  oggetti_della_pagina() {
    const e = start(`(module (table $t (export "t") 4 externref)
      (func (export "metti") (param i32 externref) local.get 0 local.get 1 table.set $t)
      (func (export "prendi") (param i32) (result externref) local.get 0 table.get $t)
      (func (export "stesso") (param externref) (result externref) local.get 0)
      (func (export "è_nullo") (param externref) (result i32) local.get 0 ref.is_null))`);
    const values = [{ a: 1 }, "testo", Symbol("s"), undefined];
    values.forEach((value, index) => e.metti(index, value)); gc();
    values.forEach((value, index) => { same(e.prendi(index), value); same(e.t.get(index), value); });
    same(e.stesso(null), null); same(e["è_nullo"](null), 1); same(e["è_nullo"](undefined), 0);
  },
  variabili() {
    const counter = new Global({ value: "i32", mutable: true }, 5);
    const e = start(`(module (import "a" "g" (global $g (mut i32))) (import "a" "k" (global $k i64)) (import "a" "f" (global $f f64))
      (export "g" (global $g)) (global (export "c") f32 (f32.const 1.5))
      (func (export "più") global.get $g i32.const 1 i32.add global.set $g)
      (func (export "k") (result i64) global.get $k))`, { a: { g: counter, k: 7n, f: 2 } });
    e.più(); same(counter.value, 6); same(e.g, counter); counter.value = 9; e.più(); same(+counter, 10); same(e.k(), 7n);
    same(e.c.value, 1.5); throws(TypeError, () => { e.c.value = 1; });
    same(new Global({ value: "i64" }).value, 0n); same(new Global({ value: "externref" }, "x").value, "x");
    throws(TypeError, () => new Global({ value: "i33" })); throws(TypeError, () => new Global({ value: "v128" }));
  },
  collegamenti() {
    const text = `(module (import "a" "f" (func (param i32))) (import "a" "m" (memory 2)) (import "a" "g" (global i32)) (import "a" "t" (table 1 externref)))`;
    const good = () => ({ f() {}, m: new Memory({ initial: 2 }), g: 1, t: new Table({ element: "externref", initial: 1 }) });
    same(Object.keys(start(text, { a: good() })).length, 0);
    for (const [name, value] of [["f", 1], ["f", undefined], ["m", {}], ["m", new Memory({ initial: 1 })], ["g", 1n], ["g", "1"], ["g", undefined],
      ["g", new Global({ value: "i32", mutable: true })], ["t", new Table({ element: "anyfunc", initial: 1 })]]) {
      throws(LinkError, () => start(text, { a: { ...good(), [name]: value } }), `${name}: ${String(value)}`);
    }
    throws(TypeError, () => start(text)); throws(TypeError, () => start(text, {})); throws(TypeError, () => start(text, 1));
    // Una funzione di un altro programma si collega direttamente, e il tipo deve essere quello.
    const other = start(`(module (func (export "f") (param i64)))`);
    throws(LinkError, () => start(text, { a: { ...good(), f: other.f } }));
  },
  programmi() {
    const bytes = wat(`(module (import "a" "b" (func)) (func (export "f")) (memory (export "m") 1) (@custom "nota" "ciao"))`);
    const module = new Module(new Uint8Array(bytes));
    same(JSON.stringify(Module.imports(module)), '[{"module":"a","name":"b","kind":"function"}]');
    same(JSON.stringify(Module.exports(module)), '[{"name":"f","kind":"function"},{"name":"m","kind":"memory"}]');
    const [note] = Module.customSections(module, "nota"); same(String.fromCharCode(...new Uint8Array(note)), "ciao");
    same(Module.customSections(module, "altro").length, 0);
    same(WebAssembly.validate(bytes), true); same(WebAssembly.validate(new Uint8Array([0, 97, 115, 109])), false);
    throws(CompileError, () => new Module(new Uint8Array(8))); throws(TypeError, () => new Module([1])); throws(TypeError, () => new Module());
    throws(TypeError, () => new Instance({})); throws(TypeError, () => Module.imports({}));
    throws(TypeError, () => Module(bytes)); same(String(WebAssembly), "[object WebAssembly]"); same(String(module), "[object WebAssembly.Module]");
    const part = new Uint8Array(bytes.byteLength + 20); part.set(new Uint8Array(bytes), 10);
    check(new Module(part.subarray(10, 10 + bytes.byteLength)) instanceof Module, "vista");
    check(new Module(new DataView(part.buffer, 10, bytes.byteLength)) instanceof Module, "DataView");
  },
  bloccati_dalla_pagina() {
    const bytes = wat("(module)"); allow(false);
    try { throws(CompileError, () => new Module(bytes)); same(WebAssembly.validate(bytes), true); } finally { allow(true); }
  },
  vettori() {
    const e = start(`(module (func (export "f") (param v128)) (global (export "g") v128 (v128.const i32x4 1 2 3 4))
      (func (export "h") (result i32) global.get 0 i32x4.extract_lane 2))`);
    throws(TypeError, () => e.f(1)); throws(TypeError, () => e.g.value); same(e.h(), 3);
  },
  oggetto_nascosto() {
    // L'oggetto che tiene in vita la memoria non dà nulla alla pagina.
    const { buffer } = new Memory({ initial: 0 }); same(buffer.byteLength, 0);
    const [name] = Object.getOwnPropertyNames(buffer); const own = buffer[name];
    same(Reflect.ownKeys(own).length, 0); throws(TypeError, () => own()); throws(TypeError, () => structuredCloneMissing(own));
    throws(TypeError, () => { "use strict"; delete buffer[name]; });
    check(!("novaWasm" in globalThis), "oggetto rimasto");
  },
  pagina_che_cambia_tutto() {
    // Una pagina che cambia gli oggetti di base non deve far leggere altro che i propri dati.
    const saved = Array.prototype[Symbol.iterator]; const get = Map.prototype.get;
    const bytes = wat(`(module (import "a" "g" (global i32)) (memory (export "m") 1) (func (export "f") (result i32) global.get 0))`);
    Array.prototype[Symbol.iterator] = function* () { yield { valueOf: () => 1e9 }; yield -1; yield "zz"; };
    Map.prototype.get = () => undefined;
    try { for (let i = 0; i < 5; i++) { try { start.call(null, "(module)"); new Instance(new Module(bytes), { a: { g: 3 } }).exports.f(); } catch { /* Un errore va bene. */ } } }
    finally { Array.prototype[Symbol.iterator] = saved; Map.prototype.get = get; }
    // Una conversione che chiama di nuovo il programma e ne cambia la memoria.
    const e = start(`(module (memory (export "m") 1) (func (export "f") (param i32 i32) (result i32) local.get 0 local.get 1 i32.add i32.load8_u))`);
    const view = new Uint8Array(e.m.buffer); view[3] = 8;
    same(e.f({ valueOf() { e.m.grow(20); e.f(0, 0); gc(); return 1; } }, 2), 8); same(view.length, 0);
  },
};
const structuredCloneMissing = () => { throw new TypeError(); };

for (const name in prove) {
  try { prove[name](); esito.push(`${name}: bene`); } catch (error) { esito.push(`ERRORE ${name}: ${error} ${error?.stack}`); }
}
// Quanto è veloce l'interprete: si legge soltanto.
const { giri } = start(`(module (func (export "giri") (param i32) (result i32) (local i32) loop
  local.get 1 local.get 0 i32.mul i32.const 7 i32.add local.set 1
  local.get 0 i32.const 1 i32.sub local.tee 0 br_if 0 end local.get 1))`);
const began = Date.now(); giri(20000000); const wasm = Date.now() - began;
const again = Date.now(); let b = 0; for (let a = 2000000; a; a--) b = (Math.imul(b, a) + 7) | 0; const script = (Date.now() - again) * 10;
esito.push(`20 milioni di giri: ${wasm} ms, ${script} ms in JavaScript`);
esito.push("fine");
