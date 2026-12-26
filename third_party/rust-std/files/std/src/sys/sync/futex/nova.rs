use nova_rt::{CallError, thread};

use crate::sync::atomic::Atomic;
use crate::time::Duration;

/// An atomic for use as a futex that is at least 32-bits but may be larger
pub type Futex = Atomic<Primitive>;
/// Must be the underlying type of Futex
pub type Primitive = u32;

/// An atomic for use as a futex that is at least 8-bits but may be larger.
pub type SmallFutex = Atomic<SmallPrimitive>;
/// Must be the underlying type of SmallFutex
pub type SmallPrimitive = u32;

/// Restituisce falso solo se il tempo è scaduto.
pub fn futex_wait(futex: &Atomic<u32>, expected: u32, timeout: Option<Duration>) -> bool {
    thread::wait(futex, expected, timeout) != Err(CallError::TimedOut)
}

/// Il kernel risveglia tutti quelli in attesa e non dice se ce n'erano, quindi la risposta è sempre
/// falso: chi la usa sa gestirla, perché alcuni sistemi già supportati fanno lo stesso.
pub fn futex_wake(futex: &Atomic<u32>) -> bool {
    thread::wake(futex);
    false
}

pub fn futex_wake_all(futex: &Atomic<u32>) {
    thread::wake(futex);
}
