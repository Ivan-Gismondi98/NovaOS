//! Messaggi del kernel sulla porta seriale.

use core::fmt::{self, Write};

use nova_hal::{Lock, SerialPort};

/// Evita che i messaggi di processori diversi si mescolino.
static OUTPUT: Lock<()> = Lock::new(());

pub(crate) fn init() {
    SerialPort::com1().init();
}

pub(crate) fn print(arguments: fmt::Arguments<'_>) {
    let _guard = OUTPUT.lock();
    print_now(arguments);
}

/// Scrive senza attendere gli altri. Serve dopo un errore grave, quando chi stava scrivendo può
/// essersi fermato.
pub(crate) fn print_now(arguments: fmt::Arguments<'_>) {
    // La seriale non restituisce errori, e non ci sarebbe comunque dove segnalarli.
    let _ = SerialPort::com1().write_fmt(arguments);
}

macro_rules! println {
    ($($argument:tt)*) => {
        $crate::console::print(format_args!("{}\n", format_args!($($argument)*)))
    };
}
