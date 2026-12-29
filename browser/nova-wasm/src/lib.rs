//! WebAssembly per le pagine, con un interprete: nessun codice generato durante l'esecuzione.
//!
//! Il motore JavaScript ha una propria versione di WebAssembly, che genera codice eseguibile: resta spenta.
//! `interfaccia.js` offre alle pagine gli oggetti della specifica, qui ci sono le funzioni che le servono.
//! La pagina non riceve nessuna di queste funzioni, ma ogni valore che arriva da lì si controlla lo stesso.
//!
//! Tre regole tengono al sicuro la memoria:
//! - la memoria di un programma si può spostare quando cresce: il suo `ArrayBuffer` si stacca prima che torni a
//!   funzionare un programma della pagina ([`State::refresh`]);
//! - un valore non numerico (NaN) che esce da un programma ha sempre la stessa forma, perché per il motore
//!   JavaScript le altre forme sono puntatori ([`State::to_js`]);
//! - gli oggetti della pagina dati a un programma stanno in un elenco che il motore JavaScript conosce, e il
//!   programma ne riceve solo il numero ([`State::keep`]).

use std::cell::{Cell, RefCell, UnsafeCell};
use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::fmt;
use std::ptr::{self, NonNull};

use mozjs::context::{JSContext, RawJSContext};
use mozjs::conversions::{ConversionBehavior, FromJSValConvertible, ToJSValConvertible};
use mozjs::conversions::{ConversionResult, jsstr_to_string};
use mozjs::gc::{HandleObject, HandleValue, MutableHandleValue};
use mozjs::jsapi::{
    CallArgs, GCContext, GetFunctionNativeReserved, HandleValueArray, IsDetachedArrayBufferObject,
    JS_GetFunctionObject, JS_IsNativeFunction, JS_SetReservedSlot, JSCLASS_FOREGROUND_FINALIZE,
    JSCLASS_RESERVED_SLOTS_SHIFT, JSClass, JSClassOps, JSNative, JSObject, JSPROP_ENUMERATE,
    JSPROP_PERMANENT, JSPROP_READONLY, SetFunctionNativeReserved, ToBigInt64, Value,
};
use mozjs::jsval::{
    BigIntValue, BooleanValue, DoubleValue, Int32Value, NullValue, ObjectValue, PrivateValue,
    UndefinedValue,
};
use mozjs::rooted;
use mozjs::rust::IntoHandle;
use mozjs::rust::wrappers2::{
    BigIntFromInt64, DetachArrayBuffer, GetArrayLength, JS_CallFunctionValue,
    JS_ClearPendingException, JS_DefineElement, JS_DefineProperty, JS_GetElement, JS_NewObject,
    NewArrayBufferWithUserOwnedContents, NewArrayObject1, NewFunctionWithReserved, ToBigInt,
};
use mozjs::rust::{
    CompileOptionsWrapper, Handle, MutableHandle, evaluate_script, get_object_class,
};
use mozjs::typedarray::{ArrayBuffer, CreateWith};
use wasmi::errors::{ErrorKind, HostError, InstantiationError, LimiterError};
use wasmi::{
    AsContextMut, Caller, Config, Engine, Error, Extern, ExternRef, ExternType, F32, F64, Func,
    FuncType, Global, Instance, Memory, MemoryType, Module, Mutability, Nullable, Ref, RefType,
    ResourceLimiter, Store, StoreContextMut, Table, TableType, TrapCode, Val, ValType,
};

const INTERFACE: &str = include_str!("interfaccia.js");

/// La memoria di tutti i programmi di una pagina.
const MAX_MEMORY: usize = 512 << 20;
/// Le voci di tutte le tabelle di una pagina.
const MAX_ELEMENTS: usize = 4 << 20;
/// Programmi avviati, tabelle e memorie di una pagina.
const MAX_ITEMS: usize = 10_000;
/// Chiamate una dentro l'altra, e valori che possono tenere: oltre, il programma si ferma con un errore.
const MAX_CALLS: usize = 50_000;
const MAX_STACK: usize = 1 << 20;

/// Dice se la pagina può avviare programmi WebAssembly, secondo le sue regole di sicurezza (CSP).
pub type IsAllowed = fn(&mut JSContext) -> bool;

/// Aggiunge `WebAssembly` a una pagina o a un suo programma in secondo piano, prima dei loro programmi.
/// Il motore JavaScript deve trovarsi già in `global`.
pub fn define(cx: &mut JSContext, global: HandleObject, is_allowed: IsAllowed) -> bool {
    let is_done = State::define(cx, global, is_allowed).is_some();
    if !is_done {
        unsafe { JS_ClearPendingException(cx) };
    }
    is_done
}

static OPS: JSClassOps = ops(finalize::<State>);
static MODULE_OPS: JSClassOps = ops(finalize::<Module>);

/// Tiene lo stato di una pagina e, nel secondo posto, l'elenco dei suoi oggetti.
static OWNER: JSClass = class(c"NovaWasm", 2, &OPS);
static MODULE: JSClass = class(c"NovaWasmModule", 1, &MODULE_OPS);

const fn ops(finalize: unsafe extern "C" fn(*mut GCContext, *mut JSObject)) -> JSClassOps {
    JSClassOps {
        addProperty: None,
        delProperty: None,
        enumerate: None,
        newEnumerate: None,
        resolve: None,
        mayResolve: None,
        finalize: Some(finalize),
        call: None,
        construct: None,
        trace: None,
    }
}

const fn class(name: &'static CStr, slots: u32, ops: &'static JSClassOps) -> JSClass {
    JSClass {
        name: name.as_ptr(),
        flags: JSCLASS_FOREGROUND_FINALIZE | slots << JSCLASS_RESERVED_SLOTS_SHIFT,
        cOps: ops,
        spec: ptr::null(),
        ext: ptr::null(),
        oOps: ptr::null(),
    }
}

unsafe extern "C" fn finalize<T>(_: *mut GCContext, object: *mut JSObject) {
    let own = private::<T>(object);
    if !own.is_null() {
        drop(unsafe { Box::from_raw(own) });
    }
}

fn slot(object: *mut JSObject, index: u32) -> Value {
    let mut value = UndefinedValue();
    unsafe { mozjs::glue::JS_GetReservedSlot(object, index, &mut value) };
    value
}

fn private<T>(object: *mut JSObject) -> *mut T {
    let value = slot(object, 0);
    if value.is_undefined() {
        return ptr::null_mut();
    }
    value.to_private().cast_mut().cast()
}

/// Un oggetto della classe data, che tiene `own` finché serve a qualcuno.
fn hold<T>(cx: &mut JSContext, class: &'static JSClass, own: T) -> Answer<*mut JSObject> {
    let object = unsafe { JS_NewObject(cx, class) };
    if object.is_null() {
        return Err(Failure::Pending);
    }
    let own = PrivateValue(Box::into_raw(Box::new(own)).cast_const().cast());
    unsafe { JS_SetReservedSlot(object, 0, &own) };
    Ok(object)
}

enum Failure {
    /// L'errore è già quello che riceverà la pagina.
    Pending,
    Raise(&'static str, String),
}

type Answer<T> = Result<T, Failure>;

fn raise<T>(kind: &'static str, text: impl fmt::Display) -> Answer<T> {
    Err(Failure::Raise(kind, format!("WebAssembly: {text}")))
}

/// Ferma un programma quando una funzione della pagina ha dato un errore.
#[derive(Debug)]
struct PagePending;

impl fmt::Display for PagePending {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("errore di una funzione della pagina")
    }
}

impl HostError for PagePending {}

#[derive(Default)]
struct Limits {
    memory: usize,
    elements: usize,
    last: usize,
}

fn grow(total: &mut usize, last: &mut usize, current: usize, desired: usize, most: usize) -> bool {
    *last = desired.saturating_sub(current);
    let is_fine = total.saturating_add(*last) <= most;
    if is_fine {
        *total += *last;
    }
    is_fine
}

impl ResourceLimiter for Limits {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> Result<bool, LimiterError> {
        let is_fine = maximum.is_none_or(|maximum| desired <= maximum);
        let (total, last) = (&mut self.memory, &mut self.last);
        Ok(is_fine && grow(total, last, current, desired, MAX_MEMORY))
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> Result<bool, LimiterError> {
        let is_fine = maximum.is_none_or(|maximum| desired <= maximum);
        let (total, last) = (&mut self.elements, &mut self.last);
        Ok(is_fine && grow(total, last, current, desired, MAX_ELEMENTS))
    }

    fn instances(&self) -> usize {
        MAX_ITEMS
    }

    fn tables(&self) -> usize {
        MAX_ITEMS
    }

    fn memories(&self) -> usize {
        MAX_ITEMS
    }
}

struct Data {
    /// Lo stato che contiene questi stessi dati: vive quanto loro.
    state: *const State,
    limits: Limits,
}

/// Una memoria e, se la pagina l'ha chiesto, il suo `ArrayBuffer`.
struct Kept {
    memory: Memory,
    /// Il posto dell'`ArrayBuffer` nell'elenco degli oggetti.
    root: Option<u32>,
    /// Dove si trovava la memoria quando è stato fatto.
    place: (*mut u8, usize),
}

/// Gli oggetti di un tipo, ciascuno con un numero: lo stesso oggetto ha sempre lo stesso numero.
struct Numbered<T> {
    items: Vec<T>,
    numbers: HashMap<u64, u32>,
}

impl<T> Default for Numbered<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            numbers: HashMap::new(),
        }
    }
}

impl<T> Numbered<T> {
    fn add(&mut self, key: u64, make: impl FnOnce() -> T) -> u32 {
        *self.numbers.entry(key).or_insert_with(|| {
            self.items.push(make());
            self.items.len() as u32 - 1
        })
    }
}

/// `wasmi` non dice se due riferimenti indicano lo stesso oggetto: i loro byte sì.
/// Se un giorno cambiassero misura, qui non si compilerebbe più.
macro_rules! key {
    ($item:expr, $kind:ty) => {{
        let item: $kind = $item;
        unsafe { std::mem::transmute::<$kind, u64>(item) }
    }};
}

struct Exported {
    func: Func,
    ty: FuncType,
    /// Il posto della funzione JavaScript nell'elenco degli oggetti.
    root: u32,
}

/// Tutto ciò che riguarda WebAssembly in una pagina.
struct State {
    /// Si usa solo con [`State::with`].
    store: UnsafeCell<Store<Data>>,
    /// I programmi in funzione che hanno chiamato la pagina, dal primo all'ultimo.
    callers: RefCell<Vec<*mut Caller<'static, Data>>>,
    /// L'oggetto che tiene questo stato, finché una delle funzioni qui sotto è in funzione.
    owner: Cell<Option<mozjs::jsapi::HandleObject>>,
    is_allowed: IsAllowed,
    /// Quanti oggetti ci sono nell'elenco.
    roots: Cell<u32>,
    functions: RefCell<Numbered<Exported>>,
    memories: RefCell<Numbered<Kept>>,
    tables: RefCell<Numbered<Table>>,
    globals: RefCell<Numbered<Global>>,
}

/// I primi due oggetti dell'elenco: le funzioni di `interfaccia.js` che danno un errore e leggono una serie.
const THROW: u32 = 0;
const LIST: u32 = 1;

impl State {
    fn new(is_allowed: IsAllowed) -> Self {
        let mut config = Config::default();
        config
            .set_max_recursion_depth(MAX_CALLS)
            .set_max_stack_height(MAX_STACK)
            .wasm_custom_page_sizes(false)
            .wasm_wide_arithmetic(false);
        let data = Data {
            state: ptr::null(),
            limits: Limits::default(),
        };
        let mut store = Store::new(&Engine::new(&config), data);
        store.limiter(|data| &mut data.limits);
        Self {
            store: UnsafeCell::new(store),
            callers: RefCell::default(),
            owner: Cell::new(None),
            is_allowed,
            roots: Cell::new(0),
            functions: RefCell::default(),
            memories: RefCell::default(),
            tables: RefCell::default(),
            globals: RefCell::default(),
        }
    }

    fn define(cx: &mut JSContext, global: HandleObject, is_allowed: IsAllowed) -> Option<()> {
        rooted!(&in(cx) let owner = hold(cx, &OWNER, State::new(is_allowed)).ok()?);
        let state = private::<State>(owner.get());
        unsafe { (*(*state).store.get()).data_mut().state = state };
        rooted!(&in(cx) let roots = unsafe { NewArrayObject1(cx, 0) });
        if roots.is_null() {
            return None;
        }
        unsafe { JS_SetReservedSlot(owner.get(), 1, &ObjectValue(roots.get())) };

        rooted!(&in(cx) let native = unsafe { JS_NewObject(cx, &NATIVE) });
        if native.is_null() {
            return None;
        }
        for (index, (name, _)) in OPERATIONS.iter().enumerate() {
            let operation = function(cx, Some(operate), 0, name, owner.handle(), index as i32);
            rooted!(&in(cx) let operation = ObjectValue(operation.ok()?));
            let is_done = unsafe {
                JS_DefineProperty(cx, native.handle(), name.as_ptr(), operation.handle(), 0)
            };
            is_done.then_some(())?;
        }

        rooted!(&in(cx) let mut interface = UndefinedValue());
        let options = CompileOptionsWrapper::new(cx, c"nova:webassembly".to_owned(), 1);
        evaluate_script(cx, global, INTERFACE, interface.handle_mut(), options).ok()?;
        rooted!(&in(cx) let native = ObjectValue(native.get()));
        rooted!(&in(cx) let mut nothing = UndefinedValue());
        let arguments = HandleValueArray::from(native.handle().into_handle());
        let is_done = unsafe {
            let result = nothing.handle_mut();
            JS_CallFunctionValue(cx, global, interface.handle(), &arguments, result)
        };
        is_done.then_some(())
    }

    /// Usa i programmi, anche quando uno di loro è in funzione e aspetta una risposta dalla pagina.
    ///
    /// Dentro `run` la pagina non riceve mai il controllo, se non da [`State::import`], che passa di qui.
    fn with<R>(&self, run: impl FnOnce(StoreContextMut<'_, Data>) -> R) -> R {
        let caller = self.callers.borrow().last().copied();
        match caller {
            // Chi è in funzione ha prestato i programmi a questa chiamata, fino alla sua risposta.
            Some(caller) => run(unsafe { &mut *caller }.as_context_mut()),
            None => run(unsafe { &mut *self.store.get() }.as_context_mut()),
        }
    }

    // Gli oggetti della pagina.

    fn roots(&self) -> *mut JSObject {
        let owner = self.owner.get().expect("nessuna funzione in corso");
        slot(owner.get(), 1).to_object()
    }

    /// Conserva un valore finché vive la pagina, e ne dà il numero.
    fn keep(&self, cx: &mut JSContext, value: HandleValue) -> Answer<u32> {
        let index = self.roots.get();
        self.place(cx, index, value)?;
        self.roots.set(index + 1);
        Ok(index)
    }

    fn place(&self, cx: &mut JSContext, index: u32, value: HandleValue) -> Answer<()> {
        rooted!(&in(cx) let roots = self.roots());
        element(cx, roots.handle(), index, value)
    }

    fn kept(&self, cx: &mut JSContext, index: u32, result: MutableHandleValue) -> Answer<()> {
        rooted!(&in(cx) let roots = self.roots());
        let is_done = unsafe { JS_GetElement(cx, roots.handle(), index, result) };
        done(is_done)
    }

    // Gli `ArrayBuffer` delle memorie.

    /// Stacca gli `ArrayBuffer` delle memorie che si sono spostate o sono cresciute.
    /// Va chiamata ogni volta che un programma si ferma, prima che la pagina riprenda.
    fn refresh(&self, cx: &mut JSContext) {
        let count = self.memories.borrow().items.len();
        for index in 0..count {
            let (memory, place, root) = {
                let memories = self.memories.borrow();
                let kept = &memories.items[index];
                (kept.memory, kept.place, kept.root)
            };
            if root.is_some() && self.with(|store| place_of(&memory, &store)) != place {
                self.detach(cx, index);
            }
        }
    }

    fn detach(&self, cx: &mut JSContext, index: usize) {
        let Some(root) = self.memories.borrow().items[index].root else {
            return;
        };
        rooted!(&in(cx) let mut buffer = UndefinedValue());
        let is_found = self.kept(cx, root, buffer.handle_mut()).is_ok();
        let is_detached = is_found && buffer.is_object() && {
            rooted!(&in(cx) let buffer = buffer.to_object());
            unsafe {
                IsDetachedArrayBufferObject(buffer.get()) || DetachArrayBuffer(cx, buffer.handle())
            }
        };
        if !is_detached {
            // La pagina leggerebbe una memoria che non è più del programma: meglio fermare il motore.
            eprintln!("WebAssembly: impossibile staccare un ArrayBuffer");
            std::process::abort();
        }
        self.memories.borrow_mut().items[index].root = None;
        let _ = self.place(cx, root, HandleValue::undefined());
        unsafe { JS_ClearPendingException(cx) };
    }

    fn buffer(&self, cx: &mut JSContext, index: usize, result: MutableHandleValue) -> Answer<()> {
        let mut result = result;
        let (memory, root) = {
            let memories = self.memories.borrow();
            let kept = memories.items.get(index).ok_or_else(unknown)?;
            (kept.memory, kept.root)
        };
        if let Some(root) = root {
            self.kept(cx, root, result.reborrow())?;
            // La pagina lo può aver ceduto a un altro programma, che ne ha ricevuto una copia.
            if result.is_object() && !unsafe { IsDetachedArrayBufferObject(result.to_object()) } {
                return Ok(());
            }
        }
        let place = self.with(|store| place_of(&memory, &store));
        rooted!(&in(cx) let buffer = unsafe {
            NewArrayBufferWithUserOwnedContents(cx, place.1, place.0.cast())
        });
        if buffer.is_null() {
            return Err(Failure::Pending);
        }
        // Finché esiste l'`ArrayBuffer` deve esistere anche la memoria.
        rooted!(&in(cx) let owner = ObjectValue(self.owner.get().ok_or_else(unknown)?.get()));
        let flags = u32::from(JSPROP_PERMANENT | JSPROP_READONLY);
        let is_done = unsafe {
            let name = c"novaMemory".as_ptr();
            JS_DefineProperty(cx, buffer.handle(), name, owner.handle(), flags)
        };
        done(is_done)?;
        result.set(ObjectValue(buffer.get()));
        let root = match root {
            Some(root) => self.place(cx, root, result.handle()).map(|()| root)?,
            None => self.keep(cx, result.handle())?,
        };
        let kept = &mut self.memories.borrow_mut().items[index];
        (kept.root, kept.place) = (Some(root), place);
        Ok(())
    }

    // I valori, da una parte all'altra.

    fn to_js(&self, cx: &mut JSContext, value: &Val, result: MutableHandleValue) -> Answer<()> {
        let mut result = result;
        // Una sola forma di NaN: le altre, per il motore JavaScript, possono sembrare puntatori.
        let number = |number: f64| DoubleValue(if number.is_nan() { f64::NAN } else { number });
        result.set(match value {
            Val::I32(value) => Int32Value(*value),
            Val::I64(value) => {
                let value = unsafe { BigIntFromInt64(cx, *value).as_ref() };
                BigIntValue(value.ok_or(Failure::Pending)?)
            }
            Val::F32(value) => number(value.to_float().into()),
            Val::F64(value) => number(value.to_float()),
            Val::FuncRef(Nullable::Val(func)) => ObjectValue(self.function(cx, *func)?),
            Val::ExternRef(Nullable::Val(value)) => {
                let index = self.with(|store| value.data(&store).downcast_ref::<u32>().copied());
                return self.kept(cx, index.ok_or_else(unknown)?, result);
            }
            Val::FuncRef(Nullable::Null) | Val::ExternRef(Nullable::Null) => NullValue(),
            Val::V128(_) => return vector(),
        });
        Ok(())
    }

    /// Può far funzionare programmi della pagina, quindi non va mai chiamata dentro [`State::with`].
    fn to_wasm(&self, cx: &mut JSContext, value: HandleValue, ty: ValType) -> Answer<Val> {
        Ok(match ty {
            ValType::I32 => Val::I32(convert(cx, value, ConversionBehavior::Default)?),
            ValType::I64 => {
                let number = unsafe { ToBigInt(cx, value) };
                if number.is_null() {
                    return Err(Failure::Pending);
                }
                Val::I64(unsafe { ToBigInt64(number) })
            }
            ValType::F32 => Val::F32(F32::from_float(convert::<f64>(cx, value, ())? as f32)),
            ValType::F64 => Val::F64(F64::from_float(convert(cx, value, ())?)),
            ValType::V128 => return vector(),
            ValType::FuncRef if value.is_null() => Val::FuncRef(Nullable::Null),
            ValType::ExternRef if value.is_null() => Val::ExternRef(Nullable::Null),
            ValType::FuncRef => match self.exported(value) {
                Some(func) => func.into(),
                None => return raise("type", "serve una funzione di un programma WebAssembly"),
            },
            ValType::ExternRef => {
                let index = self.keep(cx, value)?;
                self.with(|store| ExternRef::new(store, index)).into()
            }
        })
    }

    fn to_ref(&self, cx: &mut JSContext, value: HandleValue, ty: RefType) -> Answer<Ref> {
        let ty = match ty {
            RefType::Func => ValType::FuncRef,
            RefType::Extern => ValType::ExternRef,
        };
        Ok(match self.to_wasm(cx, value, ty)? {
            Val::FuncRef(value) => Ref::Func(value),
            Val::ExternRef(value) => Ref::Extern(value),
            _ => return Err(unknown()),
        })
    }

    /// La funzione WebAssembly dietro a una funzione JavaScript, se è una di quelle fatte qui.
    fn exported(&self, value: HandleValue) -> Option<Func> {
        let object = value.is_object().then(|| value.to_object())?;
        if !unsafe { JS_IsNativeFunction(object, Some(call)) } {
            return None;
        }
        let owner = unsafe { *GetFunctionNativeReserved(object, 0) }.to_object();
        if !ptr::eq(private::<State>(owner), self) {
            return None;
        }
        let number = unsafe { *GetFunctionNativeReserved(object, 1) }.to_int32();
        Some(self.functions.borrow().items.get(number as usize)?.func)
    }

    /// La funzione JavaScript che chiama una funzione WebAssembly: sempre la stessa.
    fn function(&self, cx: &mut JSContext, func: Func) -> Answer<*mut JSObject> {
        let key = key!(func, Func);
        let number = self.functions.borrow().numbers.get(&key).copied();
        if let Some(number) = number {
            let root = self.functions.borrow().items[number as usize].root;
            rooted!(&in(cx) let mut object = UndefinedValue());
            self.kept(cx, root, object.handle_mut())?;
            return Ok(object.to_object());
        }
        let number = self.functions.borrow().items.len();
        let ty = self.with(|store| func.ty(&store));
        let name = CString::new(number.to_string()).map_err(|_| unknown())?;
        let owner = self.owner.get().ok_or_else(unknown)?;
        let owner = unsafe { Handle::from_raw(owner) };
        let count = ty.params().len() as u32;
        let object = function(cx, Some(call), count, &name, owner, number as i32)?;
        rooted!(&in(cx) let object = ObjectValue(object));
        let root = self.keep(cx, object.handle())?;
        let make = || Exported { func, ty, root };
        self.functions.borrow_mut().add(key, make);
        Ok(object.to_object())
    }

    // Le chiamate.

    /// La pagina chiama una funzione WebAssembly.
    fn call(
        &self,
        cx: &mut JSContext,
        number: i32,
        arguments: &Arguments,
        result: MutableHandleValue,
    ) -> Answer<()> {
        let (func, ty) = {
            let functions = self.functions.borrow();
            let function = functions.items.get(number as usize).ok_or_else(unknown)?;
            (function.func, function.ty.clone())
        };
        if ty
            .params()
            .iter()
            .chain(ty.results())
            .any(|ty| *ty == ValType::V128)
        {
            return vector();
        }
        let mut inputs = Vec::with_capacity(ty.params().len());
        for (index, ty) in ty.params().iter().enumerate() {
            inputs.push(self.to_wasm(cx, arguments.value(index as u32), *ty)?);
        }
        let mut outputs: Vec<Val> = ty
            .results()
            .iter()
            .map(|ty| Val::default_for_ty(*ty))
            .collect();
        let end = self.with(|store| func.call(store, &inputs, &mut outputs));
        self.refresh(cx);
        end.or_else(|error| failed(&error, "run"))?;
        match outputs.as_slice() {
            [] => Ok(()),
            [value] => self.to_js(cx, value, result),
            values => {
                let mut result = result;
                rooted!(&in(cx) let list = list(cx, values.len())?);
                for (index, value) in values.iter().enumerate() {
                    rooted!(&in(cx) let mut item = UndefinedValue());
                    self.to_js(cx, value, item.handle_mut())?;
                    element(cx, list.handle(), index as u32, item.handle())?;
                }
                result.set(ObjectValue(list.get()));
                Ok(())
            }
        }
    }

    /// Un programma chiama una funzione della pagina, la numero `root` dell'elenco.
    fn import(
        &self,
        cx: &mut JSContext,
        root: u32,
        ty: &FuncType,
        inputs: &[Val],
        outputs: &mut [Val],
    ) -> Answer<()> {
        if ty
            .params()
            .iter()
            .chain(ty.results())
            .any(|ty| *ty == ValType::V128)
        {
            return vector();
        }
        rooted!(&in(cx) let mut function = UndefinedValue());
        self.kept(cx, root, function.handle_mut())?;
        rooted!(&in(cx) let mut arguments = vec![UndefinedValue(); inputs.len()]);
        for (index, input) in inputs.iter().enumerate() {
            rooted!(&in(cx) let mut value = UndefinedValue());
            self.to_js(cx, input, value.handle_mut())?;
            arguments.set_index(index, value.get());
        }
        rooted!(&in(cx) let mut result = UndefinedValue());
        invoke(cx, function.handle(), &arguments, result.handle_mut())?;
        match outputs {
            [] => Ok(()),
            [output] => {
                *output = self.to_wasm(cx, result.handle(), ty.results()[0])?;
                Ok(())
            }
            outputs => {
                if !result.is_object() {
                    return raise("type", "la funzione deve dare una serie di valori");
                }
                self.kept(cx, LIST, function.handle_mut())?;
                rooted!(&in(cx) let arguments = vec![result.get()]);
                invoke(cx, function.handle(), &arguments, result.handle_mut())?;
                let values = items(cx, result.handle())?;
                if values != outputs.len() as u32 {
                    return raise("type", "la funzione ha dato un numero di valori sbagliato");
                }
                rooted!(&in(cx) let list = result.to_object());
                for (index, output) in outputs.iter_mut().enumerate() {
                    rooted!(&in(cx) let mut item = UndefinedValue());
                    get(cx, list.handle(), index as u32, item.handle_mut())?;
                    *output = self.to_wasm(cx, item.handle(), ty.results()[index])?;
                }
                Ok(())
            }
        }
    }

    /// Dà alla pagina l'errore di una delle funzioni qui sopra.
    fn fail(&self, cx: &mut JSContext, failure: Failure) {
        let Failure::Raise(kind, text) = failure else {
            return;
        };
        rooted!(&in(cx) let mut throw = UndefinedValue());
        if self.kept(cx, THROW, throw.handle_mut()).is_err() {
            return;
        }
        rooted!(&in(cx) let mut arguments = vec![UndefinedValue(); 2]);
        for (index, text) in [kind, &text].into_iter().enumerate() {
            rooted!(&in(cx) let mut value = UndefinedValue());
            text.to_jsval(cx, value.handle_mut());
            arguments.set_index(index, value.get());
        }
        rooted!(&in(cx) let mut nothing = UndefinedValue());
        let _ = invoke(cx, throw.handle(), &arguments, nothing.handle_mut());
    }

    // L'avvio di un programma.

    fn instantiate(
        &self,
        cx: &mut JSContext,
        module: &Module,
        values: HandleValue,
        result: MutableHandleValue,
    ) -> Answer<()> {
        let mut result = result;
        if items(cx, values)? as usize != module.imports().len() {
            return Err(unknown());
        }
        rooted!(&in(cx) let values = values.to_object());
        let mut imports = Vec::new();
        for (index, import) in module.imports().enumerate() {
            rooted!(&in(cx) let mut value = UndefinedValue());
            get(cx, values.handle(), index as u32, value.handle_mut())?;
            let import = self.link(cx, import.ty(), value.handle());
            imports.push(import.map_err(|failure| match failure {
                Failure::Raise(_, text) => Failure::Raise("link", text),
                Failure::Pending => Failure::Pending,
            })?);
        }
        let instance = self.with(|store| Instance::new(store, module, &imports));
        self.refresh(cx);
        let instance = instance.or_else(|error| failed(&error, "link"))?;

        let count = module.exports().count();
        rooted!(&in(cx) let exports = list(cx, count)?);
        for (index, export) in module.exports().enumerate() {
            let name = export.name();
            let found = self.with(|store| instance.get_export(&store, name));
            rooted!(&in(cx) let export = list(cx, 3)?);
            rooted!(&in(cx) let mut value = UndefinedValue());
            name.to_jsval(cx, value.handle_mut());
            element(cx, export.handle(), 0, value.handle())?;
            let kind = match found.ok_or_else(unknown)? {
                Extern::Func(func) => {
                    value.set(ObjectValue(self.function(cx, func)?));
                    "function"
                }
                Extern::Memory(memory) => {
                    value.set(Int32Value(self.memory(memory) as i32));
                    "memory"
                }
                Extern::Table(table) => {
                    let number = self.tables.borrow_mut().add(key!(table, Table), || table);
                    value.set(Int32Value(number as i32));
                    "table"
                }
                Extern::Global(global) => {
                    let number = self
                        .globals
                        .borrow_mut()
                        .add(key!(global, Global), || global);
                    value.set(Int32Value(number as i32));
                    "global"
                }
            };
            element(cx, export.handle(), 2, value.handle())?;
            kind.to_jsval(cx, value.handle_mut());
            element(cx, export.handle(), 1, value.handle())?;
            value.set(ObjectValue(export.get()));
            element(cx, exports.handle(), index as u32, value.handle())?;
        }
        result.set(ObjectValue(exports.get()));
        Ok(())
    }

    fn memory(&self, memory: Memory) -> u32 {
        self.memories
            .borrow_mut()
            .add(key!(memory, Memory), || Kept {
                memory,
                root: None,
                place: (ptr::null_mut(), 0),
            })
    }

    /// Una funzione arriva com'è, il resto come `[numero, valore]`: il numero manca se non è un oggetto di qui.
    fn link(&self, cx: &mut JSContext, ty: &ExternType, value: HandleValue) -> Answer<Extern> {
        if let ExternType::Func(ty) = ty {
            if let Some(func) = self.exported(value) {
                return Ok(func.into());
            }
            let root = self.keep(cx, value)?;
            let own = ty.clone();
            let import = move |caller: Caller<'_, Data>, inputs: &[Val], outputs: &mut [Val]| {
                import(caller, root, &own, inputs, outputs)
            };
            return Ok(self
                .with(|store| Func::new(store, ty.clone(), import))
                .into());
        }
        if !value.is_object() {
            return Err(unknown());
        }
        rooted!(&in(cx) let pair = value.to_object());
        rooted!(&in(cx) let mut item = UndefinedValue());
        get(cx, pair.handle(), 0, item.handle_mut())?;
        let number = item.is_int32().then(|| item.to_int32() as usize);
        let found = match (ty, number) {
            (ExternType::Global(ty), None) => {
                get(cx, pair.handle(), 1, item.handle_mut())?;
                let is_right = match ty.content() {
                    ValType::I64 => item.is_bigint(),
                    ValType::I32 | ValType::F32 | ValType::F64 => item.is_number(),
                    ValType::V128 => false,
                    ValType::FuncRef | ValType::ExternRef => true,
                };
                if !is_right || ty.mutability().is_mut() {
                    return raise("link", "variabile importata di un tipo sbagliato");
                }
                let value = self.to_wasm(cx, item.handle(), ty.content())?;
                Some(
                    self.with(|store| Global::new(store, value, Mutability::Const))
                        .into(),
                )
            }
            (ExternType::Global(_), Some(number)) => self
                .globals
                .borrow()
                .items
                .get(number)
                .map(|global| (*global).into()),
            (ExternType::Table(_), Some(number)) => self
                .tables
                .borrow()
                .items
                .get(number)
                .map(|table| (*table).into()),
            (ExternType::Memory(_), Some(number)) => self
                .memories
                .borrow()
                .items
                .get(number)
                .map(|kept| kept.memory.into()),
            _ => None,
        };
        found.ok_or_else(unknown)
    }
}

/// Un valore che `interfaccia.js` non dà mai.
fn unknown() -> Failure {
    Failure::Raise("type", "WebAssembly: valore non valido".to_owned())
}

fn vector<T>() -> Answer<T> {
    raise("type", "un valore v128 non può passare alla pagina")
}

fn done(is_done: bool) -> Answer<()> {
    is_done.then_some(()).ok_or(Failure::Pending)
}

/// L'errore di un programma. `other` è il tipo di quelli che non ne hanno uno proprio.
fn failed<T>(error: &Error, other: &'static str) -> Answer<T> {
    let kind = match error.kind() {
        ErrorKind::Host(_) => return Err(Failure::Pending),
        ErrorKind::TrapCode(TrapCode::StackOverflow) => "range",
        ErrorKind::TrapCode(_) => "run",
        ErrorKind::Memory(_) | ErrorKind::Table(_) => "range",
        ErrorKind::Instantiation(
            InstantiationError::FailedToInstantiateMemory(_)
            | InstantiationError::FailedToInstantiateTable(_)
            | InstantiationError::TooManyInstances
            | InstantiationError::TooManyMemories
            | InstantiationError::TooManyTables,
        ) => "range",
        _ => other,
    };
    raise(kind, error)
}

fn place_of(memory: &Memory, store: &StoreContextMut<'_, Data>) -> (*mut u8, usize) {
    (memory.data_ptr(store), memory.data_size(store))
}

fn convert<T: FromJSValConvertible>(
    cx: &mut JSContext,
    value: HandleValue,
    how: T::Config,
) -> Answer<T> {
    match T::from_jsval(cx, value, how) {
        Ok(ConversionResult::Success(value)) => Ok(value),
        Ok(ConversionResult::Failure(text)) => raise("type", text.to_string_lossy()),
        Err(()) => Err(Failure::Pending),
    }
}

fn list(cx: &mut JSContext, length: usize) -> Answer<*mut JSObject> {
    let list = unsafe { NewArrayObject1(cx, length) };
    if list.is_null() {
        Err(Failure::Pending)
    } else {
        Ok(list)
    }
}

fn element(cx: &mut JSContext, list: HandleObject, index: u32, value: HandleValue) -> Answer<()> {
    let flags = u32::from(JSPROP_ENUMERATE);
    done(unsafe { JS_DefineElement(cx, list, index, value, flags) })
}

fn get(
    cx: &mut JSContext,
    list: HandleObject,
    index: u32,
    result: MutableHandleValue,
) -> Answer<()> {
    done(unsafe { JS_GetElement(cx, list, index, result) })
}

fn table_of_texts(
    cx: &mut JSContext,
    rows: &[Vec<&str>],
    result: MutableHandleValue,
) -> Answer<()> {
    let mut result = result;
    rooted!(&in(cx) let table = list(cx, rows.len())?);
    for (index, row) in rows.iter().enumerate() {
        rooted!(&in(cx) let texts = list(cx, row.len())?);
        rooted!(&in(cx) let mut value = UndefinedValue());
        for (index, text) in row.iter().enumerate() {
            text.to_jsval(cx, value.handle_mut());
            element(cx, texts.handle(), index as u32, value.handle())?;
        }
        value.set(ObjectValue(texts.get()));
        element(cx, table.handle(), index as u32, value.handle())?;
    }
    result.set(ObjectValue(table.get()));
    Ok(())
}

/// Quanti valori ha una serie.
fn items(cx: &mut JSContext, value: HandleValue) -> Answer<u32> {
    if !value.is_object() {
        return Err(unknown());
    }
    rooted!(&in(cx) let object = value.to_object());
    let mut length = 0;
    done(unsafe { GetArrayLength(cx, object.handle(), &mut length) })?;
    Ok(length)
}

/// Chiama una funzione della pagina. `arguments` deve essere conosciuto dal motore JavaScript.
fn invoke(
    cx: &mut JSContext,
    function: HandleValue,
    arguments: &[Value],
    result: MutableHandleValue,
) -> Answer<()> {
    let arguments = HandleValueArray {
        length_: arguments.len(),
        elements_: arguments.as_ptr(),
    };
    let this = HandleObject::null();
    done(unsafe { JS_CallFunctionValue(cx, this, function, &arguments, result) })
}

/// Una funzione JavaScript che conosce l'oggetto dello stato e un numero.
fn function(
    cx: &mut JSContext,
    native: JSNative,
    count: u32,
    name: &CStr,
    owner: HandleObject,
    number: i32,
) -> Answer<*mut JSObject> {
    let function = unsafe { NewFunctionWithReserved(cx, native, count, 0, name.as_ptr()) };
    if function.is_null() {
        return Err(Failure::Pending);
    }
    let object = unsafe { JS_GetFunctionObject(function) };
    unsafe {
        SetFunctionNativeReserved(object, 0, &ObjectValue(owner.get()));
        SetFunctionNativeReserved(object, 1, &Int32Value(number));
    }
    Ok(object)
}

struct Arguments(CallArgs);

impl Arguments {
    fn value(&self, index: u32) -> HandleValue<'_> {
        unsafe { Handle::from_raw(self.0.get(index)) }
    }

    fn result(&self) -> MutableHandleValue<'_> {
        unsafe { MutableHandle::from_raw(self.0.rval()) }
    }

    /// Un numero intero non negativo, già controllato da `interfaccia.js`.
    fn number(&self, index: u32) -> Answer<u32> {
        let value = self.value(index);
        let number = if value.is_number() {
            value.to_number()
        } else {
            -1.0
        };
        let is_whole = number >= 0.0 && number <= f64::from(u32::MAX) && number.fract() == 0.0;
        is_whole.then_some(number as u32).ok_or_else(unknown)
    }

    fn maybe_number(&self, index: u32) -> Answer<Option<u32>> {
        if self.value(index).is_undefined() {
            return Ok(None);
        }
        self.number(index).map(Some)
    }

    fn is_true(&self, index: u32) -> bool {
        let value = self.value(index);
        value.is_boolean() && value.to_boolean()
    }

    fn text(&self, cx: &JSContext, index: u32) -> Answer<String> {
        let value = self.value(index);
        let text = value.is_string().then(|| NonNull::new(value.to_string()));
        let text = text.flatten().ok_or_else(unknown)?;
        Ok(unsafe { jsstr_to_string(cx, text) })
    }

    /// Una copia della parte di `ArrayBuffer` indicata da tre valori: la pagina la può cambiare subito dopo.
    fn bytes(&self) -> Answer<Vec<u8>> {
        let value = self.value(0);
        let object = value.is_object().then(|| value.to_object());
        let buffer = object.and_then(|object| ArrayBuffer::from(object).ok());
        let mut bytes = buffer
            .and_then(|buffer| buffer.to_vec())
            .ok_or_else(unknown)?;
        let (start, length) = (self.number(1)? as usize, self.number(2)? as usize);
        bytes.truncate(start.saturating_add(length));
        Ok(bytes.split_off(start.min(bytes.len())))
    }

    fn module(&self) -> Answer<Module> {
        let value = self.value(0);
        let object = value.is_object().then(|| value.to_object());
        let object = object
            .filter(|object| ptr::eq(unsafe { get_object_class(*object) }, &raw const MODULE));
        let module = object.map(private::<Module>).ok_or_else(unknown)?;
        unsafe { module.as_ref() }.cloned().ok_or_else(unknown)
    }
}

/// Prepara una chiamata dalla pagina: lo stato, il numero della funzione e i valori.
unsafe fn enter(
    cx: *mut RawJSContext,
    count: u32,
    values: *mut Value,
    run: fn(&State, &mut JSContext, i32, &Arguments) -> Answer<()>,
) -> bool {
    let Some(cx) = NonNull::new(cx) else {
        return false;
    };
    let mut cx = unsafe { JSContext::from_ptr(cx) };
    let cx = &mut cx;
    let arguments = Arguments(unsafe { CallArgs::from_vp(values, count) });
    let callee = arguments.0.callee();
    let number = unsafe { *GetFunctionNativeReserved(callee, 1) }.to_int32();
    rooted!(&in(cx) let owner = unsafe { *GetFunctionNativeReserved(callee, 0) }.to_object());
    arguments.result().set(UndefinedValue());

    // `owner` tiene in vita lo stato fino alla fine della chiamata, e ne segue gli spostamenti.
    let state = unsafe { &*private::<State>(owner.get()) };
    let previous = state.owner.replace(Some(owner.handle().into_handle()));
    let answer = run(state, cx, number, &arguments);
    let is_done = answer.is_ok();
    if let Err(failure) = answer {
        state.fail(cx, failure);
    }
    state.owner.set(previous);
    is_done
}

unsafe extern "C" fn call(cx: *mut RawJSContext, count: u32, values: *mut Value) -> bool {
    let run = |state: &State, cx: &mut JSContext, number: i32, arguments: &Arguments| {
        state.call(cx, number, arguments, arguments.result())
    };
    unsafe { enter(cx, count, values, run) }
}

unsafe extern "C" fn operate(cx: *mut RawJSContext, count: u32, values: *mut Value) -> bool {
    let run = |state: &State, cx: &mut JSContext, number: i32, arguments: &Arguments| {
        let operation = OPERATIONS.get(number as usize).ok_or_else(unknown)?;
        operation.1(state, cx, arguments)
    };
    unsafe { enter(cx, count, values, run) }
}

/// Un programma chiama una funzione della pagina.
fn import(
    mut caller: Caller<'_, Data>,
    root: u32,
    ty: &FuncType,
    inputs: &[Val],
    outputs: &mut [Val],
) -> Result<(), Error> {
    let state = unsafe { &*caller.data().state };
    let cx = mozjs::rust::Runtime::get().expect("nessun motore JavaScript");
    let mut cx = unsafe { JSContext::from_ptr(cx) };
    // Da qui alla risposta `caller` si usa solo passando da `State::with`.
    let own = (&raw mut caller).cast::<Caller<'static, Data>>();
    state.callers.borrow_mut().push(own);
    state.refresh(&mut cx);
    let answer = state.import(&mut cx, root, ty, inputs, outputs);
    let answer = answer.map_err(|failure| {
        state.fail(&mut cx, failure);
        Error::host(PagePending)
    });
    state.callers.borrow_mut().pop();
    answer
}

static NATIVE: JSClass = JSClass {
    name: c"Object".as_ptr(),
    flags: 0,
    cOps: ptr::null(),
    spec: ptr::null(),
    ext: ptr::null(),
    oOps: ptr::null(),
};

type Operation = fn(&State, &mut JSContext, &Arguments) -> Answer<()>;

/// Le funzioni di `native` in `interfaccia.js`.
static OPERATIONS: [(&CStr, Operation); 19] = [
    (c"setup", |state, cx, arguments| {
        // I primi due posti dell'elenco: vedere `THROW` e `LIST`.
        if state.roots.get() != 0 {
            return Err(unknown());
        }
        state.keep(cx, arguments.value(0))?;
        state.keep(cx, arguments.value(1)).map(drop)
    }),
    (c"isAllowed", |state, cx, arguments| {
        let is_allowed = (state.is_allowed)(cx);
        arguments.result().set(BooleanValue(is_allowed));
        Ok(())
    }),
    (c"compile", |state, cx, arguments| {
        let bytes = arguments.bytes()?;
        let module = state.with(|store| Module::new(store.engine(), &bytes));
        let module = module.or_else(|error| raise("compile", error))?;
        let module = hold(cx, &MODULE, module)?;
        arguments.result().set(ObjectValue(module));
        Ok(())
    }),
    (c"validate", |state, _, arguments| {
        let bytes = arguments.bytes()?;
        let is_valid = state.with(|store| Module::validate(store.engine(), &bytes).is_ok());
        arguments.result().set(BooleanValue(is_valid));
        Ok(())
    }),
    (c"imports", |_, cx, arguments| {
        let module = arguments.module()?;
        let imports = module.imports();
        let imports = imports.map(|import| vec![import.module(), import.name(), kind(import.ty())]);
        table_of_texts(cx, &imports.collect::<Vec<_>>(), arguments.result())
    }),
    (c"exports", |_, cx, arguments| {
        let module = arguments.module()?;
        let exports = module
            .exports()
            .map(|export| vec![export.name(), kind(export.ty())]);
        table_of_texts(cx, &exports.collect::<Vec<_>>(), arguments.result())
    }),
    (c"sections", |_, cx, arguments| {
        let module = arguments.module()?;
        let name = arguments.text(cx, 1)?;
        let sections: Vec<_> = module
            .custom_sections()
            .filter(|s| s.name() == name)
            .collect();
        rooted!(&in(cx) let result = list(cx, sections.len())?);
        for (index, section) in sections.iter().enumerate() {
            rooted!(&in(cx) let mut buffer = ptr::null_mut::<JSObject>());
            let data = CreateWith::Slice(section.data());
            let made = unsafe { ArrayBuffer::create(cx, data, buffer.handle_mut()) };
            made.map_err(|()| Failure::Pending)?;
            rooted!(&in(cx) let buffer = ObjectValue(buffer.get()));
            element(cx, result.handle(), index as u32, buffer.handle())?;
        }
        arguments.result().set(ObjectValue(result.get()));
        Ok(())
    }),
    (c"instantiate", |state, cx, arguments| {
        let module = arguments.module()?;
        state.instantiate(cx, &module, arguments.value(1), arguments.result())
    }),
    (c"memory", |state, _, arguments| {
        let ty = MemoryType::new(arguments.number(0)?, arguments.maybe_number(1)?);
        let memory = state.with(|store| Memory::new(store, ty));
        let memory = memory.or_else(|error| failed(&error, "range"))?;
        arguments
            .result()
            .set(Int32Value(state.memory(memory) as i32));
        Ok(())
    }),
    (c"buffer", |state, cx, arguments| {
        state.buffer(cx, arguments.number(0)? as usize, arguments.result())
    }),
    (c"growMemory", |state, cx, arguments| {
        let (index, delta) = (arguments.number(0)? as usize, arguments.number(1)?);
        let memory = state
            .memories
            .borrow()
            .items
            .get(index)
            .map(|kept| kept.memory);
        let memory = memory.ok_or_else(unknown)?;
        let before = state.with(|store| memory.grow(store, delta.into()));
        let before = before.or_else(|error| raise("range", error))?;
        // Si stacca anche se non è cambiato nulla: lo vuole la specifica.
        state.detach(cx, index);
        arguments.result().set(DoubleValue(before as f64));
        Ok(())
    }),
    (c"table", |state, cx, arguments| {
        let is_func = arguments.is_true(0);
        let element = if is_func {
            RefType::Func
        } else {
            RefType::Extern
        };
        let ty = TableType::new(element, arguments.number(1)?, arguments.maybe_number(2)?);
        let value = state.to_ref(cx, arguments.value(3), element)?;
        let table = state.with(|store| Table::new(store, ty, value));
        let table = table.or_else(|error| failed(&error, "range"))?;
        let number = state.tables.borrow_mut().add(key!(table, Table), || table);
        arguments.result().set(Int32Value(number as i32));
        Ok(())
    }),
    (c"tableLength", |state, _, arguments| {
        let table = state.table(arguments)?;
        let length = state.with(|store| table.size(&store));
        arguments.result().set(DoubleValue(length as f64));
        Ok(())
    }),
    (c"getTable", |state, cx, arguments| {
        let (table, index) = (state.table(arguments)?, arguments.number(1)?);
        let value = state.with(|store| table.get(&store, index.into()));
        let Some(value) = value else {
            return raise("range", "posto della tabella inesistente");
        };
        state.to_js(cx, &value.into(), arguments.result())
    }),
    (c"setTable", |state, cx, arguments| {
        let (table, index) = (state.table(arguments)?, arguments.number(1)?);
        let value = state.element(cx, &table, arguments)?;
        let end = state.with(|store| table.set(store, index.into(), value));
        end.or_else(|error| raise("range", error))
    }),
    (c"growTable", |state, cx, arguments| {
        let (table, delta) = (state.table(arguments)?, arguments.number(1)?);
        let value = state.element(cx, &table, arguments)?;
        let before = state.with(|store| table.grow(store, delta.into(), value));
        let before = before.or_else(|error| raise("range", error))?;
        arguments.result().set(DoubleValue(before as f64));
        Ok(())
    }),
    (c"global", |state, cx, arguments| {
        let ty = match arguments.text(cx, 0)?.as_str() {
            "i32" => ValType::I32,
            "i64" => ValType::I64,
            "f32" => ValType::F32,
            "f64" => ValType::F64,
            "externref" => ValType::ExternRef,
            "anyfunc" => ValType::FuncRef,
            "v128" => return vector(),
            _ => return raise("type", "tipo di variabile sconosciuto"),
        };
        let value = arguments.value(2);
        let value = if value.is_undefined() && ty != ValType::ExternRef {
            Val::default_for_ty(ty)
        } else {
            state.to_wasm(cx, value, ty)?
        };
        let is_mutable = arguments.is_true(1);
        let how = if is_mutable {
            Mutability::Var
        } else {
            Mutability::Const
        };
        let global = state.with(|store| Global::new(store, value, how));
        let number = state
            .globals
            .borrow_mut()
            .add(key!(global, Global), || global);
        arguments.result().set(Int32Value(number as i32));
        Ok(())
    }),
    (c"getGlobal", |state, cx, arguments| {
        let global = state.global(arguments)?;
        let value = state.with(|store| global.get(&store));
        state.to_js(cx, &value, arguments.result())
    }),
    (c"setGlobal", |state, cx, arguments| {
        let global = state.global(arguments)?;
        let ty = state.with(|store| global.ty(&store));
        if ty.mutability().is_const() {
            return raise("type", "questa variabile non si può cambiare");
        }
        let value = state.to_wasm(cx, arguments.value(1), ty.content())?;
        let end = state.with(|store| global.set(store, value));
        end.or_else(|error| raise("type", error))
    }),
];

impl State {
    fn table(&self, arguments: &Arguments) -> Answer<Table> {
        let number = arguments.number(0)? as usize;
        self.tables
            .borrow()
            .items
            .get(number)
            .copied()
            .ok_or_else(unknown)
    }

    fn global(&self, arguments: &Arguments) -> Answer<Global> {
        let number = arguments.number(0)? as usize;
        self.globals
            .borrow()
            .items
            .get(number)
            .copied()
            .ok_or_else(unknown)
    }

    /// Il valore da mettere in una tabella: il terzo argomento dice se la pagina non l'ha dato.
    fn element(&self, cx: &mut JSContext, table: &Table, arguments: &Arguments) -> Answer<Ref> {
        let ty = self.with(|store| table.ty(&store)).element();
        if ty == RefType::Func && arguments.is_true(2) {
            return Ok(Ref::Func(Nullable::Null));
        }
        self.to_ref(cx, arguments.value(3), ty)
    }
}

fn kind(ty: &ExternType) -> &'static str {
    match ty {
        ExternType::Func(_) => "function",
        ExternType::Table(_) => "table",
        ExternType::Memory(_) => "memory",
        ExternType::Global(_) => "global",
    }
}
