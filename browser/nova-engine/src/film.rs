//! I film consegnati a tratti: le funzioni di `nova-media` che usa `film.js`.
//!
//! Alla pagina non arriva nessuna di queste funzioni. Anche se arrivasse, non potrebbe che consegnare un proprio film.

use std::ffi::c_void;
use std::ptr;

use mozjs::context::{JSContext, RawJSContext};
use mozjs::conversions::{
    ConversionResult, FromJSValConvertible, ToJSValConvertible, jsstr_to_string,
};
use mozjs::gc::HandleObject;
use mozjs::jsapi::{
    CallArgs, GCContext, JS_SetReservedSlot, JSCLASS_FOREGROUND_FINALIZE,
    JSCLASS_RESERVED_SLOTS_SHIFT, JSClass, JSClassOps, JSObject, Value,
};
use mozjs::jsval::{ObjectValue, PrivateValue, UndefinedValue};
use mozjs::rooted;
use mozjs::rust::wrappers2::{JS_DefineFunction, JS_NewObject};
use mozjs::rust::{Handle, MutableHandle, get_object_class};
use mozjs::typedarray::{ArrayBuffer, ArrayBufferView};
use nova_media::{End, Refusal, Source, source_support};

static OPS: JSClassOps = JSClassOps {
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
};

/// Un oggetto che tiene un film finché la pagina lo può usare.
static FILM: JSClass = JSClass {
    name: c"NovaFilm".as_ptr(),
    flags: JSCLASS_FOREGROUND_FINALIZE | 1 << JSCLASS_RESERVED_SLOTS_SHIFT,
    cOps: &OPS,
    spec: ptr::null(),
    ext: ptr::null(),
    oOps: ptr::null(),
};

unsafe extern "C" fn finalize(_: *mut GCContext, object: *mut JSObject) {
    let source = private(object);
    if !source.is_null() {
        drop(unsafe { Box::from_raw(source) });
    }
}

fn private(object: *mut JSObject) -> *mut Source {
    let mut slot = UndefinedValue();
    unsafe { mozjs::glue::JS_GetReservedSlot(object, 0, &mut slot) };
    if slot.is_undefined() {
        return ptr::null_mut();
    }
    slot.to_private().cast_mut().cast()
}

/// Aggiunge la funzione che `film.js` prende e toglie, prima dei programmi della pagina.
pub(crate) fn define(cx: &mut JSContext, global: HandleObject) {
    unsafe { JS_DefineFunction(cx, global, c"novaFilm".as_ptr(), Some(call), 0, 0) };
}

unsafe extern "C" fn call(cx: *mut RawJSContext, count: u32, values: *mut Value) -> bool {
    let Some(cx) = ptr::NonNull::new(cx) else {
        return false;
    };
    let mut cx = unsafe { JSContext::from_ptr(cx) };
    let arguments = Arguments(unsafe { CallArgs::from_vp(values, count) });
    let mut result = unsafe { MutableHandle::from_raw(arguments.0.rval()) };
    result.set(UndefinedValue());
    // Un errore di `film.js` vale come nessuna risposta.
    let _ = answer(&mut cx, &arguments, result);
    true
}

struct Arguments(CallArgs);

impl Arguments {
    fn value(&self, index: u32) -> Handle<'_, Value> {
        unsafe { Handle::from_raw(self.0.get(index)) }
    }

    fn text(&self, cx: &JSContext, index: u32) -> Option<String> {
        let value = self.value(index);
        let text = value.is_string().then(|| value.to_string())?;
        Some(unsafe { jsstr_to_string(cx, ptr::NonNull::new(text)?) })
    }

    fn number(&self, cx: &mut JSContext, index: u32) -> Option<f64> {
        match f64::from_jsval(cx, self.value(index), ()) {
            Ok(ConversionResult::Success(number)) => Some(number),
            _ => None,
        }
    }

    fn source(&self) -> Option<Source> {
        let value = self.value(1);
        let object = value.is_object().then(|| value.to_object())?;
        let is_film = ptr::eq(unsafe { get_object_class(object) }, &raw const FILM);
        let source = is_film.then(|| private(object))?;
        unsafe { source.as_ref() }.cloned()
    }

    /// Una copia dei byte: la pagina può cambiarli subito dopo.
    fn bytes(&self, index: u32) -> Option<Vec<u8>> {
        let value = self.value(index);
        let object = value.is_object().then(|| value.to_object())?;
        if let Ok(buffer) = ArrayBuffer::from(object) {
            return buffer.to_vec();
        }
        ArrayBufferView::from(object).ok()?.to_vec()
    }
}

/// Il primo argomento è il nome della funzione, il secondo quasi sempre il film, il terzo la consegna.
fn answer(
    cx: &mut JSContext,
    arguments: &Arguments,
    mut result: MutableHandle<'_, Value>,
) -> Option<()> {
    if arguments.0.argc_ == 0 {
        return None;
    }
    let name = arguments.text(cx, 0)?;
    match name.as_str() {
        "support" => {
            source_support(&arguments.text(cx, 1)?).to_jsval(cx, result);
            return Some(());
        }
        "create" => {
            rooted!(&in(cx) let object = unsafe { JS_NewObject(cx, &FILM) });
            if !object.is_null() {
                let source = Box::into_raw(Box::new(Source::new()));
                let source = PrivateValue(source.cast::<c_void>().cast_const());
                unsafe { JS_SetReservedSlot(object.get(), 0, &source) };
                result.set(ObjectValue(object.get()));
            }
            return Some(());
        }
        _ => {}
    }
    let source = arguments.source()?;
    match name.as_str() {
        "link" => source.link().to_jsval(cx, result),
        "add" => source
            .add_buffer(&arguments.text(cx, 2)?)
            .to_jsval(cx, result),
        "duration" => source.duration().unwrap_or(f64::NAN).to_jsval(cx, result),
        "length" => source.set_duration(arguments.number(cx, 2)?),
        "end" => source.set_end(match arguments.text(cx, 2)?.as_str() {
            "open" => End::Open,
            "complete" => End::Complete,
            _ => End::Failed,
        }),
        "clear" => source.clear(),
        _ => {
            let id = arguments.number(cx, 2)? as u32;
            match name.as_str() {
                "append" => {
                    let result_name = match source.append(id, &arguments.bytes(3)?) {
                        Ok(()) => "done",
                        Err(Refusal::Full) => "full",
                        Err(Refusal::Damaged(_)) => "damaged",
                    };
                    result_name.to_jsval(cx, result);
                }
                "buffered" => {
                    let ranges = source.buffered(id).into_iter();
                    let times: Vec<f64> =
                        ranges.flat_map(|range| [range.start, range.end]).collect();
                    times.to_jsval(cx, result);
                }
                "remove" => {
                    source.remove(id, arguments.number(cx, 3)?..arguments.number(cx, 4)?);
                }
                "window" => {
                    source.set_window(id, arguments.number(cx, 3)?..arguments.number(cx, 4)?);
                }
                "offset" => source.offset(id).to_jsval(cx, result),
                "move" => source.set_offset(id, arguments.number(cx, 3)?),
                "sequence" => {
                    let value = arguments.value(3);
                    source.set_sequence(id, value.is_boolean() && value.to_boolean());
                }
                "abort" => source.abort(id),
                "drop" => source.remove_buffer(id),
                "change" => source
                    .change_type(id, &arguments.text(cx, 3)?)
                    .to_jsval(cx, result),
                _ => return None,
            }
        }
    }
    Some(())
}
