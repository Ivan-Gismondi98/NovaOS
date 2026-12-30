//! Le pagine usano WebAssembly: le prove sono in `prove.js`. Le promesse si provano nel motore intero, con il sito simulato.

use std::ffi::CStr;
use std::ptr;

use mozjs::context::{JSContext, RawJSContext};
use mozjs::conversions::jsstr_to_string;
use mozjs::gc::{HandleObject, HandleValue};
use mozjs::jsapi::{CallArgs, GCReason, JSNative, JSObject, OnNewGlobalHookOption, Value};
use mozjs::jsval::{BooleanValue, ObjectValue, UndefinedValue};
use mozjs::realm::AutoRealm;
use mozjs::rooted;
use mozjs::rust::wrappers2::{
    JS_ClearPendingException, JS_DefineFunction, JS_GC, JS_GetPendingException, JS_NewGlobalObject,
    JS_ValueToSource,
};
use mozjs::rust::{
    CompileOptionsWrapper, Handle, JSEngine, RealmOptions, Runtime, SIMPLE_GLOBAL_CLASS,
    evaluate_script,
};
use mozjs::typedarray::{ArrayBuffer, CreateWith};

fn text(cx: &mut JSContext, value: HandleValue) -> String {
    let text = unsafe { JS_ValueToSource(cx, value) };
    ptr::NonNull::new(text).map_or_else(String::new, |text| unsafe { jsstr_to_string(cx, text) })
}

fn run(cx: &mut JSContext, global: HandleObject, name: &CStr, script: &str) -> String {
    rooted!(&in(cx) let mut result = UndefinedValue());
    let options = CompileOptionsWrapper::new(cx, name.to_owned(), 1);
    if evaluate_script(cx, global, script, result.handle_mut(), options).is_err() {
        rooted!(&in(cx) let mut error = UndefinedValue());
        unsafe { JS_GetPendingException(cx, error.handle_mut()) };
        unsafe { JS_ClearPendingException(cx) };
        return format!("errore: {}", text(cx, error.handle()));
    }
    text(cx, result.handle())
}

/// Un programma WebAssembly dal suo testo.
unsafe extern "C" fn wat(cx: *mut RawJSContext, count: u32, values: *mut Value) -> bool {
    let mut cx = unsafe { JSContext::from_ptr(ptr::NonNull::new(cx).unwrap()) };
    let arguments = unsafe { CallArgs::from_vp(values, count) };
    let source: HandleValue = unsafe { Handle::from_raw(arguments.get(0)) };
    let source = ptr::NonNull::new(source.to_string()).unwrap();
    let source = unsafe { jsstr_to_string(&cx, source) };
    let bytes = wat::parse_str(&source).unwrap_or_else(|error| panic!("{error}"));
    rooted!(&in(cx) let mut buffer = ptr::null_mut::<JSObject>());
    unsafe { ArrayBuffer::create(&mut cx, CreateWith::Slice(&bytes), buffer.handle_mut()) }
        .unwrap();
    arguments.rval().set(ObjectValue(buffer.get()));
    true
}

unsafe extern "C" fn collect(cx: *mut RawJSContext, _: u32, values: *mut Value) -> bool {
    let mut cx = unsafe { JSContext::from_ptr(ptr::NonNull::new(cx).unwrap()) };
    unsafe { JS_GC(&mut cx, GCReason::API) };
    unsafe { *values = UndefinedValue() };
    true
}

static mut IS_ALLOWED: bool = true;

unsafe extern "C" fn allow(_: *mut RawJSContext, count: u32, values: *mut Value) -> bool {
    let arguments = unsafe { CallArgs::from_vp(values, count) };
    unsafe { IS_ALLOWED = arguments.get(0).to_boolean() };
    unsafe { *values = BooleanValue(true) };
    true
}

#[test]
fn pages_run_programs() {
    let engine = JSEngine::init().unwrap();
    let mut runtime = Runtime::new(engine.handle());
    let cx = runtime.cx();
    // Due pagine, una dopo l'altra: la prima se ne va mentre c'è la seconda.
    for page in 0..2 {
        let hook = OnNewGlobalHookOption::FireOnNewGlobalHook;
        let options = RealmOptions::default();
        rooted!(&in(cx) let global = unsafe {
            JS_NewGlobalObject(cx, &SIMPLE_GLOBAL_CLASS, ptr::null_mut(), hook, &*options)
        });
        {
            let mut realm = AutoRealm::new_from_handle(cx, global.handle());
            let cx: &mut JSContext = &mut realm;
            let functions: [(&CStr, JSNative); 3] = [
                (c"wat", Some(wat)),
                (c"gc", Some(collect)),
                (c"allow", Some(allow)),
            ];
            for (name, native) in functions {
                let made =
                    unsafe { JS_DefineFunction(cx, global.handle(), name.as_ptr(), native, 1, 0) };
                assert!(!made.is_null());
            }
            let is_allowed = |_: &mut JSContext| unsafe { IS_ALLOWED };
            assert!(nova_wasm::define(cx, global.handle(), is_allowed));
            let source = include_str!("prove.js");
            let started = run(cx, global.handle(), c"prove.js", source);
            assert!(!started.starts_with("errore"), "{started}");
            let outcome = run(cx, global.handle(), c"esito", "esito.join(\"\\n\")");
            println!("pagina {page}: {}", outcome.replace("\\n", "\n"));
            assert!(outcome.contains("fine") && !outcome.contains("ERRORE"));
        }
        unsafe { JS_GC(cx, GCReason::API) };
    }
}
