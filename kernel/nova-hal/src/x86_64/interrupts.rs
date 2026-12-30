//! Interrupt: controller locale del processore, timer e contatore di riferimento.
//!
//! Il controller tradizionale, a due chip 8259, viene spento. I dispositivi inviano i propri
//! interrupt come messaggi, scrivendo direttamente al controller locale di un processore.

use core::arch::asm;
use core::arch::x86_64::__cpuid;
use core::hint;
use core::mem;
use core::ptr;
use core::sync::atomic::{AtomicPtr, AtomicU64, Ordering};

use super::{port, processors, registers};
use crate::{
    ControllerArea, ControllerId, DEVICE_INTERRUPTS, FirmwareClock, Interrupt, InterruptError,
    InterruptMessage, MessageMemory, PAGE_SIZE, disable_interrupts, restore_interrupts,
};

/// Numeri assegnati agli interrupt. I primi 32 appartengono alle eccezioni.
pub(super) const TIMER: u8 = 0x40;
pub(super) const CONTROLLER_ERROR: u8 = 0x41;
/// Richiesta di scartare le traduzioni degli indirizzi.
pub(super) const FLUSH: u8 = 0x42;
/// Risveglia un processore in attesa.
pub(super) const WAKE: u8 = 0x43;
/// Primo dei [`DEVICE_INTERRUPTS`] numeri riservati ai dispositivi.
pub(super) const FIRST_DEVICE: u8 = 0x50;
const LAST_DEVICE: u8 = FIRST_DEVICE + (DEVICE_INTERRUPTS - 1) as u8;
/// Segnale che il controller locale può emettere senza motivo.
pub(super) const SPURIOUS: u8 = 0xff;
/// Come sopra, per i due chip 8259: succede anche quando tutte le linee sono spente.
pub(super) const LEGACY_SPURIOUS: [u8; 2] = [LEGACY_FIRST + 7, LEGACY_FIRST + 15];
const LEGACY_FIRST: u8 = 0x20;

/// Registri del controller locale, come scostamento in byte.
mod register {
    pub(super) const IDENTIFIER: u64 = 0x20;
    pub(super) const TASK_PRIORITY: u64 = 0x80;
    pub(super) const END_OF_INTERRUPT: u64 = 0xb0;
    pub(super) const SPURIOUS_VECTOR: u64 = 0xf0;
    pub(super) const ERROR_STATUS: u64 = 0x280;
    pub(super) const COMMAND: u64 = 0x300;
    pub(super) const COMMAND_TARGET: u64 = 0x310;
    pub(super) const TIMER: u64 = 0x320;
    pub(super) const PERFORMANCE: u64 = 0x340;
    pub(super) const LINE_0: u64 = 0x350;
    pub(super) const LINE_1: u64 = 0x360;
    pub(super) const ERROR: u64 = 0x370;
    pub(super) const INITIAL_COUNT: u64 = 0x380;
    pub(super) const CURRENT_COUNT: u64 = 0x390;
    pub(super) const DIVIDE: u64 = 0x3e0;
}

const MASKED: u32 = 1 << 16;
const NON_MASKABLE: u32 = 0b100 << 8;

const BASE_REGISTER: u32 = 0x1b;
const BASE_ENABLED: u64 = 1 << 11;
/// Modalità in cui il controller si usa con istruzioni dedicate, invece che in memoria.
const BASE_EXTENDED: u64 = 1 << 10;
const BASE_ADDRESS: u64 = 0x000f_ffff_ffff_f000;

/// Indirizzo virtuale del controller locale, zero finché non è pronto. È lo stesso per tutti i
/// processori, ma ognuno vi trova il proprio controller.
static CONTROLLER: AtomicU64 = AtomicU64::new(0);
static HANDLER: AtomicPtr<()> = AtomicPtr::new(ptr::null_mut());

/// Registri del controller locale, che occupano una pagina. L'indirizzo lo indica il processore, non il firmware.
pub fn interrupt_controller(
    _firmware: Option<[ControllerArea; 2]>,
) -> Result<[ControllerArea; 2], InterruptError> {
    const PRESENT: u32 = 1 << 9;
    if __cpuid(1).edx & PRESENT == 0 {
        return Err(InterruptError::Unsupported);
    }
    // SAFETY: il registro esiste perché il processore ha il controller locale.
    let base = unsafe { registers::read(BASE_REGISTER) };
    if base & BASE_ENABLED == 0 || base & BASE_EXTENDED != 0 {
        return Err(InterruptError::Unsupported);
    }
    let area = ControllerArea {
        start: base & BASE_ADDRESS,
        length: PAGE_SIZE,
    };
    Ok([area, ControllerArea::default()])
}

/// Prepara il controller degli interrupt. Gli interrupt restano disabilitati.
///
/// `on_interrupt` viene chiamata con gli interrupt disabilitati, sullo stack del codice
/// interrotto: deve essere breve e non può allocare memoria.
///
/// # Safety
///
/// `controller` deve contenere gli indirizzi virtuali dei registri indicati da
/// [`interrupt_controller`], mappati in scrittura e senza cache per sempre. Va chiamata una sola
/// volta, dopo [`crate::init`].
pub unsafe fn init_interrupts([controller, _]: [u64; 2], on_interrupt: fn(Interrupt)) {
    HANDLER.store(on_interrupt as *mut (), Ordering::Relaxed);
    CONTROLLER.store(controller, Ordering::Relaxed);
    disable_legacy_controller();
    init_local_controller();
    processors::set_online();
}

/// Prepara il controller del processore corrente.
pub(super) fn init_local_controller() {
    // Le linee esterne restano spente, tranne quella degli interrupt non mascherabili.
    const DIVIDE_BY_16: u32 = 0b0011;
    write(register::DIVIDE, DIVIDE_BY_16);
    write(register::TIMER, MASKED);
    write(register::PERFORMANCE, MASKED);
    write(register::LINE_0, MASKED);
    write(register::LINE_1, NON_MASKABLE);
    write(register::ERROR, u32::from(CONTROLLER_ERROR));
    write(register::ERROR_STATUS, 0);
    write(register::TASK_PRIORITY, 0);
    const ENABLED: u32 = 1 << 8;
    write(register::SPURIOUS_VECTOR, ENABLED | u32::from(SPURIOUS));
}

/// Identificativo del controller del processore corrente.
#[must_use]
pub fn controller_id() -> ControllerId {
    ControllerId(read(register::IDENTIFIER) >> 24)
}

/// Messaggio con cui un dispositivo genera [`Interrupt::Device`] sul processore corrente. Il controller di x86-64 non distingue
/// i dispositivi.
///
/// # Panics
///
/// Se `index` non è minore di [`DEVICE_INTERRUPTS`].
#[must_use]
pub fn connect_device(index: usize, _device: u32) -> Option<InterruptMessage> {
    assert!(index < DEVICE_INTERRUPTS, "interrupt inesistente");
    Some(InterruptMessage {
        address: 0xfee0_0000 | u64::from(controller_id().0) << 12,
        value: u32::from(FIRST_DEVICE) + index as u32,
    })
}

/// Su x86-64 non serve: il messaggio arriva sempre, e chi lo riceve controlla se l'interrupt è assegnato.
pub fn disconnect_device(_index: usize) {}

/// Su x86-64 i messaggi arrivano ai processori senza un altro controller.
///
/// # Safety
///
/// Nessuna condizione su x86-64.
pub unsafe fn message_memory(_registers: u64, _processors: usize) -> Result<u64, InterruptError> {
    Err(InterruptError::Unsupported)
}

/// Come [`message_memory`].
///
/// # Safety
///
/// Nessuna condizione su x86-64.
pub unsafe fn init_messages(
    _registers: u64,
    _physical: u64,
    _memory: MessageMemory,
) -> Result<(), InterruptError> {
    Err(InterruptError::Unsupported)
}

/// Invia un messaggio a un altro processore.
pub(super) fn send(ControllerId(controller): ControllerId, message: u32) {
    const ASSERTED: u32 = 1 << 14;
    const PENDING: u32 = 1 << 12;
    // I due registri vanno scritti insieme: un interrupt nel mezzo potrebbe inviarne un altro.
    let enabled = disable_interrupts();
    while read(register::COMMAND) & PENDING != 0 {
        hint::spin_loop();
    }
    write(register::COMMAND_TARGET, controller << 24);
    write(register::COMMAND, message | ASSERTED);
    restore_interrupts(enabled);
}

/// Sposta i numeri dei due chip 8259, che altrimenti coincidono con quelli delle eccezioni, e ne
/// spegne tutte le linee.
pub(super) fn disable_legacy_controller() {
    const COMMAND: [u16; 2] = [0x20, 0xa0];
    const DATA: [u16; 2] = [0x21, 0xa1];
    const INITIALIZE: u8 = 0x11;
    const MODE_8086: u8 = 0x01;
    // Collegamento tra i due chip: linea 2 del primo.
    const WIRING: [u8; 2] = [1 << 2, 2];

    for chip in 0..2 {
        let first = LEGACY_FIRST + 8 * chip as u8;
        // SAFETY: porte riservate ai chip 8259; la sequenza li configura e non tocca la memoria.
        unsafe {
            port::write(COMMAND[chip], INITIALIZE);
            port::write(DATA[chip], first);
            port::write(DATA[chip], WIRING[chip]);
            port::write(DATA[chip], MODE_8086);
            port::write(DATA[chip], 0xff);
        }
    }
}

/// Chiamata per ogni numero oltre le eccezioni.
pub(super) fn dispatch(vector: u8) {
    let interrupt = match vector {
        TIMER => Interrupt::Timer,
        CONTROLLER_ERROR => {
            // La scrittura aggiorna il registro, che poi si può leggere.
            write(register::ERROR_STATUS, 0);
            Interrupt::ControllerError(read(register::ERROR_STATUS))
        }
        FLUSH => {
            processors::serve_requests();
            write(register::END_OF_INTERRUPT, 0);
            return;
        }
        WAKE => Interrupt::Wake,
        FIRST_DEVICE..=LAST_DEVICE => Interrupt::Device(usize::from(vector - FIRST_DEVICE)),
        // Un segnale senza motivo non va confermato.
        _ => return,
    };
    // Prima del gestore, che in futuro potrà passare a un altro thread senza ritornare subito.
    write(register::END_OF_INTERRUPT, 0);

    let handler = HANDLER.load(Ordering::Relaxed);
    if !handler.is_null() {
        // SAFETY: `init_interrupts` vi scrive soltanto una funzione di questo tipo.
        let handler = unsafe { mem::transmute::<*mut (), fn(Interrupt)>(handler) };
        handler(interrupt);
    }
}

/// Programma un solo scatto del timer dopo `ticks` scatti, almeno uno. Sostituisce il precedente.
pub fn set_timer(ticks: u32) {
    write(register::TIMER, u32::from(TIMER));
    write(register::INITIAL_COUNT, ticks.max(1));
}

/// Misura la frequenza del timer, in hertz, rispetto a un contatore di frequenza nota.
///
/// Dura circa 50 millisecondi e lascia il timer fermo.
pub fn measure_timer(reference: &ReferenceCounter) -> Result<u64, InterruptError> {
    const ROUNDS: usize = 5;

    write(register::TIMER, MASKED);
    let mut results = [0; ROUNDS];
    for result in &mut results {
        write(register::INITIAL_COUNT, u32::MAX);
        let elapsed = reference.wait(reference.frequency / 100);
        let ticks = u32::MAX - read(register::CURRENT_COUNT);
        write(register::INITIAL_COUNT, 0);
        *result = u64::from(ticks) * reference.frequency / elapsed?;
    }
    // Il valore centrale esclude le misure disturbate, per esempio dalla macchina ospite.
    results.sort_unstable();
    match results[ROUNDS / 2] {
        frequency @ 1.. => Ok(frequency),
        0 => Err(InterruptError::TimerStopped),
    }
}

/// Nome di [`ReferenceCounter`], da mostrare.
pub const REFERENCE_NAME: &str = "contatore ACPI";

/// Contatore a frequenza fissa letto da una porta di I/O.
#[derive(Debug)]
pub struct ReferenceCounter {
    port: u16,
    mask: u32,
    frequency: u64,
}

impl ReferenceCounter {
    /// Usa il contatore descritto dal firmware: senza, restituisce `None`.
    ///
    /// # Safety
    ///
    /// La porta deve appartenere al contatore: leggerla non deve avere effetti.
    #[must_use]
    pub unsafe fn new(clock: Option<FirmwareClock>) -> Option<Self> {
        let FirmwareClock {
            port,
            bits,
            frequency,
        } = clock?;
        Some(Self {
            port,
            mask: u32::MAX >> (32 - bits.clamp(1, 32)),
            frequency,
        })
    }

    /// Bit significativi.
    #[must_use]
    pub fn bits(&self) -> u32 {
        self.mask.count_ones()
    }

    /// In hertz.
    #[must_use]
    pub fn frequency(&self) -> u64 {
        self.frequency
    }

    #[must_use]
    pub fn read(&self) -> u32 {
        // SAFETY: garantito da chi ha creato il valore.
        unsafe { port::read_u32(self.port) & self.mask }
    }

    /// Attende almeno `ticks` scatti e restituisce quelli trascorsi.
    fn wait(&self, ticks: u64) -> Result<u64, InterruptError> {
        /// Letture uguali consecutive dopo cui il contatore si considera fermo. Ognuna richiede
        /// almeno alcune decine di nanosecondi, meno di uno scatto.
        const STUCK: u32 = 100_000;
        let start = self.read();
        let mut last = start;
        let mut unchanged = 0;
        loop {
            let value = self.read();
            let elapsed = u64::from(value.wrapping_sub(start) & self.mask);
            if elapsed >= ticks {
                return Ok(elapsed);
            }
            unchanged = if value == last { unchanged + 1 } else { 0 };
            if unchanged == STUCK {
                return Err(InterruptError::ReferenceStopped);
            }
            last = value;
            hint::spin_loop();
        }
    }
}

/// Abilita gli interrupt.
///
/// # Panics
///
/// Se il controller non è ancora pronto.
pub fn enable_interrupts() {
    check_ready();
    // SAFETY: tabella e controller sono pronti.
    unsafe { asm!("sti", options(nostack)) };
}

/// Ferma il processore fino al prossimo interrupt, lo gestisce e ritorna con gli interrupt
/// disabilitati. Va chiamata con gli interrupt già disabilitati, dopo aver controllato che non ci
/// sia altro da fare: un interrupt arrivato nel frattempo risveglia subito il processore.
pub fn wait_for_interrupt() {
    check_ready();
    // SAFETY: tabella e controller sono pronti. L'istruzione dopo `sti` viene sempre eseguita
    // prima di un interrupt, quindi nessuno può arrivare tra le due.
    unsafe { asm!("sti", "hlt", "cli", options(nostack)) };
}

fn check_ready() {
    assert!(
        CONTROLLER.load(Ordering::Relaxed) != 0,
        "interrupt non ancora configurati"
    );
}

/// Secondi dell'orologio della scheda madre, da 0 a 59. Serve a confrontare la misura del tempo
/// con un dispositivo indipendente.
#[must_use]
pub fn board_seconds() -> u8 {
    const SELECT: u16 = 0x70;
    const DATA: u16 = 0x71;
    const SECONDS: u8 = 0;
    const STATUS_A: u8 = 0x0a;
    const STATUS_B: u8 = 0x0b;
    const UPDATING: u8 = 1 << 7;
    const BINARY: u8 = 1 << 2;
    let read = |register| {
        // SAFETY: porte riservate all'orologio; si selezionano solo registri di lettura.
        unsafe {
            port::write(SELECT, register);
            port::read(DATA)
        }
    };
    loop {
        if read(STATUS_A) & UPDATING == 0 {
            let value = read(SECONDS);
            // Un aggiornamento iniziato durante la lettura cambierebbe il secondo valore.
            if read(SECONDS) == value {
                return if read(STATUS_B) & BINARY == 0 {
                    (value >> 4) * 10 + (value & 0xf)
                } else {
                    value
                };
            }
        }
        hint::spin_loop();
    }
}

fn read(register: u64) -> u32 {
    // SAFETY: `init_interrupts` riceve l'indirizzo della pagina di registri, che resta mappata.
    unsafe { address(register).read_volatile() }
}

fn write(register: u64, value: u32) {
    // SAFETY: come sopra. I registri usati qui comandano solo il controller locale.
    unsafe { address(register).write_volatile(value) };
}

fn address(register: u64) -> *mut u32 {
    let base = CONTROLLER.load(Ordering::Relaxed);
    assert!(base != 0, "controller degli interrupt non configurato");
    (base + register) as *mut u32
}
