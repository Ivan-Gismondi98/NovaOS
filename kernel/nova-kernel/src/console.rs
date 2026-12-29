//! Messaggi del kernel sulla porta seriale e, quando serve, sullo schermo.

use core::fmt::{self, Write};

use nova_hal::{Lock, SerialPort};

use crate::boot_screen;

/// Evita che i messaggi di processori diversi si mescolino.
static OUTPUT: Lock<()> = Lock::new(());

pub(crate) fn init() {
    SerialPort::first().init();
}

pub(crate) fn print(arguments: fmt::Arguments<'_>) {
    let _guard = OUTPUT.lock();
    print_now(arguments);
}

/// Scrive senza attendere gli altri. Serve dopo un errore grave, quando chi stava scrivendo può
/// essersi fermato.
pub(crate) fn print_now(arguments: fmt::Arguments<'_>) {
    // La seriale non restituisce errori, e non ci sarebbe comunque dove segnalarli.
    let _ = Output(SerialPort::first()).write_fmt(arguments);
}

/// Esegue `operation` mentre nessun altro scrive messaggi.
pub(crate) fn with_output(operation: impl FnOnce()) {
    let _guard = OUTPUT.lock();
    operation();
}

struct Output(SerialPort);

impl Write for Output {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        boot_screen::LOG.push(text);
        boot_screen::write(text);
        self.0.write_str(text)
    }
}

macro_rules! println {
    ($($argument:tt)*) => {
        $crate::console::print(format_args!("{}\n", format_args!($($argument)*)))
    };
}
