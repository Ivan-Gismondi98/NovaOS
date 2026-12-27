use nova_rt::ipc::wait;
use nova_rt::thread;

use crate::ffi::CStr;
use crate::io;
use crate::num::NonZero;
use crate::sys::pal::call_error;
use crate::sys::thread_local::key;
use crate::thread::ThreadInit;
use crate::time::Duration;

/// Come sugli altri sistemi. Il kernel occupa subito 64 KiB e il resto solo quando serve.
pub const DEFAULT_MIN_STACK_SIZE: usize = 2 * 1024 * 1024;

const PAGE_SIZE: usize = 4096;

pub struct Thread(thread::Thread);

impl Thread {
    // unsafe: see thread::Builder::spawn_unchecked for safety requirements
    pub unsafe fn new(stack: usize, init: Box<ThreadInit>) -> io::Result<Thread> {
        let pages = u32::try_from(stack.div_ceil(PAGE_SIZE)).unwrap_or(u32::MAX);
        let init = Box::into_raw(init);
        // SAFETY: il nuovo thread diventa il solo possessore di `init`.
        match unsafe { thread::Thread::start(pages, run, init.expose_provenance()) } {
            Ok(thread) => Ok(Self(thread)),
            Err(error) => {
                // SAFETY: il thread non è partito.
                drop(unsafe { Box::from_raw(init) });
                Err(call_error(error))
            }
        }
    }

    pub fn join(self) {
        if let Err(error) = wait(&[&self.0.0], None) {
            panic!("thread not joined: {error:?}");
        }
    }
}

extern "C" fn run(init: usize) -> ! {
    // SAFETY: il thread non ha ancora usato dati propri, e `init` arriva da `Thread::new`.
    unsafe {
        key::init_thread();
        let init = Box::from_raw(crate::ptr::with_exposed_provenance_mut::<ThreadInit>(init));
        init.init()();
        key::end_thread();
        thread::exit()
    }
}

/// Il kernel non dice ancora quanti processori ci sono.
pub fn available_parallelism() -> io::Result<NonZero<usize>> {
    Err(io::Error::UNKNOWN_THREAD_COUNT)
}

pub fn current_os_id() -> Option<u64> {
    None
}

/// Il nome resta noto al programma, ma non al kernel.
pub fn set_name(_: &CStr) {}

pub fn yield_now() {
    nova_rt::yield_now();
}

pub fn sleep(duration: Duration) {
    // Un errore indica solo che il kernel non ha timer liberi: si riprova.
    let start = nova_rt::now();
    while let Some(left) = duration.checked_sub(nova_rt::now() - start)
        && !left.is_zero()
    {
        if nova_rt::sleep(left).is_err() {
            nova_rt::yield_now();
        }
    }
}
