//! La lingua in cui una pagina scrive date e numeri quando non ne sceglie una.

use std::ffi::{CStr, c_char};

use mozjs::context::JSContext;
use mozjs::jsapi::{JS_GetRuntime, JSRuntime};

/// La stessa di `navigator.language`, in `main.rs`.
const LANGUAGE: &CStr = c"it-IT";

unsafe extern "C" {
    /// `js/public/LocaleSensitive.h` di SpiderMonkey, che `mozjs` non traduce.
    #[link_name = "_Z19JS_SetDefaultLocaleP9JSRuntimePKc"]
    fn JS_SetDefaultLocale(runtime: *mut JSRuntime, locale: *const c_char) -> bool;
}

/// SpiderMonkey altrimenti usa la lingua del sistema per Linux, che nel pacchetto non c'è, e scrive in inglese.
pub(crate) fn define(cx: &mut JSContext) {
    // SAFETY: il contesto è vivo e il testo, che finisce con zero, viene copiato.
    let is_set = unsafe { JS_SetDefaultLocale(JS_GetRuntime(cx.raw_cx()), LANGUAGE.as_ptr()) };
    if !is_set {
        eprintln!("Lingua di date e numeri non impostata");
    }
}
