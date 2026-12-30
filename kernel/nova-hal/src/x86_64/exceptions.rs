//! Eccezioni del processore.
//!
//! Ogni eccezione entra da un breve tratto di assembly che salva i registri e chiama
//! [`dispatch`]. Rust offre una convenzione di chiamata dedicata, ma solo nella versione nightly.

use core::arch::{asm, naked_asm};
use core::cell::UnsafeCell;
use core::fmt;
use core::mem;
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};

use super::segments::{self, CODE_SELECTOR, EntryActions, FaultStack, TablePointer};
use super::user::{self, SYSTEM_CALL};
use super::{defenses, interrupts, processors};
use crate::{DEVICE_INTERRUPTS, Fault, PAGE_SIZE};

/// Eccezioni definite dal processore.
const VECTORS: usize = 32;
/// Voci della tabella: una per ogni numero possibile.
const GATES_COUNT: usize = 256;
const NON_MASKABLE: u8 = 2;
const DOUBLE_FAULT: u8 = 8;
const PAGE_FAULT: u8 = 14;
const MACHINE_CHECK: u8 = 18;
const BREAKPOINT: u8 = 3;
const INVALID_INSTRUCTION: u8 = 6;

/// Nome di ogni eccezione, secondo il numero assegnato dal processore.
const NAMES: [&str; VECTORS] = [
    "divisione non valida (#DE)",
    "debug (#DB)",
    "interrupt non mascherabile (NMI)",
    "punto di interruzione (#BP)",
    "overflow (#OF)",
    "indice fuori dai limiti (#BR)",
    "istruzione non valida (#UD)",
    "unità in virgola mobile non disponibile (#NM)",
    "doppio errore (#DF)",
    "eccezione riservata 9",
    "TSS non valido (#TS)",
    "segmento non presente (#NP)",
    "errore di stack (#SS)",
    "protezione generale (#GP)",
    "errore di pagina (#PF)",
    "eccezione riservata 15",
    "errore in virgola mobile (#MF)",
    "accesso non allineato (#AC)",
    "errore hardware (#MC)",
    "errore SIMD (#XM)",
    "errore di virtualizzazione (#VE)",
    "protezione del flusso di controllo (#CP)",
    "eccezione riservata 22",
    "eccezione riservata 23",
    "eccezione riservata 24",
    "eccezione riservata 25",
    "eccezione riservata 26",
    "eccezione riservata 27",
    "eccezione dell'hypervisor (#HV)",
    "comunicazione con l'hypervisor (#VC)",
    "errore di sicurezza (#SX)",
    "eccezione riservata 31",
];

/// Registri salvati all'ingresso: prima quelli messi da [`stub`] e [`enter_kernel`], poi
/// quelli messi dal processore.
#[repr(C)]
struct Frame {
    r15: u64,
    r14: u64,
    r13: u64,
    r12: u64,
    r11: u64,
    r10: u64,
    r9: u64,
    r8: u64,
    rbp: u64,
    rdi: u64,
    rsi: u64,
    rdx: u64,
    rcx: u64,
    rbx: u64,
    rax: u64,
    vector: u64,
    error: u64,
    rip: u64,
    cs: u64,
    rflags: u64,
    rsp: u64,
    ss: u64,
}

impl Frame {
    fn is_user(&self) -> bool {
        self.cs & 3 == 3
    }

    fn position(&self) -> user::Position {
        user::Position {
            instruction: self.rip,
            stack: self.rsp,
            flags: self.rflags,
        }
    }
}

/// Eccezione da segnalare. Il testo comprende il motivo e i registri.
pub struct Exception {
    vector: u8,
    /// Indirizzo che ha causato un errore di pagina.
    address: u64,
    frame: Frame,
}

impl Exception {
    #[must_use]
    pub fn is_breakpoint(&self) -> bool {
        self.vector == BREAKPOINT
    }

    /// Indica se l'errore viene da un programma e non dal kernel. Gli errori hardware e i doppi
    /// errori restano del kernel in ogni caso.
    #[must_use]
    pub fn is_from_user(&self) -> bool {
        self.frame.is_user() && !matches!(self.vector, NON_MASKABLE | DOUBLE_FAULT | MACHINE_CHECK)
    }

    /// Numero dell'eccezione, definito dal processore.
    #[must_use]
    pub fn vector(&self) -> u8 {
        self.vector
    }

    /// Indirizzo che un programma ha usato in una pagina assente.
    #[must_use]
    pub fn missing_page(&self) -> Option<u64> {
        let is_missing =
            self.is_from_user() && self.vector == PAGE_FAULT && self.frame.error & 1 == 0;
        is_missing.then_some(self.address)
    }

    /// Indirizzo che un programma ha cercato di modificare in una pagina presente.
    #[must_use]
    pub fn refused_write(&self) -> Option<u64> {
        const PRESENT_WRITE_USER: u64 = 0b111;
        let is_refused = self.is_from_user()
            && self.vector == PAGE_FAULT
            && self.frame.error == PRESENT_WRITE_USER;
        is_refused.then_some(self.address)
    }

    /// Indirizzo dell'istruzione interrotta.
    #[must_use]
    pub fn instruction(&self) -> u64 {
        self.frame.rip
    }
}

impl fmt::Display for Exception {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let frame = &self.frame;
        formatter.write_str(NAMES[usize::from(self.vector) % VECTORS])?;
        if self.vector == PAGE_FAULT {
            write!(
                formatter,
                ", {} all'indirizzo {:#x}, {}",
                access(frame.error),
                self.address,
                if frame.error & 1 == 0 {
                    "pagina assente"
                } else {
                    "accesso vietato"
                }
            )?;
        }
        write!(
            formatter,
            "\n  codice {:#x}  rip {:#018x}  cs {:#x}  rflags {:#x}  rsp {:#018x}  ss {:#x}",
            frame.error, frame.rip, frame.cs, frame.rflags, frame.rsp, frame.ss
        )?;
        let registers = [
            ("rax", frame.rax),
            ("rbx", frame.rbx),
            ("rcx", frame.rcx),
            ("rdx", frame.rdx),
            ("rsi", frame.rsi),
            ("rdi", frame.rdi),
            ("rbp", frame.rbp),
            ("r8 ", frame.r8),
            ("r9 ", frame.r9),
            ("r10", frame.r10),
            ("r11", frame.r11),
            ("r12", frame.r12),
            ("r13", frame.r13),
            ("r14", frame.r14),
            ("r15", frame.r15),
        ];
        for (index, (name, value)) in registers.into_iter().enumerate() {
            let separator = if index % 4 == 0 { "\n  " } else { "  " };
            write!(formatter, "{separator}{name} {value:#018x}")?;
        }
        Ok(())
    }
}

/// Tipo di accesso descritto dal codice di un errore di pagina.
fn access(error: u64) -> &'static str {
    if error & (1 << 4) != 0 {
        "esecuzione"
    } else if error & (1 << 1) != 0 {
        "scrittura"
    } else {
        "lettura"
    }
}

/// Voce della tabella delle eccezioni.
#[repr(C)]
#[derive(Clone, Copy)]
struct Gate([u64; 2]);

impl Gate {
    const EMPTY: Self = Self([0; 2]);

    fn new(handler: u64, stack: Option<FaultStack>) -> Self {
        Self::with_privilege(handler, stack, 0)
    }

    /// `privilege` indica chi può usare la voce con un'istruzione: 0 solo il kernel, 3 chiunque.
    fn with_privilege(handler: u64, stack: Option<FaultStack>, privilege: u64) -> Self {
        /// Presente, con gli interrupt disabilitati durante la gestione.
        const INTERRUPT_GATE: u64 = 0x8e;
        let stack = stack.map_or(0, |stack| stack as u64);
        Self([
            handler & 0xffff
                | u64::from(CODE_SELECTOR) << 16
                | stack << 32
                | (INTERRUPT_GATE | privilege << 5) << 40
                | (handler >> 16 & 0xffff) << 48,
            handler >> 32,
        ])
    }
}

/// Occupa da sola una pagina, presente anche nelle tabelle dei programmi.
#[repr(C, align(4096))]
struct Gates(UnsafeCell<[Gate; GATES_COUNT]>);

const _: () = assert!(size_of::<Gates>() == PAGE_SIZE as usize);

/// Indirizzo della tabella.
pub(super) fn gates_page() -> u64 {
    GATES.0.get().addr() as u64
}

// SAFETY: la tabella si modifica solo in `load`, chiamata una volta; poi la legge il processore.
unsafe impl Sync for Gates {}

static GATES: Gates = Gates(UnsafeCell::new([Gate::EMPTY; GATES_COUNT]));
static HANDLER: AtomicPtr<()> = AtomicPtr::new(ptr::null_mut());

/// # Safety
///
/// Va chiamata una sola volta, dopo il caricamento dei segmenti, con gli interrupt disabilitati e
/// un solo processore.
pub(super) unsafe fn load(on_exception: fn(&Exception)) {
    HANDLER.store(on_exception as *mut (), Ordering::Relaxed);

    // Un numero senza gestore provoca un'eccezione, che il kernel segnala.
    let mut gates = [Gate::EMPTY; GATES_COUNT];
    for ((vector, gate), stub) in (0..).zip(&mut gates).zip(STUBS) {
        let stack = match vector {
            DOUBLE_FAULT => Some(FaultStack::DoubleFault),
            NON_MASKABLE => Some(FaultStack::NonMaskable),
            MACHINE_CHECK => Some(FaultStack::MachineCheck),
            _ => None,
        };
        *gate = Gate::new(stub as usize as u64, stack);
    }

    for (vector, stub) in INTERRUPT_STUBS.into_iter().chain(DEVICE_STUBS) {
        gates[usize::from(vector)] = Gate::new(stub as usize as u64, None);
    }

    // L'unica voce che i programmi possono richiamare.
    gates[usize::from(SYSTEM_CALL)] = Gate::with_privilege(
        stub::<SYSTEM_CALL, 0, 0> as *const () as usize as u64,
        None,
        3,
    );

    // SAFETY: per contratto nessun altro accede alla tabella. Le voci indicano codice del kernel, il
    // suo selettore e stack già registrati.
    unsafe {
        GATES.0.get().write(gates);
        load_table();
    }
}

/// Collega la tabella al processore corrente.
///
/// # Safety
///
/// Va chiamata dopo [`load`] e dopo il caricamento dei segmenti del processore corrente.
pub(super) unsafe fn load_table() {
    let pointer = TablePointer {
        limit: (size_of::<[Gate; GATES_COUNT]>() - 1) as u16,
        base: GATES.0.get().addr() as u64,
    };
    // SAFETY: la tabella è statica, completa e non cambia più.
    unsafe {
        asm!("lidt [{}]", in(reg) &raw const pointer, options(readonly, nostack, preserves_flags));
    }
}

/// Uniforma lo stack: aggiunge un codice di errore nullo quando il processore non ne fornisce
/// uno, poi il numero dell'eccezione. Con `FAULT` il processore usa uno stack separato.
///
/// Le funzioni in questa sezione sono le uniche del kernel presenti nelle tabelle dei programmi,
/// quando sono separate: prima di aver cambiato tabelle non possono usare altro.
#[unsafe(naked)]
#[unsafe(link_section = ".entry")]
unsafe extern "C" fn stub<const VECTOR: u8, const HAS_CODE: u8, const FAULT: u8>() {
    naked_asm!(
        ".if {has_code} == 0",
        "push 0",
        ".endif",
        "push {vector}",
        ".if {fault} == 0",
        "jmp {enter}",
        ".else",
        "jmp {enter_fault}",
        ".endif",
        has_code = const HAS_CODE,
        fault = const FAULT,
        vector = const VECTOR,
        enter = sym enter_kernel,
        enter_fault = sym enter_after_fault,
    )
}

/// Completa [`Frame`], chiama [`dispatch`] e, se ritorna, riprende l'esecuzione interrotta.
///
/// Da un programma arriva sullo stack di ingresso del processore: qui passa alle tabelle del kernel e
/// allo stack del thread, applica le difese e solo dopo esegue altro codice.
#[unsafe(naked)]
#[unsafe(link_section = ".entry")]
unsafe extern "C" fn enter_kernel() {
    naked_asm!(
        "test byte ptr [rsp + 24], 3",
        "jnz 2f",

        // Dal kernel: tabelle, stack e difese sono già i suoi.
        "push rax",
        "push rbx",
        "push rcx",
        "push rdx",
        "push rsi",
        "push rdi",
        "push rbp",
        "push r8",
        "push r9",
        "push r10",
        "push r11",
        "push r12",
        "push r13",
        "push r14",
        "push r15",
        // Un programma non deve poter percorrere in anticipo questa strada.
        "lfence",
        "mov rdi, rsp",
        // Il codice interrotto può aver cambiato i flag, per esempio quello che sospende la
        // protezione delle pagine utente: si riparte da valori noti, a interrupt disabilitati.
        "push 2",
        "popfq",
        // Il processore allinea lo stack a 16 byte e vi scrive 5 valori; con gli altri 17 di `Frame`
        // l'allineamento resta quello richiesto dalla chiamata.
        "call {dispatch}",
        "pop r15",
        "pop r14",
        "pop r13",
        "pop r12",
        "pop r11",
        "pop r10",
        "pop r9",
        "pop r8",
        "pop rbp",
        "pop rdi",
        "pop rsi",
        "pop rdx",
        "pop rcx",
        "pop rbx",
        "pop rax",
        "add rsp, 16",
        "iretq",

        "2:",
        "push rax",
        "push rbx",
        "push rcx",
        "push rdx",
        "mov rbx, rsp",
        "and rbx, -{page}",
        "mov rax, [rbx + {kernel_root}]",
        "test rax, rax",
        "jz 3f",
        "mov cr3, rax",
        "3:",
        "mov rdx, rsp",
        "mov rsp, [rbx + {kernel_stack}]",
        "push qword ptr [rdx + 80]",
        "push qword ptr [rdx + 72]",
        "push qword ptr [rdx + 64]",
        "push qword ptr [rdx + 56]",
        "push qword ptr [rdx + 48]",
        "push qword ptr [rdx + 40]",
        "push qword ptr [rdx + 32]",
        "push qword ptr [rdx + 24]",
        "push qword ptr [rdx + 16]",
        "push qword ptr [rdx + 8]",
        "push qword ptr [rdx]",
        // La pagina di ingresso può essere leggibile da altri programmi: nessun registro vi resta.
        "mov qword ptr [rdx], 0",
        "mov qword ptr [rdx + 8], 0",
        "mov qword ptr [rdx + 16], 0",
        "mov qword ptr [rdx + 24], 0",
        "push rsi",
        "push rdi",
        "push rbp",
        "push r8",
        "push r9",
        "push r10",
        "push r11",
        "push r12",
        "push r13",
        "push r14",
        "push r15",

        // Prima di ogni ritorno da una funzione e di ogni salto indiretto.
        "test dword ptr [rbx + {actions}], {control}",
        "jz 4f",
        "mov ecx, {control_register}",
        "mov eax, [rbx + {kernel_control}]",
        "xor edx, edx",
        "wrmsr",
        "4:",
        "test dword ptr [rbx + {actions}], {barrier}",
        "jz 5f",
        "mov ecx, {prediction_register}",
        "mov eax, 1",
        "xor edx, edx",
        "wrmsr",
        "5:",
        "test dword ptr [rbx + {actions}], {history}",
        "jz 6f",
        "call {clear_history}",
        "6:",
        // I salti qui sopra non devono poter essere previsti male per saltare le difese.
        "lfence",

        // Il codice eseguito in anticipo non trova valori scelti dal programma.
        "xor eax, eax",
        "xor ebx, ebx",
        "xor ecx, ecx",
        "xor edx, edx",
        "xor esi, esi",
        "xor ebp, ebp",
        "xor r8d, r8d",
        "xor r9d, r9d",
        "xor r10d, r10d",
        "xor r11d, r11d",
        "xor r12d, r12d",
        "xor r13d, r13d",
        "xor r14d, r14d",
        "xor r15d, r15d",
        "mov rdi, rsp",
        "push 2",
        "popfq",
        "call {dispatch}",
        "jmp {return_to_user}",
        page = const PAGE_SIZE,
        kernel_root = const segments::KERNEL_ROOT,
        kernel_stack = const segments::KERNEL_STACK,
        actions = const segments::ACTIONS,
        kernel_control = const segments::KERNEL_CONTROL,
        control = const EntryActions::CONTROL.bits(),
        barrier = const EntryActions::BARRIER.bits(),
        history = const EntryActions::HISTORY.bits(),
        control_register = const defenses::SPECULATION_CONTROL,
        prediction_register = const defenses::PREDICTION_COMMAND,
        clear_history = sym clear_history,
        dispatch = sym dispatch,
        return_to_user = sym return_to_user,
    )
}

/// Riprende un programma. Lo stack contiene un [`Frame`] e gli interrupt sono disabilitati.
///
/// # Safety
///
/// Va raggiunta con un salto. Tabelle di pagina e stack del thread corrente devono essere già
/// indicati al codice di ingresso, e il [`Frame`] deve descrivere codice utente.
#[unsafe(naked)]
#[unsafe(link_section = ".entry")]
pub(super) unsafe extern "C" fn return_to_user() {
    naked_asm!(
        "pop r15",
        "pop r14",
        "pop r13",
        "pop r12",
        "pop r11",
        "pop r10",
        "pop r9",
        "pop r8",
        "pop rbp",
        "pop rdi",
        "pop rsi",
        // Il thread può aver cambiato processore. Il numero si legge come in `processor_index`.
        "mov edx, {index_selector}",
        "lsl edx, edx",
        "lea rbx, [rip + {entry_pages}]",
        "mov rbx, [rbx + rdx * 8]",

        "test dword ptr [rbx + {actions}], {control}",
        "jz 2f",
        "mov ecx, {control_register}",
        "mov eax, [rbx + {user_control}]",
        "xor edx, edx",
        "wrmsr",
        "2:",

        // Il resto passa allo stack di ingresso, l'unico presente anche nelle tabelle del programma.
        "mov rdx, rsp",
        "lea rsp, [rbx + {page}]",
        "push qword ptr [rdx + 80]",
        "push qword ptr [rdx + 72]",
        "push qword ptr [rdx + 64]",
        "push qword ptr [rdx + 56]",
        "push qword ptr [rdx + 48]",
        "push qword ptr [rdx + 40]",
        "push qword ptr [rdx + 32]",
        "push qword ptr [rdx + 24]",
        "push qword ptr [rdx + 16]",
        "push qword ptr [rdx + 8]",
        "push qword ptr [rdx]",
        "cmp qword ptr [rbx + {kernel_root}], 0",
        "je 3f",
        "mov rax, [rbx + {user_root}]",
        "mov cr3, rax",
        "3:",
        // Da qui si leggono solo dati del programma.
        "test dword ptr [rbx + {actions}], {buffers}",
        "jz 4f",
        "verw word ptr [rip + 5f]",
        "4:",
        "pop rdx",
        "pop rcx",
        "pop rbx",
        "pop rax",
        "mov qword ptr [rsp - 8], 0",
        "mov qword ptr [rsp - 16], 0",
        "mov qword ptr [rsp - 24], 0",
        "mov qword ptr [rsp - 32], 0",
        "add rsp, 16",
        "iretq",
        // L'istruzione cancella i buffer solo con un segmento valido, letto dalla memoria.
        "5:",
        ".word {data_selector}",
        index_selector = const segments::INDEX_SELECTOR,
        entry_pages = sym segments::ENTRY_PAGES,
        page = const PAGE_SIZE,
        actions = const segments::ACTIONS,
        user_control = const segments::USER_CONTROL,
        kernel_root = const segments::KERNEL_ROOT,
        user_root = const segments::USER_ROOT,
        control = const EntryActions::CONTROL.bits(),
        buffers = const EntryActions::BUFFERS.bits(),
        control_register = const defenses::SPECULATION_CONTROL,
        data_selector = const segments::DATA_SELECTOR,
    )
}

/// Come [`enter_kernel`], per gli errori che possono arrivare in ogni istante, anche con le tabelle
/// di un programma ancora attive nel kernel. Non riprende mai l'esecuzione interrotta.
#[unsafe(naked)]
#[unsafe(link_section = ".entry")]
unsafe extern "C" fn enter_after_fault() {
    naked_asm!(
        "push rax",
        "push rbx",
        "push rcx",
        "push rdx",
        "push rsi",
        "push rdi",
        "push rbp",
        "push r8",
        "push r9",
        "push r10",
        "push r11",
        "push r12",
        "push r13",
        "push r14",
        "push r15",
        "mov rdi, rsp",
        "mov rax, rsp",
        "and rax, -{page}",
        "mov rax, [rax + {kernel_root}]",
        "test rax, rax",
        "jz 2f",
        "mov cr3, rax",
        "2:",
        // Sopra i registri `load` ha scritto la fine dello stack vero.
        "mov rsp, [rdi + {frame}]",
        "push 2",
        "popfq",
        "call {dispatch}",
        "ud2",
        page = const PAGE_SIZE,
        kernel_root = const segments::KERNEL_ROOT,
        frame = const size_of::<Frame>(),
        dispatch = sym dispatch,
    )
}

/// Sostituisce la cronologia dei salti lasciata dal programma, che potrebbe guidare le previsioni nel
/// kernel (Branch History Injection). La sequenza e le ripetizioni sono quelle indicate da Intel per
/// i processori con la cronologia più lunga.
#[unsafe(naked)]
#[unsafe(link_section = ".entry")]
unsafe extern "C" fn clear_history() {
    naked_asm!(
        "mov ecx, 12",
        "call 2f",
        "lfence",
        "ret",
        ".balign 64",
        "2:",
        "call 3f",
        "ret",
        ".balign 64",
        "3:",
        "mov eax, 7",
        "4:",
        "jmp 5f",
        "nop",
        "5:",
        "sub eax, 1",
        "jnz 4b",
        "sub ecx, 1",
        "jnz 2b",
        "ret",
    )
}

/// # Safety
///
/// `frame` deve indicare i registri salvati da [`enter_kernel`] e dalle altre funzioni di ingresso.
unsafe extern "C" fn dispatch(frame: *mut Frame) {
    // SAFETY: garantito da chi chiama.
    let vector = unsafe { (*frame).vector } as u8;
    if vector == SYSTEM_CALL {
        // SAFETY: garantito da chi chiama; il riferimento non sopravvive alla chiamata.
        let frame = unsafe { &mut *frame };
        frame.rax = user::system_call(frame.rax, [frame.rdi, frame.rsi, frame.rdx]);
        return;
    }
    if usize::from(vector) >= VECTORS {
        interrupts::dispatch(vector);
        // SAFETY: garantito da chi chiama; il riferimento non sopravvive al blocco.
        let frame = unsafe { &mut *frame };
        if frame.is_user()
            && let Some(redirection) = user::before_return(Some(frame.position()))
        {
            frame.rip = redirection.entry;
            frame.rsp = redirection.stack;
            frame.rflags = user::FLAGS;
        }
        return;
    }

    if vector == NON_MASKABLE {
        processors::stop_if_requested();
    }

    if vector == INVALID_INSTRUCTION {
        // SAFETY: garantito da chi chiama; il riferimento non sopravvive al blocco.
        let frame = unsafe { &mut *frame };
        if frame.is_user()
            && let Some(redirection) = user::redirection(frame.position())
        {
            // Come l'istruzione `syscall` nei sistemi che la gestiscono, tranne `r11`.
            frame.rcx = frame.rip + user::FAST_CALL.len() as u64;
            frame.r11 = frame.rsp;
            frame.rip = redirection.entry;
            frame.rsp = redirection.stack;
            let _ = user::before_return(None);
            return;
        }
    }

    let address: u64;
    // SAFETY: leggere CR2 non ha effetti. Si legge subito, prima che un altro errore lo cambi.
    unsafe { asm!("mov {}, cr2", out(reg) address, options(nomem, nostack, preserves_flags)) };
    // SAFETY: garantito da chi chiama. La copia lascia intatti i registri da ripristinare.
    let frame = unsafe { frame.read() };
    let exception = Exception {
        vector,
        address,
        frame,
    };

    let handler = HANDLER.load(Ordering::Relaxed);
    if !handler.is_null() {
        // SAFETY: `load` vi scrive soltanto una funzione di questo tipo.
        let handler = unsafe { mem::transmute::<*mut (), fn(&Exception)>(handler) };
        handler(&exception);
    }
    if exception.is_from_user() {
        let _ = user::before_return(None);
    }
}

const STUBS: [unsafe extern "C" fn(); VECTORS] = [
    stub::<0, 0, 0>,
    stub::<1, 0, 0>,
    stub::<2, 0, 1>,
    stub::<3, 0, 0>,
    stub::<4, 0, 0>,
    stub::<5, 0, 0>,
    stub::<6, 0, 0>,
    stub::<7, 0, 0>,
    stub::<8, 1, 1>,
    stub::<9, 0, 0>,
    stub::<10, 1, 0>,
    stub::<11, 1, 0>,
    stub::<12, 1, 0>,
    stub::<13, 1, 0>,
    stub::<14, 1, 0>,
    stub::<15, 0, 0>,
    stub::<16, 0, 0>,
    stub::<17, 1, 0>,
    stub::<18, 0, 1>,
    stub::<19, 0, 0>,
    stub::<20, 0, 0>,
    stub::<21, 1, 0>,
    stub::<22, 0, 0>,
    stub::<23, 0, 0>,
    stub::<24, 0, 0>,
    stub::<25, 0, 0>,
    stub::<26, 0, 0>,
    stub::<27, 0, 0>,
    stub::<28, 0, 0>,
    stub::<29, 1, 0>,
    stub::<30, 1, 0>,
    stub::<31, 0, 0>,
];

const INTERRUPT_STUBS: [(u8, unsafe extern "C" fn()); 7] = [
    interrupt_stub::<{ interrupts::TIMER }>(),
    interrupt_stub::<{ interrupts::CONTROLLER_ERROR }>(),
    interrupt_stub::<{ interrupts::FLUSH }>(),
    interrupt_stub::<{ interrupts::WAKE }>(),
    interrupt_stub::<{ interrupts::SPURIOUS }>(),
    interrupt_stub::<{ interrupts::LEGACY_SPURIOUS[0] }>(),
    interrupt_stub::<{ interrupts::LEGACY_SPURIOUS[1] }>(),
];

macro_rules! device_stubs {
    ($($index:literal)*) => {
        [$(interrupt_stub::<{ interrupts::FIRST_DEVICE + $index }>(),)*]
    };
}

#[rustfmt::skip]
const DEVICE_STUBS: [(u8, unsafe extern "C" fn()); DEVICE_INTERRUPTS] = device_stubs!(
    0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15
    16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31
);

const fn interrupt_stub<const VECTOR: u8>() -> (u8, unsafe extern "C" fn()) {
    (VECTOR, stub::<VECTOR, 0, 0>)
}

/// Provoca un errore del processore, per verificare che venga segnalato. Ritorna solo dopo
/// [`Fault::Breakpoint`].
pub fn provoke(fault: Fault) {
    /// Indirizzo basso che il loader non mappa.
    const UNMAPPED: u64 = 0x1000;
    /// I bit alti non ripetono il bit 47: nessuna mappa può renderlo valido.
    const NOT_CANONICAL: u64 = 0x8000_0000_0000_0000;
    static DATA: [u8; 1] = [0xc3];

    // SAFETY: ogni istruzione provoca l'eccezione prima di modificare la memoria. Il riempimento
    // dello stack ne sovrascrive il contenuto, ma non ritorna.
    unsafe {
        match fault {
            Fault::Breakpoint => asm!("int3", options(nomem, nostack)),
            Fault::DivideByZero => asm!(
                "div {zero:e}",
                zero = in(reg) 0,
                inout("eax") 1 => _,
                inout("edx") 0 => _,
                options(nomem, nostack)
            ),
            Fault::InvalidInstruction => asm!("ud2", options(nomem, nostack)),
            Fault::InvalidAddress => {
                asm!("mov {0}, [{0}]", inout(reg) NOT_CANONICAL => _, options(nostack));
            }
            Fault::UnmappedMemory => {
                asm!("mov {0}, [{0}]", inout(reg) UNMAPPED => _, options(nostack));
            }
            Fault::WriteToCode => {
                asm!("mov byte ptr [{}], 0", in(reg) dispatch as *const u8, options(nostack));
            }
            Fault::ExecuteData => asm!("call {}", in(reg) &raw const DATA),
            Fault::ExecuteAt(address) => asm!("call {}", in(reg) address),
            Fault::StackOverflow => asm!("2:", "push rax", "jmp 2b", options(noreturn)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clearing_history_returns() {
        // SAFETY: la funzione usa solo due registri, che la convenzione C permette di modificare, e
        // lo stack.
        unsafe { clear_history() };
    }

    #[test]
    fn gate_splits_the_address() {
        let Gate(words) = Gate::new(0x1122_3344_5566_7788, Some(FaultStack::DoubleFault));
        assert_eq!(words, [0x5566_8e01_0008_7788, 0x1122_3344]);
        let Gate(words) = Gate::new(0x1000, None);
        assert_eq!(words, [0x0000_8e00_0008_1000, 0]);
    }

    #[test]
    fn page_fault_code_is_described() {
        assert_eq!(access(0b0_0000), "lettura");
        assert_eq!(access(0b0_0011), "scrittura");
        assert_eq!(access(0b1_0001), "esecuzione");
    }
}
