//! Numeri casuali per i programmi, dove il processore non ha un generatore proprio.

use alloc::vec;

use nova_entropy::Generator;
use nova_hal::Lock;

/// Raccolto alla prima richiesta.
static GENERATOR: Lock<Option<Generator>> = Lock::new(None);

/// Falso se i tempi di questo computer sono troppo regolari per ricavarne numeri imprevedibili.
pub(crate) fn fill(target: &mut [u8]) -> bool {
    /// Numeri da 32 bit letti durante la raccolta: 64 KiB, il doppio di una prima cache comune.
    const MEMORY: usize = 16 << 10;
    if GENERATOR.lock().is_none() {
        // La raccolta dura alcuni millisecondi: altri thread possono intanto usare il processore, o farne un'altra.
        let seed = nova_entropy::collect(&mut vec![0; MEMORY], nova_hal::cycles);
        let Some(seed) = seed else {
            return false;
        };
        GENERATOR.lock().get_or_insert_with(|| Generator::new(seed));
    }
    let extra = nova_hal::random_address_bits();
    match GENERATOR.lock().as_mut() {
        Some(generator) => {
            generator.fill(target, extra);
            true
        }
        None => false,
    }
}
