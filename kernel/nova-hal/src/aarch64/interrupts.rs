//! Interrupt: controller GICv3, timer generico e messaggi tra processori.
//!
//! Il controller ha una parte comune, una per ogni processore e alcuni registri di sistema. Gli interrupt dei
//! dispositivi passano dalla parte che ne riceve i messaggi, vedere `messages.rs`.

use core::arch::asm;
use core::hint;
use core::mem;
use core::ptr;
use core::sync::atomic::{AtomicPtr, AtomicU64, Ordering};

use super::{messages, processors, read_register};
use crate::{
    ControllerArea, ControllerId, DEVICE_INTERRUPTS, FirmwareClock, Interrupt, InterruptError,
};

/// Numeri degli interrupt. I primi 16 sono messaggi tra processori.
pub(super) const WAKE: u32 = 0;
pub(super) const STOP: u32 = 1;
/// Timer di ogni processore: i numeri sono stabiliti dalle regole per i computer ARM con ACPI. Al livello di eccezione 1
/// si usa quello virtuale, che c'è anche in una macchina virtuale; al 2 quello fisico di quel livello.
const TIMERS: [u32; 2] = [27, 26];
/// Da qui in poi non indicano un interrupt da gestire.
const FIRST_SPECIAL: u32 = 1020;

/// Registri della parte comune, come scostamento in byte.
mod shared {
    pub(super) const CONTROL: u64 = 0x0000;
    pub(super) const KIND: u64 = 0x0004;
    pub(super) const ENABLE_CLEAR: u64 = 0x0180;
}

/// Registri della parte di un processore: due pagine da 64 KiB, la seconda per gli interrupt propri.
mod own {
    pub(super) const KIND: u64 = 0x0008;
    pub(super) const POWER: u64 = 0x0014;
    const SECOND: u64 = 0x1_0000;
    pub(super) const GROUP: u64 = SECOND + 0x0080;
    pub(super) const ENABLE: u64 = SECOND + 0x0100;
    pub(super) const ENABLE_CLEAR: u64 = SECOND + 0x0180;
    pub(super) const PRIORITY: u64 = SECOND + 0x0400;
    pub(super) const SIZE: u64 = 2 * SECOND;
    pub(super) const LARGE_SIZE: u64 = 4 * SECOND;
}

/// Attese prima di considerare guasto il controller.
const MAX_POLLS: u32 = 1_000_000;

/// Indirizzi virtuali delle parti dei processori, zero finché il controller non è pronto.
static OWN_START: AtomicU64 = AtomicU64::new(0);
/// Indirizzo fisico e lunghezza totale.
static OWN_PHYSICAL: AtomicU64 = AtomicU64::new(0);
static OWN_LENGTH: AtomicU64 = AtomicU64::new(0);
static HANDLER: AtomicPtr<()> = AtomicPtr::new(ptr::null_mut());

/// Registri del controller, dalle tabelle del firmware. Le due parti sono quella comune e quelle dei processori.
pub fn interrupt_controller(
    firmware: Option<[ControllerArea; 2]>,
) -> Result<[ControllerArea; 2], InterruptError> {
    let areas = firmware.ok_or(InterruptError::Unsupported)?;
    let has_registers = read_register!("id_aa64pfr0_el1") >> 24 & 0xf != 0;
    if !has_registers || areas.iter().any(|area| area.length < own::SIZE / 2) {
        return Err(InterruptError::Unsupported);
    }
    OWN_PHYSICAL.store(areas[1].start, Ordering::Relaxed);
    OWN_LENGTH.store(areas[1].length, Ordering::Relaxed);
    Ok(areas)
}

/// Prepara il controller degli interrupt. Gli interrupt restano disabilitati.
///
/// `on_interrupt` viene chiamata con gli interrupt disabilitati, sullo stack del codice
/// interrotto: deve essere breve e non può allocare memoria.
///
/// # Panics
///
/// Se il controller non risponde come previsto.
///
/// # Safety
///
/// `areas` deve contenere gli indirizzi virtuali dei registri indicati da [`interrupt_controller`], mappati in scrittura e
/// senza cache per sempre. Va chiamata una sola volta, dopo [`crate::init`].
pub unsafe fn init_interrupts(areas: [u64; 2], on_interrupt: fn(Interrupt)) {
    HANDLER.store(on_interrupt as *mut (), Ordering::Relaxed);
    let [common, own] = areas;
    OWN_START.store(own, Ordering::Relaxed);
    let result = init_shared(common).and_then(|()| init_processor());
    if let Err(error) = result {
        panic!("controller degli interrupt: {error:?}");
    }
    processors::set_online();
}

/// Spegne tutti gli interrupt dei dispositivi e accende il controller.
fn init_shared(base: u64) -> Result<(), InterruptError> {
    /// Interrupt verso il kernel, e destinatari indicati con l'identificativo del processore.
    const ENABLED: u32 = 1 << 1 | 1 << 4;
    // SAFETY: `init_interrupts` riceve l'indirizzo della parte comune. Il kernel è il solo a comandarla.
    unsafe {
        write(base + shared::CONTROL, 0);
        wait_until_written(base + shared::CONTROL)?;
        let groups = (read(base + shared::KIND) & 0x1f) + 1;
        // Il primo gruppo è nella parte di ogni processore.
        for group in 1..u64::from(groups) {
            write(base + shared::ENABLE_CLEAR + 4 * group, u32::MAX);
        }
        wait_until_written(base + shared::CONTROL)?;
        write(base + shared::CONTROL, ENABLED);
        wait_until_written(base + shared::CONTROL)
    }
}

/// Attende che la parte indicata abbia eseguito le scritture. Il segnale sta nel primo registro di entrambe.
///
/// # Safety
///
/// `control` deve essere l'indirizzo di quel registro.
unsafe fn wait_until_written(control: u64) -> Result<(), InterruptError> {
    /// Nella parte comune.
    const PENDING: u32 = 1 << 31;
    poll(|| {
        // SAFETY: garantito da chi chiama.
        unsafe { read(control) & PENDING == 0 }
    })
}

pub(super) fn poll(condition: impl Fn() -> bool) -> Result<(), InterruptError> {
    for _ in 0..MAX_POLLS {
        if condition() {
            return Ok(());
        }
        hint::spin_loop();
    }
    Err(InterruptError::Unsupported)
}

/// Vero se il kernel usa il livello di eccezione 2.
fn is_level_2() -> bool {
    super::exception_level() == 2
}

fn timer_number() -> u32 {
    TIMERS[usize::from(is_level_2())]
}

/// Prepara la parte del processore corrente.
pub(super) fn init_processor() -> Result<(), InterruptError> {
    const ASLEEP: u32 = 1 << 1;
    const CHILDREN_ASLEEP: u32 = 1 << 2;
    const PRIORITY: u32 = 0x8080_8080;
    let (base, _) = own_area()?;
    // SAFETY: l'indirizzo è quello dei registri di questo processore, mappati per sempre.
    unsafe {
        write(base + own::POWER, read(base + own::POWER) & !ASLEEP);
        poll(|| read(base + own::POWER) & CHILDREN_ASLEEP == 0)?;
        write(base + own::ENABLE_CLEAR, u32::MAX);
        write(base + own::GROUP, u32::MAX);
        for index in 0..8 {
            write(base + own::PRIORITY + 4 * index, PRIORITY);
        }
        write(
            base + own::ENABLE,
            1 << WAKE | 1 << STOP | 1 << timer_number(),
        );
        if is_level_2() {
            // Il livello 2 ha un proprio registro per usare gli altri.
            asm!("msr s3_4_c12_c9_5, {}", "isb", in(reg) 0xf_u64, options(nostack, preserves_flags));
        }
        set_timer_control(0);
        // Registri del processore: accetta ogni priorità e il gruppo del kernel.
        asm!(
            "msr s3_0_c12_c12_5, {system}",
            "isb",
            "msr s3_0_c4_c6_0, {all}",
            "msr s3_0_c12_c12_3, xzr",
            "msr s3_0_c12_c12_4, xzr",
            "msr s3_0_c12_c12_7, {system}",
            "isb",
            system = in(reg) 1_u64,
            all = in(reg) 0xff_u64,
            options(nostack, preserves_flags)
        );
    }
    if read_register!("s3_0_c12_c12_5") & 1 == 0 {
        return Err(InterruptError::Unsupported);
    }
    // Se non riesce, gli interrupt dei dispositivi vanno agli altri processori.
    let _ = messages::init_processor();
    Ok(())
}

/// Cerca la parte del processore corrente. Sono una dopo l'altra e ognuna indica il proprio processore.
/// Restituisce l'indirizzo virtuale e quello fisico.
pub(super) fn own_area() -> Result<(u64, u64), InterruptError> {
    /// La parte ha altre due pagine.
    const IS_LARGE: u64 = 1 << 1;
    const IS_LAST: u64 = 1 << 4;
    let start = OWN_START.load(Ordering::Relaxed);
    let mut base = start;
    let end = base + OWN_LENGTH.load(Ordering::Relaxed);
    while base + own::SIZE <= end {
        // SAFETY: l'indirizzo sta nell'area indicata dal firmware, mappata per sempre.
        let kind = unsafe { ((base + own::KIND) as *const u64).read_volatile() };
        if kind >> 32 == u64::from(processors::current_id()) {
            let physical = OWN_PHYSICAL.load(Ordering::Relaxed) + (base - start);
            return Ok((base, physical));
        }
        if kind & IS_LAST != 0 {
            break;
        }
        base += if kind & IS_LARGE != 0 {
            own::LARGE_SIZE
        } else {
            own::SIZE
        };
    }
    Err(InterruptError::Unsupported)
}

/// Identificativo del processore corrente.
#[must_use]
pub fn controller_id() -> ControllerId {
    ControllerId(processors::current_id())
}

/// Invia un messaggio a un processore.
pub(super) fn send(controller: ControllerId, message: u32) {
    let id = u64::from(controller.get());
    let field = |byte: u32| id >> (8 * byte) & 0xff;
    // I destinatari sono 16 processori vicini, uno per bit; il gruppo sta in un campo a parte.
    let value = field(3) << 48
        | (field(0) >> 4) << 44
        | field(2) << 32
        | u64::from(message) << 24
        | field(1) << 16
        | 1 << (field(0) & 0xf);
    // SAFETY: genera soltanto un interrupt. Prima rende visibile a tutti ciò che il destinatario deve trovare.
    unsafe {
        asm!("dsb ishst", "msr s3_0_c12_c11_5, {}", "isb", in(reg) value, options(nostack, preserves_flags));
    }
}

/// Gestisce l'interrupt in attesa. Falso se il controller non è ancora pronto.
pub(super) fn dispatch() -> bool {
    if OWN_START.load(Ordering::Relaxed) == 0 {
        return false;
    }
    let number = read_register!("s3_0_c12_c12_0") as u32 & 0xff_ffff;
    if (FIRST_SPECIAL..FIRST_SPECIAL + 4).contains(&number) {
        // L'interrupt non c'è più: non va confermato.
        return true;
    }
    let timer = timer_number();
    if number == timer {
        // Il segnale resta finché il timer non viene fermato.
        set_timer_control(0);
    }
    // Prima del gestore, che può passare a un altro thread senza ritornare subito.
    // SAFETY: conferma l'interrupt appena letto.
    unsafe {
        asm!("msr s3_0_c12_c12_1, {}", "isb", in(reg) u64::from(number), options(nostack, preserves_flags));
    }
    let interrupt = match number {
        _ if number == timer => Interrupt::Timer,
        WAKE => Interrupt::Wake,
        STOP => {
            processors::stop_if_requested();
            return true;
        }
        messages::FIRST.. if number - messages::FIRST < DEVICE_INTERRUPTS as u32 => {
            Interrupt::Device((number - messages::FIRST) as usize)
        }
        // Gli altri sono spenti: è un errore del controller.
        _ => Interrupt::ControllerError(number),
    };
    let handler = HANDLER.load(Ordering::Relaxed);
    if !handler.is_null() {
        // SAFETY: `init_interrupts` vi scrive soltanto una funzione di questo tipo.
        let handler = unsafe { mem::transmute::<*mut (), fn(Interrupt)>(handler) };
        handler(interrupt);
    }
    true
}

fn set_timer_control(value: u64) {
    // SAFETY: comanda soltanto il timer del processore corrente. Al livello 2 il nome del timer fisico indica quello di
    // quel livello.
    unsafe {
        if is_level_2() {
            asm!("msr cntp_ctl_el0, {}", "isb", in(reg) value, options(nostack, preserves_flags));
        } else {
            asm!("msr cntv_ctl_el0, {}", "isb", in(reg) value, options(nostack, preserves_flags));
        }
    }
}

/// Programma un solo scatto del timer dopo `ticks` scatti, almeno uno. Sostituisce il precedente.
pub fn set_timer(ticks: u32) {
    const ENABLED: u64 = 1;
    let end = super::cycles().wrapping_add(ticks.max(1).into());
    // SAFETY: come in `set_timer_control`.
    unsafe {
        if is_level_2() {
            asm!("msr cntp_cval_el0, {}", in(reg) end, options(nostack, preserves_flags));
        } else {
            asm!("msr cntv_cval_el0, {}", in(reg) end, options(nostack, preserves_flags));
        }
    }
    set_timer_control(ENABLED);
}

/// Frequenza del timer, in hertz. È quella di [`ReferenceCounter`]: qui si controlla solo che il contatore avanzi.
pub fn measure_timer(reference: &ReferenceCounter) -> Result<u64, InterruptError> {
    let start = super::cycles();
    poll(|| super::cycles() != start).map_err(|_| InterruptError::TimerStopped)?;
    Ok(reference.frequency())
}

/// Nome di [`ReferenceCounter`], da mostrare.
pub const REFERENCE_NAME: &str = "contatore del processore";

/// Contatore del processore, uguale per tutti e a frequenza fissa.
#[derive(Debug)]
pub struct ReferenceCounter {
    frequency: u64,
}

impl ReferenceCounter {
    /// Il contatore c'è sempre, quindi quello del firmware non serve. `None` se la sua frequenza è ignota.
    ///
    /// # Safety
    ///
    /// Nessuna condizione su ARM64.
    #[must_use]
    pub unsafe fn new(_clock: Option<FirmwareClock>) -> Option<Self> {
        /// Limiti stabiliti dall'architettura, con un margine.
        const VALID: core::ops::RangeInclusive<u64> = 1_000_000..=10_000_000_000;
        // La scrive il firmware all'accensione.
        let frequency = read_register!("cntfrq_el0") & 0xffff_ffff;
        VALID.contains(&frequency).then_some(Self { frequency })
    }

    /// Bit significativi di [`Self::read`]. Il contatore ne ha di più.
    #[must_use]
    pub fn bits(&self) -> u32 {
        u32::BITS
    }

    /// In hertz.
    #[must_use]
    pub fn frequency(&self) -> u64 {
        self.frequency
    }

    #[must_use]
    pub fn read(&self) -> u32 {
        super::cycles() as u32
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
    unsafe { asm!("msr daifclr, #2", options(nostack, preserves_flags)) };
}

/// Ferma il processore fino al prossimo interrupt, lo gestisce e ritorna con gli interrupt
/// disabilitati. Va chiamata con gli interrupt già disabilitati, dopo aver controllato che non ci
/// sia altro da fare: un interrupt arrivato nel frattempo risveglia subito il processore.
pub fn wait_for_interrupt() {
    check_ready();
    // SAFETY: tabella e controller sono pronti. Un interrupt in attesa termina `wfi` anche se è disabilitato, e viene
    // gestito quando lo si abilita: la prima barriera garantisce che succeda prima di disabilitarlo.
    unsafe {
        asm!(
            "dsb sy",
            "wfi",
            "msr daifclr, #2",
            "isb",
            "msr daifset, #2",
            options(nostack)
        );
    }
}

fn check_ready() {
    assert!(
        OWN_START.load(Ordering::Relaxed) != 0,
        "interrupt non ancora configurati"
    );
}

/// # Safety
///
/// `address` deve essere un registro mappato, da 32 bit.
pub(super) unsafe fn read(address: u64) -> u32 {
    // SAFETY: garantito da chi chiama.
    unsafe { (address as *const u32).read_volatile() }
}

/// # Safety
///
/// Come [`read`], e il registro deve comandare solo il controller.
pub(super) unsafe fn write(address: u64, value: u32) {
    // SAFETY: garantito da chi chiama.
    unsafe { (address as *mut u32).write_volatile(value) };
}
