//! Chiamate al firmware: avvio dei processori, riavvio e spegnimento con l'interfaccia PSCI, difese con SMCCC.

use core::arch::asm;
use core::sync::atomic::{AtomicU8, Ordering};

use crate::speculation::Procedure;
use crate::{ControllerId, FirmwareCalls, PowerRegisters};

mod function {
    pub(super) const VERSION: u32 = 0x8400_0000;
    pub(super) const START_PROCESSOR: u32 = 0xc400_0003;
    pub(super) const PROCESSOR_STATE: u32 = 0xc400_0004;
    pub(super) const POWER_OFF: u32 = 0x8400_0008;
    pub(super) const RESTART: u32 = 0x8400_0009;
    pub(super) const FEATURES: u32 = 0x8400_000a;
    pub(super) const INTERFACE_VERSION: u32 = 0x8000_0000;
    pub(super) const INTERFACE_FEATURES: u32 = 0x8000_0001;
}

/// Procedura `SMCCC_ARCH_WORKAROUND_1`, che scarta le previsioni dei salti.
pub(super) const FORGET_PREDICTIONS: u32 = 0x8000_8000;
/// Procedura `SMCCC_ARCH_WORKAROUND_3`, che ne cancella anche la cronologia.
pub(super) const FORGET_HISTORY: u32 = 0x8000_3fff;

/// Bit `E2H` e `TGE` di `HCR_EL2`: il kernel usa il livello di eccezione 2 come se fosse l'1.
pub(super) const VHE: u64 = 1 << 34 | 1 << 27;

const NONE: u8 = 0;
const HYPERVISOR: u8 = 1;
const SECURE_MONITOR: u8 = 2;

/// Istruzione da usare, [`NONE`] se il firmware non offre l'interfaccia.
static CALLS: AtomicU8 = AtomicU8::new(NONE);

/// Riceve dal kernel come chiamare il firmware, secondo le tabelle ACPI.
pub fn set_firmware_calls(calls: Option<FirmwareCalls>) {
    let kind = match calls {
        None => NONE,
        Some(FirmwareCalls::Hypervisor) => HYPERVISOR,
        Some(FirmwareCalls::SecureMonitor) => SECURE_MONITOR,
    };
    CALLS.store(kind, Ordering::Relaxed);
}

/// Chiama il firmware. `None` se non offre l'interfaccia.
fn call(function: u32, arguments: [u64; 3]) -> Option<i32> {
    let [first, second, third] = arguments;
    // SAFETY: le tabelle ACPI dichiarano che il firmware risponde a questa istruzione. Le funzioni usate qui non toccano
    // la memoria del kernel; il firmware può cambiare solo i registri indicati.
    unsafe {
        macro_rules! run {
            ($instruction:literal) => {{
                let result: u64;
                asm!(
                    $instruction,
                    inout("x0") u64::from(function) => result,
                    inout("x1") first => _,
                    inout("x2") second => _,
                    inout("x3") third => _,
                    clobber_abi("C"),
                    options(nostack)
                );
                // L'esito occupa 32 bit; gli altri non sono definiti.
                Some(result as u32 as i32)
            }};
        }
        match CALLS.load(Ordering::Relaxed) {
            HYPERVISOR => run!("hvc #0"),
            SECURE_MONITOR => run!("smc #0"),
            _ => None,
        }
    }
}

/// Avvia un processore spento dall'indirizzo fisico `entry`.
///
/// # Safety
///
/// `entry` deve contenere codice adatto a un processore senza tabelle di pagina.
pub(super) unsafe fn start(controller: ControllerId, entry: u64) {
    // Un errore non serve a chi chiama, che attende un segno di vita dal processore.
    let _ = call(function::START_PROCESSOR, [target(controller), entry, 0]);
}

/// Vero se il firmware dichiara spento il processore, o se non sa rispondere e quindi non può averlo avviato.
pub(super) fn is_off(controller: ControllerId) -> bool {
    const ON: i32 = 0;
    const PENDING: i32 = 2;
    !matches!(
        call(function::PROCESSOR_STATE, [target(controller), 0, 0]),
        Some(ON | PENDING)
    )
}

/// L'identificativo nella forma di `MPIDR_EL1`.
fn target(controller: ControllerId) -> u64 {
    let id = u64::from(controller.get());
    (id >> 24) << 32 | id & 0xff_ffff
}

/// Riavvia il computer attraverso il firmware. Se non ci riesce si ferma. Il registro, che ACPI prevede per i PC, non
/// si usa.
///
/// # Safety
///
/// Nessun dispositivo deve avere scritture in corso.
pub unsafe fn restart(_register: Option<(u16, u8)>) -> ! {
    let _ = call(function::RESTART, [0; 3]);
    super::halt()
}

/// Ferma gli altri processori e spegne il computer attraverso il firmware. Ritorna solo se non ci riesce, senza fermare
/// nulla quando l'interfaccia manca.
///
/// # Safety
///
/// Nessun dispositivo deve avere scritture in corso.
pub unsafe fn power_off(_registers: Option<PowerRegisters>) {
    if call(function::VERSION, [0; 3]).is_some_and(|version| version > 0) {
        super::stop_other_processors();
        let _ = call(function::POWER_OFF, [0; 3]);
    }
}

/// Chiede al firmware se il processore corrente ha bisogno di una delle sue procedure.
pub(super) fn procedure(function: u32) -> Procedure {
    /// Le versioni precedenti non prevedono domande.
    const FIRST_VERSION: i32 = 1 << 16;
    const FIRST_INTERFACE: i32 = 1 << 16 | 1;
    let at_least = |minimum| move |version: &i32| *version >= minimum;
    let answer = call(function::VERSION, [0; 3])
        .filter(at_least(FIRST_VERSION))
        .and_then(|_| {
            call(
                function::FEATURES,
                [function::INTERFACE_VERSION.into(), 0, 0],
            )
        })
        .filter(at_least(0))
        .and_then(|_| call(function::INTERFACE_VERSION, [0; 3]))
        .filter(at_least(FIRST_INTERFACE))
        .and_then(|_| call(function::INTERFACE_FEATURES, [function.into(), 0, 0]));
    Procedure::from_answer(answer)
}

pub(super) fn is_hypervisor() -> bool {
    CALLS.load(Ordering::Relaxed) == HYPERVISOR
}

/// Scarta le previsioni dei salti del processore corrente, se [`procedure`] ne ha indicato la necessità.
pub(super) fn forget_predictions() {
    let _ = call(FORGET_PREDICTIONS, [0; 3]);
}
