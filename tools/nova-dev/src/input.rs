//! Aziona tastiera, mouse, tavoletta e schermo tattile della macchina virtuale, mentre è accesa.
//!
//! Ciò che deve arrivare a NOVA OS è in `userland/nova-test-program`, `input.rs`: i due file vanno cambiati
//! insieme.

use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use crate::Error;
use crate::check::wait_for;
use crate::qmp::{self, Qmp};

/// Nomi dei tasti per QEMU, nell'ordine dei codici USB HID.
const KEYS: &str = "a b c d e f g h i j k l m n o p q r s t u v w x y z 1 2 3 4 5 6 7 8 9 0 \
    ret esc backspace tab spc minus equal bracket_left bracket_right backslash \
    semicolon apostrophe grave_accent comma dot slash caps_lock \
    f1 f2 f3 f4 f5 f6 f7 f8 f9 f10 f11 f12 print scroll_lock pause \
    insert home pgup delete end pgdn right left down up \
    num_lock kp_divide kp_multiply kp_subtract kp_add kp_enter \
    kp_1 kp_2 kp_3 kp_4 kp_5 kp_6 kp_7 kp_8 kp_9 kp_0 kp_decimal less compose \
    ctrl shift alt meta_l ctrl_r shift_r alt_r meta_r";
/// Tasti dopo i quali si attende. Ognuno occupa 4 dei 64 posti del dispositivo, e il driver segnala una
/// possibile perdita se, in ritardo, ne trova occupati più di 48. La tastiera USB di QEMU conserva solo 16 codici, e
/// ogni tasto ne usa fino a sei.
const BATCH: usize = 3;
/// Molti più di quanti un client lento possa leggere.
const FLOOD: usize = 1000;
/// Valore massimo di una posizione per QEMU.
pub(crate) const MAXIMUM: u32 = 0x7fff;

pub(crate) fn key(name: &str, is_pressed: bool) -> String {
    format!(
        r#"{{"type":"key","data":{{"down":{is_pressed},"key":{{"type":"qcode","data":"{name}"}}}}}}"#
    )
}

pub(crate) fn button(name: &str, is_pressed: bool) -> String {
    format!(r#"{{"type":"btn","data":{{"down":{is_pressed},"button":"{name}"}}}}"#)
}

/// Movimento (`rel`) o posizione (`abs`).
pub(crate) fn axis(kind: &str, axis: &str, value: i64) -> String {
    format!(r#"{{"type":"{kind}","data":{{"axis":"{axis}","value":{value}}}}}"#)
}

/// Cambiamento di un dito. L'asse conta solo per il tipo `data`.
pub(crate) fn touch(kind: &str, finger: u32, axis: &str, value: u32) -> String {
    let contact = if kind == "end" {
        -1
    } else {
        70 + i64::from(finger)
    };
    format!(
        r#"{{"type":"mtt","data":{{"type":"{kind}","slot":{finger},"tracking-id":{contact},"axis":"{axis}","value":{value}}}}}"#
    )
}

/// Invia cambiamenti che avvengono insieme.
pub(crate) fn send(qmp: &mut Qmp, events: &[String]) -> Result<(), Error> {
    let events = events.join(",");
    qmp.ask(&format!(
        r#"{{"execute":"input-send-event","arguments":{{"events":[{events}]}}}}"#
    ))?;
    Ok(())
}

/// Come [`send`], prima di tutto ai dispositivi assegnati a uno schermo.
pub(crate) fn send_to(qmp: &mut Qmp, screen: &str, events: &[String]) -> Result<(), Error> {
    let events = events.join(",");
    qmp.ask(&format!(
        r#"{{"execute":"input-send-event","arguments":{{"device":"{screen}","events":[{events}]}}}}"#
    ))?;
    Ok(())
}

/// Preme e rilascia ogni tasto.
pub(crate) fn press_keys(qmp: &mut Qmp, log: &Path, end: Instant) -> Result<(), Error> {
    for (index, name) in KEYS.split_ascii_whitespace().enumerate() {
        send(qmp, &[key(name, true)])?;
        send(qmp, &[key(name, false)])?;
        if (index + 1) % BATCH == 0 {
            wait_for(log, &format!("Tasti ricevuti: {}", index + 1), end)?;
        }
    }
    Ok(())
}

pub(crate) fn check(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    let wait = |message: &str| wait_for(log, message, end);
    wait("Tastiera pronta")?;
    let mut qmp = Qmp::connect(&qmp::path(directory))?;
    press_keys(&mut qmp, log, end)?;
    let mut send = |events: &[String]| send(&mut qmp, events);
    wait("Istanti da provare")?;
    send(&[key("a", true)])?;
    thread::sleep(Duration::from_millis(400));
    send(&[key("a", false)])?;
    wait("Client lento")?;
    for index in 0..FLOOD {
        send(&[key("a", index % 2 == 0)])?;
    }
    wait("Perdita segnalata")?;
    send(&[key("f24", true)])?;
    send(&[key("f24", false)])?;
    wait("Tasti da tenere premuti")?;
    send(&[key("shift", true)])?;
    send(&[key("a", true)])?;
    wait("Nuovo client pronto")?;
    send(&[key("a", false)])?;
    send(&[key("shift", false)])?;
    send(&[key("b", true)])?;
    send(&[key("shift", true)])?;

    wait("Mouse pronto")?;
    let moved = |x, y| [axis("rel", "x", x), axis("rel", "y", y)];
    let [x, y] = moved(5, -7);
    send(&[button("left", true), x, y])?;
    send(&moved(-300, 0))?;
    send(&[button("left", false)])?;
    for name in ["right", "middle", "side", "extra"] {
        send(&[button(name, true)])?;
        send(&[button(name, false)])?;
    }
    for name in ["wheel-up", "wheel-down"] {
        send(&[button(name, true)])?;
        // Una rotellina non si rilascia: non deve arrivare nulla.
        send(&[button(name, false)])?;
    }

    wait("Tavoletta pronta")?;
    let position = |x, y| [axis("abs", "x", x), axis("abs", "y", y)];
    send(&position(MAXIMUM.into(), MAXIMUM.into()))?;
    let [x, y] = position(0, MAXIMUM.into());
    send(&[x, y, button("left", true)])?;
    send(&[button("left", false)])?;
    send(&position(0, 0))?;
    send(&position(0x4000, 0x2000))?;

    wait("Schermo tattile pronto")?;
    let place = |kind, finger, x, y| {
        [
            touch(kind, finger, "x", 0),
            touch("data", finger, "x", x),
            touch("data", finger, "y", y),
        ]
    };
    send(&place("begin", 0, 0, MAXIMUM))?;
    let first = place("update", 0, 0x4000, MAXIMUM);
    let second = place("begin", 9, 0x2000, 0x4000);
    send(&[first, second].concat())?;
    send(&[touch("end", 0, "x", 0)])?;
    send(&place("update", 9, 0x2000, 0))?;
    // Dopo l'ultimo evento la macchina si spegne, a volte prima che QEMU risponda: conta il messaggio.
    let _ = send(&[touch("end", 9, "x", 0)]);
    wait("Schermo tattile provato")
}
