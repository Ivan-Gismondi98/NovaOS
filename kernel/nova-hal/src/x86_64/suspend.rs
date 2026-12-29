//! Sospensione in memoria (ACPI S3): i processori perdono tutto il proprio stato, la memoria no.
//!
//! Al risveglio il firmware passa il controllo a una pagina scritta con [`super::write_startup_page`], come per un
//! processore appena avviato. Da lì ogni processore ripete la propria preparazione con le stesse tabelle.

use core::arch::asm;

use super::{interrupts, port, processors, segments, wait_for_firmware};

/// Registri con cui sospendere il computer, dalle tabelle del firmware: come in [`super::power_off`].
#[derive(Clone, Copy, Debug)]
pub struct SleepRegisters {
    pub ports: [u16; 2],
    pub kinds: [u8; 2],
    pub enable: Option<(u16, u8)>,
    /// Porte degli avvisi, che contengono anche la causa del risveglio. Zero se mancano.
    pub events: [u16; 2],
}

/// Ferma il processore corrente finché un altro non lo riavvia: da ora nessuno gli invia messaggi.
///
/// # Safety
///
/// Gli interrupt devono essere disabilitati e nessuno deve attendere questo processore, che non ritorna più qui.
pub unsafe fn leave_processor() -> ! {
    write_caches();
    processors::set_offline();
    super::halt()
}

/// Sospende il computer. Ritorna solo se non ci riesce.
///
/// # Safety
///
/// I registri devono provenire dalle tabelle del firmware, che deve già sapere da dove riprendere. Gli altri processori
/// devono essere fermi e i dispositivi inattivi: perdono il proprio stato.
pub unsafe fn sleep(registers: SleepRegisters) {
    /// Il computer si è risvegliato: si cancella scrivendolo, o la sospensione finirebbe subito.
    const WOKEN: u16 = 1 << 15;
    /// Altri avvisi rimasti, tra cui il pulsante di accensione.
    const PENDING: u16 = 1 << 8 | 1 << 9 | 1 << 10;
    // SAFETY: garantito da chi chiama.
    unsafe {
        for port in registers.events {
            if port != 0 {
                port::write_u16(port, WOKEN | PENDING);
            }
        }
        write_caches();
        super::power_off(registers.ports, registers.kinds, registers.enable);
        // Alcuni computer impiegano più tempo a fermarsi.
        for _ in 0..100 {
            wait_for_firmware();
        }
    }
}

/// Prepara di nuovo il processore corrente, che ha perso il proprio stato, e lo dichiara attivo.
///
/// # Safety
///
/// Va chiamata una volta a ogni ritorno dallo stato iniziale, con gli interrupt disabilitati. Il processore deve essere
/// partito da [`super::write_startup_page`] e aver già ricevuto il numero `index` prima della sospensione.
pub unsafe fn resume_processor(index: usize) {
    if index == 0 {
        // Il firmware lo riaccende.
        interrupts::disable_legacy_controller();
    }
    // SAFETY: le tabelle sono quelle registrate dalla prima preparazione, ancora riservate a questo processore.
    unsafe { super::init_processor(segments::registered(index), index) };
}

/// Porta in memoria ciò che le cache non hanno ancora scritto.
fn write_caches() {
    // SAFETY: l'istruzione, presente su ogni processore a 64 bit, non cambia il contenuto della memoria.
    unsafe { asm!("wbinvd", options(nostack, preserves_flags)) };
}

/// Indica se il computer è simulato, secondo il processore.
#[must_use]
pub fn is_virtual_machine() -> bool {
    const HYPERVISOR: u32 = 1 << 31;
    core::arch::x86_64::__cpuid(1).ecx & HYPERVISOR != 0
}

/// Data e ora secondo l'orologio della scheda madre, vedere [`board_date`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoardDate {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

/// Data dell'orologio della scheda madre, che continua a contare durante la sospensione. Il secolo è sempre il
/// ventunesimo. `None` se non risponde.
#[must_use]
pub fn board_date() -> Option<BoardDate> {
    const SELECT: u16 = 0x70;
    const DATA: u16 = 0x71;
    const REGISTERS: [u8; 6] = [0, 2, 4, 7, 8, 9];
    const STATUS_A: u8 = 0x0a;
    const STATUS_B: u8 = 0x0b;
    const UPDATING: u8 = 1 << 7;
    const HOURS_24: u8 = 1 << 1;
    const BINARY: u8 = 1 << 2;
    const AFTERNOON: u8 = 1 << 7;
    const ATTEMPTS: usize = 10_000_000;
    let read = |register| {
        // SAFETY: porte riservate all'orologio; si selezionano solo registri di lettura.
        unsafe {
            port::write(SELECT, register);
            port::read(DATA)
        }
    };
    for _ in 0..ATTEMPTS {
        if read(STATUS_A) & UPDATING != 0 {
            continue;
        }
        let values = REGISTERS.map(read);
        // Un aggiornamento iniziato durante la lettura cambierebbe qualche valore.
        if REGISTERS.map(read) != values {
            continue;
        }
        let format = read(STATUS_B);
        let decode = |value: u8| {
            if format & BINARY == 0 {
                (value >> 4) * 10 + (value & 0xf)
            } else {
                value
            }
        };
        let [second, minute, hour, day, month, year] = values;
        let hour = if format & HOURS_24 != 0 {
            decode(hour)
        } else {
            let afternoon = if hour & AFTERNOON != 0 { 12 } else { 0 };
            decode(hour & !AFTERNOON) % 12 + afternoon
        };
        return Some(BoardDate {
            year: 2000 + u16::from(decode(year)),
            month: decode(month),
            day: decode(day),
            hour,
            minute: decode(minute),
            second: decode(second),
        });
    }
    None
}
