//! I programmi con cui le librerie grafiche disegnano, già compilati.
//!
//! Altrove le librerie li conservano su disco. Il motore non può: li tiene in memoria, li riceve dal browser all'avvio e gli dà
//! quelli nuovi, che il browser conserva soltanto se nessuna pagina di un sito è ancora passata di qui.

use std::collections::HashMap;
use std::ffi::{CStr, c_void};
use std::slice;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use nova_engine_protocol::{Event, MAX_PART, MAX_PROGRAMS};

use crate::output::Output;

struct Program {
    data: Vec<u8>,
    /// Le librerie lo hanno chiesto o preparato da quando il motore è partito. Gli altri possono essere di una versione
    /// precedente, e non si conservano oltre.
    is_used: bool,
}

#[derive(Default)]
struct Store {
    programs: HashMap<Vec<u8>, Program>,
    /// Byte di nomi e contenuti, con le loro lunghezze.
    length: usize,
    /// Il browser non li ha ancora.
    has_new: bool,
    /// Quelli arrivati dal browser servono ancora: le librerie ne hanno usato uno prima di prepararne altri.
    are_known: bool,
    /// Ciò che è arrivato finora.
    arriving: Vec<u8>,
}

static STORE: LazyLock<Mutex<Store>> = LazyLock::new(Mutex::default);

fn store() -> MutexGuard<'static, Store> {
    STORE.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Store {
    fn put(&mut self, name: &[u8], data: &[u8], is_used: bool) {
        let length = 8 + name.len() + data.len();
        if self.programs.contains_key(name) {
            return;
        }
        if self.length + length > MAX_PROGRAMS {
            self.programs.retain(|_, program| program.is_used);
            let lengths = self.programs.iter();
            self.length = lengths
                .map(|(name, kept)| 8 + name.len() + kept.data.len())
                .sum();
            if self.length + length > MAX_PROGRAMS {
                return;
            }
        }
        self.length += length;
        let data = data.into();
        self.programs.insert(name.into(), Program { data, is_used });
        self.has_new = true;
    }

    fn write(&self) -> Vec<u8> {
        let mut data = Vec::with_capacity(self.length);
        for (name, program) in self.programs.iter().filter(|(_, program)| program.is_used) {
            for part in [name, &program.data] {
                data.extend((part.len() as u32).to_le_bytes());
                data.extend(part);
            }
        }
        data
    }

    fn read(&mut self, mut data: &[u8]) {
        fn take<'a>(data: &mut &'a [u8]) -> Option<&'a [u8]> {
            let (length, rest) = data.split_first_chunk()?;
            let (part, rest) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
            *data = rest;
            Some(part)
        }
        while let Some(name) = take(&mut data) {
            let Some(program) = take(&mut data) else {
                return;
            };
            self.put(name, program, false);
        }
    }
}

/// Parte successiva di quelli conservati dal browser. L'ultima è vuota.
pub(crate) fn receive(part: &[u8]) {
    let mut store = store();
    if part.is_empty() {
        let data = std::mem::take(&mut store.arriving);
        store.read(&data);
        store.has_new = false;
    } else if store.arriving.len() + part.len() <= MAX_PROGRAMS {
        store.arriving.extend(part);
    }
}

/// Dopo un aggiornamento le librerie non riconoscono quelli conservati, che vanno preparati di nuovo.
pub(crate) fn are_known() -> bool {
    store().are_known
}

/// Dà al browser tutti i programmi, se ce ne sono di nuovi.
pub(crate) fn hand_over(output: &Output) {
    let data = {
        let mut store = store();
        if !std::mem::take(&mut store.has_new) {
            return;
        }
        store.write()
    };
    for part in data.chunks(MAX_PART) {
        output.send(&Event::Programs(part.into()));
    }
    output.send(&Event::Programs(Vec::new()));
}

/// `EGLsetBlobFuncANDROID`.
type Put = unsafe extern "C" fn(*const c_void, isize, *const c_void, isize);
/// `EGLgetBlobFuncANDROID`.
type Get = unsafe extern "C" fn(*const c_void, isize, *mut c_void, isize) -> isize;

unsafe extern "C" fn put(
    name: *const c_void,
    name_length: isize,
    data: *const c_void,
    length: isize,
) {
    let (Ok(name_length), Ok(length)) = (usize::try_from(name_length), usize::try_from(length))
    else {
        return;
    };
    if name.is_null() || data.is_null() {
        return;
    }
    // SAFETY: la libreria dà due blocchi leggibili di queste lunghezze, validi durante la chiamata.
    let (name, data) = unsafe {
        (
            slice::from_raw_parts(name.cast::<u8>(), name_length),
            slice::from_raw_parts(data.cast::<u8>(), length),
        )
    };
    store().put(name, data, true);
}

/// Lunghezza del programma, copiato solo se c'è posto. Zero se manca.
unsafe extern "C" fn get(
    name: *const c_void,
    name_length: isize,
    target: *mut c_void,
    room: isize,
) -> isize {
    let Ok(name_length) = usize::try_from(name_length) else {
        return 0;
    };
    if name.is_null() {
        return 0;
    }
    // SAFETY: come in `put`.
    let name = unsafe { slice::from_raw_parts(name.cast::<u8>(), name_length) };
    let mut store = store();
    let store = &mut *store;
    let Some(program) = store.programs.get_mut(name) else {
        return 0;
    };
    program.is_used = true;
    store.are_known |= !store.has_new;
    let program = &program.data;
    let length = program.len() as isize;
    if length <= room && !target.is_null() {
        // SAFETY: `target` è un blocco scrivibile di `room` byte, che bastano, e non può essere dentro a `store`.
        unsafe {
            target
                .cast::<u8>()
                .copy_from_nonoverlapping(program.as_ptr(), program.len())
        };
    }
    length
}

/// Dice alle librerie grafiche di chiedere qui i programmi, invece che al disco. Serve un contesto grafico attivo.
pub(crate) fn connect() -> Result<(), &'static str> {
    type Find = unsafe extern "C" fn(*const libc::c_char) -> *mut c_void;
    type Current = unsafe extern "C" fn() -> *mut c_void;
    type Set = unsafe extern "C" fn(*mut c_void, Put, Get);

    fn find(library: *mut c_void, name: &CStr) -> Result<*mut c_void, &'static str> {
        // SAFETY: `library` è aperta e `name` finisce con zero.
        let found = unsafe { libc::dlsym(library, name.as_ptr()) };
        if found.is_null() {
            Err("libreria grafica incompleta")
        } else {
            Ok(found)
        }
    }

    // SAFETY: è la stessa libreria che ha già creato il contesto.
    let library = unsafe { libc::dlopen(c"libEGL.so.1".as_ptr(), libc::RTLD_NOW) };
    if library.is_null() {
        return Err("libreria grafica assente");
    }
    let find_function = find(library, c"eglGetProcAddress")?;
    let current = find(library, c"eglGetCurrentDisplay")?;
    // SAFETY: tipi e nomi sono quelli di EGL 1.5 e dell'estensione EGL_ANDROID_blob_cache. Le due funzioni date restano valide
    // finché esiste il programma.
    unsafe {
        let find_function = std::mem::transmute::<*mut c_void, Find>(find_function);
        let current = std::mem::transmute::<*mut c_void, Current>(current);
        let set = find_function(c"eglSetBlobCacheFuncsANDROID".as_ptr());
        let display = current();
        if set.is_null() || display.is_null() {
            return Err("programmi non conservabili");
        }
        std::mem::transmute::<*mut c_void, Set>(set)(display, put, get);
    }
    Ok(())
}
