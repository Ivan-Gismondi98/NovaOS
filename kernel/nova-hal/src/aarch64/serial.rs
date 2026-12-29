//! Porta seriale PL011 e orologio PL031, a indirizzi fissi.
//!
//! I messaggi servono prima di qualsiasi tabella del firmware, quindi gli indirizzi sono quelli della macchina
//! `virt` di QEMU, l'unica su cui NOVA OS per ARM64 è provato. Un dispositivo che lì non si riconosce non si usa.

use core::cell::UnsafeCell;
use core::fmt;
use core::sync::atomic::{AtomicU64, Ordering};

use core::arch::asm;

use super::read_register;
use crate::{Access, Cache, PAGE_SIZE, entries};

const PHYSICAL: u64 = 0x0900_0000;
const CLOCK_PHYSICAL: u64 = 0x0901_0000;
/// Indirizzo nelle tabelle del kernel, tra l'area dinamica e il kernel stesso.
const VIRTUAL: u64 = 0xffff_ffff_0000_0000;
const CLOCK_VIRTUAL: u64 = VIRTUAL + PAGE_SIZE;

const DATA: u64 = 0x00;
const FLAGS: u64 = 0x18;
const LINE_CONTROL: u64 = 0x2c;
const CONTROL: u64 = 0x30;
const INTERRUPT_MASK: u64 = 0x38;

const TRANSMIT_FULL: u32 = 1 << 5;
/// Tentativi prima di abbandonare un byte: una seriale assente o guasta non deve bloccare il
/// kernel.
const MAX_POLLS: u32 = 100_000;

/// Indirizzo virtuale dei registri, zero finché non si sa che ci sono.
static REGISTERS: AtomicU64 = AtomicU64::new(0);
/// Come sopra, per l'orologio.
static CLOCK: AtomicU64 = AtomicU64::new(0);

/// La prima porta seriale.
#[derive(Clone, Copy, Debug)]
pub struct SerialPort(());

/// Tabelle per la metà inferiore, che il loader non usa: contengono solo le pagine dei due dispositivi, allo
/// stesso indirizzo fisico e virtuale. Servono finché il kernel non ha le proprie.
#[repr(C, align(4096))]
struct EarlyTables(UnsafeCell<[[u64; 512]; 4]>);

// SAFETY: si scrivono solo in `map_early`, con un solo processore attivo.
unsafe impl Sync for EarlyTables {}

static EARLY: EarlyTables = EarlyTables(UnsafeCell::new([[0; 512]; 4]));

impl SerialPort {
    #[must_use]
    pub fn first() -> Self {
        Self(())
    }

    /// Configura 8 bit di dati, nessuna parità, senza interrupt. La velocità resta quella scelta dal firmware. Va
    /// chiamata una sola volta, prima di ogni altra cosa.
    pub fn init(self) {
        const EIGHT_BITS_AND_QUEUE: u32 = 0b111 << 4;
        const ENABLED: u32 = 1 | 1 << 8 | 1 << 9;
        if !map_early() {
            return;
        }
        if is_device(CLOCK_PHYSICAL, 0x31) {
            CLOCK.store(CLOCK_PHYSICAL, Ordering::Relaxed);
        }
        if !is_device(PHYSICAL, 0x11) {
            return;
        }
        REGISTERS.store(PHYSICAL, Ordering::Relaxed);
        write(INTERRUPT_MASK, 0);
        write(LINE_CONTROL, EIGHT_BITS_AND_QUEUE);
        write(CONTROL, ENABLED);
    }

    fn send(self, byte: u8) {
        if REGISTERS.load(Ordering::Relaxed) == 0 {
            return;
        }
        for _ in 0..MAX_POLLS {
            if read(FLAGS) & TRANSMIT_FULL == 0 {
                write(DATA, byte.into());
                return;
            }
            core::hint::spin_loop();
        }
    }
}

/// Riconosce un dispositivo ARM dagli identificativi alla fine della sua pagina, che [`map_early`] deve aver mappato.
fn is_device(page: u64, kind: u32) -> bool {
    let identifiers = [
        (0xfe0, kind),
        (0xfe4, 0x10),
        (0xff0, 0x0d),
        (0xff4, 0xf0),
        (0xff8, 0x05),
        (0xffc, 0xb1),
    ];
    identifiers.iter().all(|(offset, value)| {
        // SAFETY: la pagina è mappata allo stesso indirizzo.
        let found = unsafe { ((page + offset) as *const u32).read_volatile() };
        found & 0xff == *value
    })
}

/// Dispositivi riconosciuti, con gli indirizzi usati nelle tabelle del kernel.
const PAGES: [(&AtomicU64, u64, u64); 2] = [
    (&REGISTERS, VIRTUAL, PHYSICAL),
    (&CLOCK, CLOCK_VIRTUAL, CLOCK_PHYSICAL),
];

/// Pagine dei due dispositivi, da mappare senza cache nelle tabelle del kernel: indirizzo virtuale e fisico.
pub fn board_pages() -> impl Iterator<Item = (u64, u64)> {
    PAGES
        .into_iter()
        .filter(|(address, _, _)| address.load(Ordering::Relaxed) != 0)
        .map(|(_, page, physical)| (page, physical))
}

/// Da chiamare quando le tabelle attive contengono [`board_pages`].
pub(super) fn use_kernel_pages() {
    for (address, page, _) in PAGES {
        if address.load(Ordering::Relaxed) != 0 {
            address.store(page, Ordering::Relaxed);
        }
    }
}

/// Secondi dell'orologio della scheda madre, da 0 a 59. Serve a confrontare la misura del tempo
/// con un dispositivo indipendente.
///
/// # Panics
///
/// Se l'orologio non c'è.
#[must_use]
pub fn board_seconds() -> u8 {
    let address = CLOCK.load(Ordering::Relaxed);
    assert!(address != 0, "orologio della scheda madre assente");
    // SAFETY: la pagina resta mappata, e il primo registro contiene i secondi dal 1970.
    let seconds = unsafe { (address as *const u32).read_volatile() };
    (seconds % 60) as u8
}

fn read(register: u64) -> u32 {
    let address = REGISTERS.load(Ordering::Relaxed) + register;
    // SAFETY: l'indirizzo è quello dei registri, mappati finché il kernel è in esecuzione.
    unsafe { (address as *const u32).read_volatile() }
}

fn write(register: u64, value: u32) {
    let address = REGISTERS.load(Ordering::Relaxed) + register;
    // SAFETY: come sopra. I registri usati qui comandano solo la porta.
    unsafe { (address as *mut u32).write_volatile(value) };
}

/// Mappa le pagine dei due dispositivi, che stanno nella stessa tabella, nella metà inferiore.
fn map_early() -> bool {
    let tables = EARLY.0.get();
    let first = tables.addr() as u64;
    let Some(root) = physical(first) else {
        return false;
    };
    let table = |level: u64| root + level * PAGE_SIZE;
    let access = Access {
        cache: Cache::Device,
        ..Access::READ_WRITE
    };
    let device = entries::MEMORY_KINDS & 0xff_0000;
    let kinds = read_register!("mair_el1") & !0xff_0000 | device;
    let index = |address: u64, level: u32| (address >> (39 - 9 * level)) as usize % 512;
    // SAFETY: nessun altro usa le tabelle, che non sono ancora attive. Le righe di `MAIR_EL1` in uso
    // dal loader non cambiano: aggiunge quella dei dispositivi, che dichiara libera. Il kernel sta
    // nella metà superiore, quindi la metà inferiore si può sostituire. La configurazione in `TCR_EL1`, con
    // pagine da 4 KiB e 48 bit, è garantita dal protocollo Limine.
    unsafe {
        let tables = &mut *tables;
        tables[0][index(PHYSICAL, 0)] = entries::table(table(1));
        tables[1][index(PHYSICAL, 1)] = entries::table(table(2));
        tables[2][index(PHYSICAL, 2)] = entries::table(table(3));
        for device in [PHYSICAL, CLOCK_PHYSICAL] {
            tables[3][index(device, 3)] = entries::page(device, access, false);
        }
        asm!(
            "msr mair_el1, {kinds}",
            "dsb ishst",
            "msr ttbr0_el1, {root}",
            "isb",
            "tlbi vmalle1",
            "dsb nsh",
            "isb",
            kinds = in(reg) kinds,
            root = in(reg) root,
            options(nostack, preserves_flags)
        );
    }
    true
}

/// Indirizzo fisico di un indirizzo del kernel, secondo il processore. Va chiamata con gli interrupt disabilitati.
fn physical(address: u64) -> Option<u64> {
    const FAILED: u64 = 1;
    // SAFETY: chiede soltanto una traduzione, il cui esito sta in un registro.
    unsafe {
        asm!("at s1e1r, {}", "isb", in(reg) address, options(nostack, preserves_flags));
    }
    let result = read_register!("par_el1");
    (result & FAILED == 0).then_some((result & entries::ADDRESS_BITS) | (address % PAGE_SIZE))
}

impl fmt::Write for SerialPort {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for byte in text.bytes() {
            if byte == b'\n' {
                self.send(b'\r');
            }
            self.send(byte);
        }
        Ok(())
    }
}
