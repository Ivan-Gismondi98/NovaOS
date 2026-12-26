//! Messaggi del kernel sulla porta seriale.

use core::fmt::{self, Write};

use nova_hal::SerialPort;

pub(crate) fn init() {
    SerialPort::com1().init();
}

pub(crate) fn print(arguments: fmt::Arguments<'_>) {
    // La seriale non restituisce errori, e non ci sarebbe comunque dove segnalarli.
    let _ = SerialPort::com1().write_fmt(arguments);
}

macro_rules! println {
    ($($argument:tt)*) => {
        $crate::console::print(format_args!("{}\n", format_args!($($argument)*)))
    };
}
