//! Segnali: chi li riceve, che effetto hanno e come raggiungono una funzione del programma.
//!
//! Un segnale arriva alla fine di una chiamata, durante un'attesa o, con un'interruzione del kernel, mentre il
//! programma calcola: vedere [`Linux::arm`]. La fine decisa da un altro processo è immediata. Gli errori del processore, come un accesso vietato, terminano sempre il programma.

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::arch::asm;
use core::arch::x86_64::__cpuid;
use core::time::Duration;

use nova_linux_abi::{Errno, encode, number};
use nova_linux_signals::{SIGNALS, bit};
use nova_rt::placed;

use super::{
    BAD_ACCESS, Linux, NANOSECONDS, RED_ZONE, Registers, USER, duration, receive_interruption,
};
use crate::processes::{OUTSIDE, Status};
use crate::threads::{Event, Pause, ThreadSignals, is_past};

pub(super) use nova_linux_signals::KILL;

pub(super) const PIPE: u64 = 13;
const ALARM: u64 = 14;
pub(super) const CHILD: u64 = 17;
/// Una chiamata che un filtro del programma non permette.
pub(super) const SYSTEM: u64 = 31;
const RESUME: u64 = 18;
const STOP: u64 = 19;
/// Sospendono il programma. I primi due sono Ctrl+Z e la lettura di chi non è in primo piano.
const POLITE_STOPS: u64 = bit(20) | bit(21) | bit(22);
const STOPS: u64 = bit(STOP) | POLITE_STOPS;
/// Istruzione errata, accesso fuori dai limiti, calcolo errato e accesso vietato: la libreria standard di Rust
/// ne riceve due in ogni programma, solo per spiegare un errore.
const EXCEPTIONS: u64 = bit(4) | bit(7) | bit(8) | bit(11);
const NEVER_BLOCKED: u64 = bit(KILL) | bit(STOP);
/// Senza una funzione propria non hanno effetto: figlio terminato, ripresa, dati urgenti e finestra
/// ridimensionata.
const HARMLESS: u64 = bit(CHILD) | bit(RESUME) | bit(23) | bit(28);

/// Azioni al posto di una funzione.
const DEFAULT: u64 = 0;
pub(super) const IGNORE: u64 = 1;

/// Opzioni di `sigaction`.
const ON_OWN_STACK: u64 = 0x0800_0000;
const RESTART: u64 = 0x1000_0000;
const NOT_BLOCKED: u64 = 0x4000_0000;
const ONCE: u64 = 0x8000_0000;

/// Stato e dimensione minima dello stack per i segnali.
const ACTIVE: u64 = 1;
const DISABLED: u64 = 2;
const SMALLEST_STACK: u64 = 2048;

/// Parole di ciò che una funzione trova sullo stack: indirizzo a cui tornare, contesto e informazioni.
const CONTEXT: usize = 1;
const REGISTERS: usize = CONTEXT + 5;
const VECTORS: usize = REGISTERS + 23;
const MASK: usize = CONTEXT + 37;
const INFORMATION: usize = CONTEXT + 38;
const FRAME: usize = INFORMATION + 16;

/// Che cosa si sa di un segnale in attesa.
#[derive(Clone, Copy, Default)]
pub(super) struct Information {
    code: i32,
    process: u64,
    /// Solo per la fine di un processo.
    status: u32,
    /// Solo per una chiamata non permessa: dato del filtro, istruzione e numero.
    filtered: Option<(u16, u64, u64)>,
}

impl Information {
    pub(super) fn filtered(data: u16, instruction: u64, call: u64) -> Self {
        const BY_FILTER: i32 = 1;
        Self {
            code: BY_FILTER,
            filtered: Some((data, instruction, call)),
            ..Self::default()
        }
    }

    fn to_words(self, signal: u64) -> [u64; 16] {
        /// x86-64, nel formato di Linux.
        const MACHINE: u64 = 0xc000_003e;
        let mut words = [0; 16];
        words[0] = signal;
        words[1] = self.code.cast_unsigned().into();
        if let Some((data, instruction, call)) = self.filtered {
            words[0] |= u64::from(data) << 32;
            words[2] = instruction;
            words[3] = call & 0xffff_ffff | MACHINE << 32;
            return words;
        }
        // Tutti i processi hanno lo stesso utente.
        words[2] = self.process | USER << 32;
        words[3] = self.status.into();
        words
    }
}

/// Segnali del processo. Quelli di un solo thread sono in [`ThreadSignals`].
pub(super) struct Signals {
    /// Ciò che il programma ha chiesto per ogni segnale, a partire dal numero 1.
    pub(super) actions: [[u64; 4]; SIGNALS],
    pub(super) pending: u64,
    information: [Information; SIGNALS],
    pub(super) threads: Vec<Rc<ThreadSignals>>,
    /// Prossima scadenza di `alarm` e `setitimer`, e intervallo con cui si ripete.
    timer: Option<(Duration, Duration)>,
}

impl Signals {
    pub(super) fn new() -> Self {
        Self {
            actions: [[0; 4]; SIGNALS],
            pending: 0,
            information: [Information::default(); SIGNALS],
            threads: Vec::new(),
            timer: None,
        }
    }

    fn select(&self, matches: impl Fn(u64, &[u64; 4]) -> bool) -> u64 {
        (1..=SIGNALS as u64)
            .zip(&self.actions)
            .filter(|(signal, action)| matches(*signal, action))
            .fold(0, |set, (signal, _)| set | bit(signal))
    }

    pub(super) fn ignored(&self) -> u64 {
        self.select(|_, action| action[0] == IGNORE)
    }

    pub(super) fn ignore(&mut self, set: u64) {
        for (signal, action) in (1..=SIGNALS as u64).zip(&mut self.actions) {
            if set & bit(signal) != 0 {
                action[0] = IGNORE;
            }
        }
    }

    fn blocked_by_all(&self) -> u64 {
        self.threads
            .iter()
            .fold(u64::MAX, |set, thread| set & thread.blocked.get())
    }

    /// Le attese devono accorgersi di ciò che arriva da fuori.
    fn listens(&self) -> bool {
        let handled = self.select(|_, action| action[0] > IGNORE);
        handled & !EXCEPTIONS != 0 || self.threads.iter().any(|thread| thread.wanted.get() != 0)
    }
}

/// Il contenuto dei registri vettoriali, come lo trova un programma su Linux: nel formato del processore, con una
/// descrizione nella parte che questo non usa.
#[repr(C, align(64))]
struct Vectors([u8; Self::SIZE]);

impl Vectors {
    /// Registri x87 e SSE.
    const BASIC: usize = 512;
    /// Anche quelli AVX.
    const WIDE: usize = 832;
    const SIZE: usize = Self::WIDE + 4;
    /// Parti di cui NOVA OS permette l'uso.
    const COMPONENTS: u32 = 0b111;
    const DESCRIPTION: usize = 464;
    /// Segnano l'inizio della descrizione e la fine dei registri AVX.
    const START: u32 = 0x4650_5853;
    const END: u32 = 0x4650_5845;

    /// Il processore ha i registri AVX e il sistema ne permette l'uso.
    fn is_wide() -> bool {
        __cpuid(1).ecx & 1 << 27 != 0
    }

    /// Byte che contano.
    fn length() -> usize {
        if Self::is_wide() {
            Self::SIZE
        } else {
            Self::BASIC
        }
    }

    fn save() -> Self {
        let mut vectors = Self([0; Self::SIZE]);
        let area = &raw mut vectors.0;
        if !Self::is_wide() {
            // SAFETY: scrive 512 byte allineati. I registri sono quelli del programma: questo non li usa.
            unsafe { asm!("fxsave64 [{}]", in(reg) area, options(nostack, preserves_flags)) };
            return vectors;
        }
        // SAFETY: come sopra, per 832 byte.
        unsafe {
            asm!("xsave64 [{}]", in(reg) area, in("eax") Self::COMPONENTS, in("edx") 0, options(nostack, preserves_flags));
        }
        let description = [
            Self::START,
            Self::SIZE as u32,
            Self::COMPONENTS,
            0,
            Self::WIDE as u32,
        ];
        for (index, word) in description.into_iter().enumerate() {
            vectors.set_word(Self::DESCRIPTION + 4 * index, word);
        }
        vectors.set_word(Self::WIDE, Self::END);
        vectors
    }

    fn word(&self, offset: usize) -> u32 {
        let bytes = self.0[offset..].first_chunk().copied();
        u32::from_le_bytes(bytes.unwrap_or_default())
    }

    fn set_word(&mut self, offset: usize, value: u32) {
        self.0[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    /// Un programma può aver scritto qualunque valore.
    fn restore(mut self) {
        /// Prima metà di `MXCSR`: gli altri bit sono riservati, e il processore li rifiuta.
        const CONTROL: core::ops::Range<usize> = 26..28;
        self.0[CONTROL].fill(0);
        if !Self::is_wide() {
            // SAFETY: legge 512 byte allineati e senza bit riservati. I registri sono del programma.
            unsafe {
                asm!("fxrstor64 [{}]", in(reg) &raw const self.0, options(nostack, preserves_flags));
            }
            return;
        }
        let is_complete = self.word(Self::DESCRIPTION) == Self::START
            && self.word(Self::DESCRIPTION + 4) == Self::SIZE as u32
            && self.word(Self::WIDE) == Self::END;
        // Senza la descrizione valgono solo i primi 512 byte, e i registri AVX tornano a zero.
        let present = if is_complete {
            self.word(Self::BASIC) & Self::COMPONENTS
        } else {
            0b11
        };
        self.0[Self::BASIC..Self::BASIC + 64].fill(0);
        self.set_word(Self::BASIC, present);
        // SAFETY: legge 832 byte allineati, con una descrizione delle sole parti attive. Per il resto come sopra.
        unsafe {
            asm!("xrstor64 [{}]", in(reg) &raw const self.0, in("eax") Self::COMPONENTS, in("edx") 0, options(nostack, preserves_flags));
        }
    }
}

impl Linux {
    pub(super) fn set_action(&mut self, signal: u64, new: u64, old: u64) -> Result<u64, Errno> {
        let index = signal.wrapping_sub(1) as usize;
        if index >= SIGNALS || new != 0 && [KILL, STOP].contains(&signal) {
            return Err(Errno::Invalid);
        }
        let action = match new {
            0 => self.signals.actions[index],
            _ => self.memory.read_words(new)?,
        };
        if old != 0 {
            let previous = self.signals.actions[index];
            self.memory.write_words(old, &previous)?;
        }
        let listened = self.signals.listens();
        self.signals.actions[index] = action;
        // Un segnale che ora si ignora non arriva più, neanche se attendeva.
        if self.is_ignored(signal) {
            self.signals.pending &= !bit(signal);
            for thread in &self.signals.threads {
                thread.pending.set(thread.pending.get() & !bit(signal));
            }
        }
        if !listened && self.signals.listens() {
            self.wake_all();
        }
        self.publish();
        Ok(0)
    }

    pub(super) fn block_signals(&mut self, how: u64, new: u64, old: u64) -> Result<u64, Errno> {
        let previous = self.thread.signals.blocked.get();
        let blocked = match new {
            0 => previous,
            _ => {
                let [set] = self.memory.read_words(new)?;
                match how {
                    0 => previous | set,
                    1 => previous & !set,
                    2 => set,
                    _ => return Err(Errno::Invalid),
                }
            }
        };
        if old != 0 {
            self.memory.write_words(old, &[previous])?;
        }
        self.set_blocked(blocked);
        Ok(0)
    }

    pub(super) fn set_blocked(&mut self, blocked: u64) {
        let blocked = blocked & !NEVER_BLOCKED;
        let added = blocked & !self.thread.signals.blocked.get();
        self.thread.signals.blocked.set(blocked);
        // Un segnale già annunciato a questo thread può spettare a un altro.
        self.announce(self.signals.pending & added);
        self.publish();
    }

    /// Dopo ogni modifica ad azioni e segnali bloccati, tranne quelle temporanee del nuovo processo di `vfork`.
    pub(super) fn publish(&self) {
        if self.original.is_none()
            && let Some(link) = &self.processes.up
        {
            let signals = &self.signals;
            let fatal = signals.select(|signal, action| {
                action[0] == DEFAULT && (HARMLESS | STOPS) & bit(signal) == 0
            });
            link.set_fatal(fatal & !signals.blocked_by_all());
        }
    }

    pub(super) fn is_ignored(&self, signal: u64) -> bool {
        // Nessuno potrebbe riprendere il primo processo.
        let is_polite = POLITE_STOPS & bit(signal) != 0 && self.processes.parent == OUTSIDE;
        match self.signals.actions[signal as usize - 1][0] {
            IGNORE => true,
            DEFAULT => HARMLESS & bit(signal) != 0 || is_polite,
            _ => false,
        }
    }

    /// Il thread attuale finisce: i segnali del processo che gli spettavano passano a un altro.
    pub(super) fn remove_thread(&mut self) {
        let own = Rc::clone(&self.thread.signals);
        self.signals
            .threads
            .retain(|thread| !Rc::ptr_eq(thread, &own));
        self.announce(self.signals.pending);
        self.publish();
    }

    /// Fa controllare di nuovo a ogni thread se deve ancora attendere.
    pub(super) fn wake_all(&mut self) {
        for thread in &self.signals.threads {
            self.futexes.notify(thread);
        }
    }

    /// Avvisa, per ogni segnale del processo, un thread che lo può ricevere.
    fn announce(&mut self, signals: u64) {
        for signal in 1..=SIGNALS as u64 {
            if signals & bit(signal) != 0 {
                let mut threads = self.signals.threads.iter();
                if let Some(thread) = threads.find(|thread| thread.accepts(signal)) {
                    self.futexes.notify(thread);
                }
            }
        }
    }

    /// Un segnale per tutto il processo, o solo per `thread`.
    fn post(&mut self, signal: u64, thread: Option<Rc<ThreadSignals>>, information: Information) {
        if signal == RESUME {
            self.set_stopped(None);
        }
        let is_accepted = match &thread {
            Some(thread) => thread.accepts(signal),
            None => (self.signals.threads.iter()).any(|thread| thread.accepts(signal)),
        };
        if is_accepted {
            let is_wanted =
                (self.signals.threads.iter()).any(|thread| thread.wanted.get() & bit(signal) != 0);
            if !is_wanted && self.is_ignored(signal) {
                return;
            }
            // Finisce subito, anche se il thread che lo riceverebbe non chiama il sistema.
            if !is_wanted && self.signals.actions[signal as usize - 1][0] == DEFAULT {
                self.finish(signal);
                return;
            }
        }
        self.signals.information[signal as usize - 1] = information;
        match thread {
            Some(thread) => {
                thread.pending.set(thread.pending.get() | bit(signal));
                self.futexes.notify(&thread);
            }
            None => {
                self.signals.pending |= bit(signal);
                self.announce(bit(signal));
            }
        }
    }

    /// L'effetto di un segnale senza una funzione propria: sospende o termina il programma.
    fn finish(&mut self, signal: u64) {
        if STOPS & bit(signal) != 0 {
            self.set_stopped(Some(signal as u8));
        } else {
            self.ending = Some(Status::Signal(signal as u8));
        }
    }

    /// Sospende il programma con il segnale indicato, o lo riprende.
    fn set_stopped(&mut self, signal: Option<u8>) {
        if self.is_stopped == signal.is_some() {
            return;
        }
        self.is_stopped = signal.is_some();
        if let Some(link) = &self.processes.up {
            link.set_stopped(signal);
        }
        self.wake_all();
    }

    /// Un segnale dovuto alla chiamata in corso.
    pub(super) fn raise(&mut self, signal: u64) {
        let information = Information {
            process: self.processes.number,
            ..Information::default()
        };
        self.post(signal, Some(Rc::clone(&self.thread.signals)), information);
    }

    /// Un segnale che il programma non può rimandare: senza una funzione che lo riceva finisce.
    pub(super) fn force(
        &mut self,
        registers: &mut Registers,
        signal: u64,
        information: Information,
    ) {
        let action = self.signals.actions[signal as usize - 1];
        let is_blocked = self.thread.signals.blocked.get() & bit(signal) != 0;
        self.signals.information[signal as usize - 1] = information;
        if is_blocked
            || [DEFAULT, IGNORE].contains(&action[0])
            || self.enter(registers, signal, action).is_err()
        {
            self.ending = Some(Status::Signal(signal as u8));
        }
    }

    /// `kill`: zero indica questo processo e quelli che ha avviato, come un numero negativo che indichi il suo
    /// gruppo.
    pub(super) fn send_signal(&mut self, target: u64, signal: u64) -> Result<u64, Errno> {
        if signal > SIGNALS as u64 {
            return Err(Errno::Invalid);
        }
        let own = self.processes.number;
        let target = i64::from(target as i32);
        if target <= 0
            && target != -1
            && let Some(result) = self.signal_group(target.unsigned_abs(), signal)
        {
            return result;
        }
        if target == 0 || target == -1 || target.unsigned_abs() == own && target < 0 {
            self.processes.send_to_all(signal)?;
            if signal != 0 && target != -1 {
                self.send_to_self(signal);
            }
            return Ok(0);
        }
        // Ogni altro gruppo ha un solo processo.
        let target = target.unsigned_abs();
        if target != own {
            // Il primo processo non vede chi lo ha avviato.
            if self.guard.is_first && target == self.processes.parent {
                return Err(Errno::Search);
            }
            return self.processes.send(target, signal).map(|()| 0);
        }
        if signal != 0 {
            self.send_to_self(signal);
        }
        Ok(0)
    }

    fn send_to_self(&mut self, signal: u64) {
        let information = Information {
            process: self.processes.number,
            ..Information::default()
        };
        self.post(signal, None, information);
    }

    /// `tkill` e `tgkill`.
    pub(super) fn send_to_thread(&mut self, number: u64, signal: u64) -> Result<u64, Errno> {
        const FROM_THREAD: i32 = -6;
        if signal > SIGNALS as u64 {
            return Err(Errno::Invalid);
        }
        let thread = if number == self.thread.number {
            Some(&self.thread.signals)
        } else {
            let mut threads = self.signals.threads.iter();
            threads.find(|thread| thread.number.get() == number)
        };
        let thread = Rc::clone(thread.ok_or(Errno::Search)?);
        if signal != 0 {
            let information = Information {
                code: FROM_THREAD,
                process: self.processes.number,
                ..Information::default()
            };
            self.post(signal, Some(thread), information);
        }
        Ok(0)
    }

    /// Raccoglie ciò che è arrivato da altri processi e dal tempo.
    pub(super) fn collect(&mut self) {
        if self.is_waiting_for_children() {
            self.processes.update();
        }
        if self.processes.update_stopped() {
            // Lo può attendere un altro thread.
            self.wake_all();
        }
        for (process, signals) in self.processes.receive() {
            for signal in 1..=SIGNALS as u64 {
                if signals & bit(signal) != 0 {
                    let information = Information {
                        process,
                        ..Information::default()
                    };
                    self.post(signal, None, information);
                }
            }
        }
        while let Some((process, status)) = self.processes.finished.pop() {
            let (code, status) = match status {
                Status::Code(code) => (1, code),
                Status::Signal(signal) => (2, signal),
                Status::Stopped(signal) => (5, signal),
                Status::Resumed => (6, RESUME as u8),
            };
            let information = Information {
                code,
                process,
                status: status.into(),
                ..Information::default()
            };
            self.post(CHILD, None, information);
        }
        if let Some((deadline, interval)) = self.signals.timer
            && is_past(Some(deadline))
        {
            const FROM_KERNEL: i32 = 0x80;
            // Le scadenze già passate contano come una.
            self.signals.timer =
                (!interval.is_zero()).then(|| (nova_rt::now() + interval, interval));
            let information = Information {
                code: FROM_KERNEL,
                ..Information::default()
            };
            self.post(ALARM, None, information);
        }
    }

    /// Il programma vuole sapere subito se un processo finisce.
    fn is_waiting_for_children(&self) -> bool {
        self.signals.actions[CHILD as usize - 1][0] > IGNORE
            || (self.signals.threads.iter())
                .any(|thread| (thread.blocked.get() | thread.wanted.get()) & bit(CHILD) != 0)
    }

    /// Fa arrivare i segnali anche mentre questo thread calcola senza chiamare il sistema. Un errore toglie solo questo.
    pub(super) fn arm(&mut self) {
        let deadline = self.signals.timer.map(|(deadline, _)| deadline);
        if self.thread.armed == Some(deadline) {
            return;
        }
        self.thread.armed = Some(deadline);
        let alarm = self.thread.signals.alarm();
        let inbox = self.processes.inbox().ok();
        let events = [alarm.as_deref(), inbox.as_deref()];
        let entry = receive_interruption as *const () as usize;
        // SAFETY: la funzione conserva i registri, e `run_thread` ha già stabilito lo stack.
        let _ = unsafe { placed::interrupt_on(entry, events, deadline) };
    }

    /// Fa finire la pausa anche quando arriva un segnale.
    pub(super) fn listen(&mut self, mut pause: Pause) -> Pause {
        /// Quando gli oggetti da attendere sono troppi si controlla di nuovo dopo questo tempo.
        const RETRY: Duration = Duration::from_millis(100);
        if matches!(pause.event, Event::Join(_)) {
            return pause;
        }
        // I blocchi tra thread sono frequenti: attendono altro solo se il programma riceve segnali.
        if matches!(pause.event, Event::Shared(..)) {
            // Dura poco, e poi si controlla di nuovo.
            return pause;
        }
        let is_flag = matches!(pause.event, Event::Flag(_));
        let listens = self.signals.listens();
        self.futexes
            .use_alarm(&self.thread.signals, is_flag && listens);
        if is_flag && !listens {
            return pause;
        }
        let Some(alarm) = self.thread.signals.alarm() else {
            pause.limit(nova_rt::now() + RETRY);
            return pause;
        };
        if is_flag {
            pause.event = Event::Nothing;
        }
        pause.alarms[0] = Some(alarm);
        let children = self.is_waiting_for_children();
        match self.processes.watch(children) {
            Ok((inbox, handles)) => {
                pause.alarms[1] = Some(inbox);
                pause.children = handles;
            }
            Err(_) => pause.limit(nova_rt::now() + RETRY),
        }
        if let Some((deadline, _)) = self.signals.timer {
            pause.limit(deadline);
        }
        if !pause.fits() {
            pause.children.clear();
            pause.limit(nova_rt::now() + RETRY);
        }
        pause
    }

    /// Consegna al thread i segnali che può ricevere: uno alla volta, perché ogni funzione può bloccarne altri.
    /// Se ne esegue una, interrompe `pause`.
    pub(super) fn deliver(&mut self, registers: &mut Registers, pause: &mut Option<Pause>) {
        loop {
            let own = &self.thread.signals;
            let ready = (own.pending.get() | self.signals.pending) & !own.blocked.get();
            if ready == 0 {
                return;
            }
            let signal = u64::from(ready.trailing_zeros()) + 1;
            self.forget(signal);
            let action = self.signals.actions[signal as usize - 1];
            if self.is_ignored(signal) {
                continue;
            }
            if action[0] == DEFAULT {
                self.finish(signal);
                return;
            }
            if pause.take().is_some() {
                self.interrupt(registers, action[1] & RESTART != 0);
            }
            if self.enter(registers, signal, action).is_err() {
                // Lo stack non è utilizzabile.
                self.ending = Some(Status::Signal(BAD_ACCESS));
            }
            return;
        }
    }

    /// Toglie un segnale da quelli in attesa, prima da quelli del solo thread.
    fn forget(&mut self, signal: u64) {
        let own = &self.thread.signals.pending;
        if own.get() & bit(signal) != 0 {
            own.set(own.get() & !bit(signal));
        } else {
            self.signals.pending &= !bit(signal);
        }
    }

    /// Conclude la chiamata che attendeva. `registers` contiene il suo numero.
    fn interrupt(&mut self, registers: &mut Registers, restarts: bool) {
        /// Byte dell'istruzione `syscall`.
        const LENGTH: u64 = 2;
        let progress = &self.thread.progress;
        let has_deadline = matches!(progress.deadline, Some(Some(_)));
        self.futexes.cancel(progress);
        self.thread.signals.wanted.set(0);
        if progress.done > 0 {
            registers.value = progress.done;
            return;
        }
        let can_restart = match registers.value {
            number::READ
            | number::CONNECT
            | number::ACCEPT
            | number::ACCEPT4
            | number::SENDMSG
            | number::RECVMSG
            | number::WRITE
            | number::READV
            | number::WRITEV
            | number::SENDTO
            | number::RECVFROM
            | number::WAIT4
            | number::WAITID
            | number::FLOCK
            | number::FCNTL => true,
            number::FUTEX => !has_deadline,
            _ => false,
        };
        if can_restart && restarts {
            registers.instruction -= LENGTH;
            return;
        }
        self.write_rest(registers);
        registers.value = encode(Err(Errno::Interrupted));
    }

    /// Il tempo che mancava alla fine di `nanosleep`.
    fn write_rest(&mut self, registers: &Registers) {
        let [_, second, _, fourth, ..] = registers.arguments;
        let target = match registers.value {
            number::NANOSLEEP => second,
            number::CLOCK_NANOSLEEP if second & 1 == 0 => fourth,
            _ => 0,
        };
        if target != 0
            && let Some(Some(deadline)) = self.thread.progress.deadline
        {
            let rest = deadline.saturating_sub(nova_rt::now());
            // Un indirizzo errato lascia comunque l'interruzione come risultato.
            let _ = self.write_time(target, rest);
        }
    }

    /// Modifica i registri come se il programma avesse chiamato la funzione, e lascia sul suo stack ciò che
    /// serve per tornare.
    fn enter(
        &mut self,
        registers: &mut Registers,
        signal: u64,
        action: [u64; 4],
    ) -> Result<(), Errno> {
        /// Permesso di indicare a dove tornare: le librerie C lo usano sempre.
        const HAS_RETURN: u64 = 0x0400_0000;
        /// Selettori di codice e stack, come li vede un programma su Linux.
        const SELECTORS: u64 = 0x33 | 0x2b << 48;
        /// Passo singolo e direzione delle copie.
        const CLEARED_FLAGS: u64 = 0x500;
        let [function, options, back, mask] = action;
        if options & HAS_RETURN == 0 {
            return Err(Errno::Fault);
        }
        let [stack, _, size] = self.thread.stack;
        let is_inside = self.is_on_own_stack(registers.stack);
        let top = if options & ON_OWN_STACK != 0 && size != 0 && !is_inside {
            stack + size
        } else {
            registers.stack.wrapping_sub(RED_ZONE)
        };
        let length = Vectors::length();
        let vectors = top.wrapping_sub(length as u64) & !63;
        // Come dopo una `call`: l'indirizzo a cui tornare rompe l'allineamento a 16 byte.
        let start = (vectors.wrapping_sub(8 * FRAME as u64) & !15).wrapping_sub(8);

        let blocked = self.thread.signals.blocked.get();
        let information = self.signals.information[signal as usize - 1];
        let mut frame = [0; FRAME];
        frame[0] = back;
        frame[CONTEXT + 2..REGISTERS].copy_from_slice(&[stack, self.stack_state(registers), size]);
        frame[REGISTERS..REGISTERS + 17].copy_from_slice(&registers.to_context());
        frame[REGISTERS + 17] = registers.flags;
        frame[REGISTERS + 18] = SELECTORS;
        frame[VECTORS] = vectors;
        frame[MASK] = self.thread.saved.take().unwrap_or(blocked);
        frame[INFORMATION..].copy_from_slice(&information.to_words(signal));
        self.memory
            .write(vectors, length as u64)?
            .copy_from_slice(&Vectors::save().0[..length]);
        self.memory.write_words(start, &frame)?;

        let own = if options & NOT_BLOCKED == 0 {
            bit(signal)
        } else {
            0
        };
        self.set_blocked(blocked | mask | own);
        if options & ONCE != 0 {
            self.signals.actions[signal as usize - 1][0] = DEFAULT;
            self.publish();
        }
        let address = |word: usize| start + 8 * word as u64;
        registers.value = 0;
        registers.arguments[..3].copy_from_slice(&[signal, address(INFORMATION), address(CONTEXT)]);
        registers.flags &= !CLEARED_FLAGS;
        registers.instruction = function;
        registers.stack = start;
        // All'inizio di una funzione gli altri registri non contano.
        self.thread.is_exact = false;
        Ok(())
    }

    /// `rt_sigreturn`: riprende da dove il segnale aveva interrotto, con le modifiche della funzione.
    pub(super) fn leave_signal(&mut self, registers: &mut Registers) -> Result<(), Errno> {
        /// Le sole che un programma può scegliere: risultati dei calcoli e direzione.
        const FLAGS: u64 = 0xcd5;
        const ALWAYS: u64 = 0x202;
        // La funzione ha già tolto l'indirizzo a cui tornare.
        let start = registers.stack.wrapping_sub(8);
        let frame: [u64; FRAME] = self.memory.read_words(start)?;
        let mut vectors = Vectors([0; Vectors::SIZE]);
        if frame[VECTORS] != 0 {
            let length = Vectors::length();
            vectors.0[..length].copy_from_slice(self.memory.read(frame[VECTORS], length as u64)?);
            vectors.restore();
        }
        let context = frame[REGISTERS..].first_chunk().ok_or(Errno::Fault)?;
        *registers = Registers::from_context(context);
        registers.flags = frame[REGISTERS + 17] & FLAGS | ALWAYS;
        self.set_blocked(frame[MASK]);
        Ok(())
    }

    fn is_on_own_stack(&self, address: u64) -> bool {
        let [start, _, size] = self.thread.stack;
        address > start && address - start <= size
    }

    fn stack_state(&self, registers: &Registers) -> u64 {
        match self.thread.stack[2] {
            0 => DISABLED,
            _ if self.is_on_own_stack(registers.stack) => ACTIVE,
            _ => 0,
        }
    }

    pub(super) fn set_stack(&mut self, registers: &Registers) -> Result<u64, Errno> {
        let [new, old, ..] = registers.arguments;
        let state = self.stack_state(registers);
        let [start, _, size] = self.thread.stack;
        let wanted = match new {
            0 => None,
            _ => Some(self.memory.read_words(new)?),
        };
        if old != 0 {
            self.memory.write_words(old, &[start, state, size])?;
        }
        if let Some([start, options, size]) = wanted {
            if state == ACTIVE {
                return Err(Errno::Permission);
            }
            self.thread.stack = if options & DISABLED != 0 {
                [0; 3]
            } else if size < SMALLEST_STACK {
                return Err(Errno::NoMemory);
            } else if start.checked_add(size).is_none() {
                return Err(Errno::Invalid);
            } else {
                [start, 0, size]
            };
        }
        Ok(0)
    }

    pub(super) fn write_pending(&mut self, address: u64) -> Result<u64, Errno> {
        let own = &self.thread.signals;
        let set = (own.pending.get() | self.signals.pending) & own.blocked.get();
        self.memory.write_words(address, &[set]).map(|()| 0)
    }

    /// Sostituisce i segnali bloccati fino alla fine della chiamata, che si può ripetere.
    pub(super) fn block_during_call(&mut self, set: u64) {
        if self.thread.saved.is_none() {
            self.thread.saved = Some(self.thread.signals.blocked.get());
            self.set_blocked(set);
        }
    }

    /// Come sopra, con un insieme indicato dal programma, se c'è.
    pub(super) fn block_with(&mut self, address: u64) -> Result<(), Errno> {
        if address != 0 {
            let [set] = self.memory.read_words(address)?;
            self.block_during_call(set);
        }
        Ok(())
    }

    /// Alla fine di una chiamata che non ha eseguito funzioni.
    pub(super) fn restore_blocked(&mut self) {
        if let Some(blocked) = self.thread.saved.take() {
            self.set_blocked(blocked);
        }
    }

    /// `sigsuspend`, o `pause` senza un insieme: attende un segnale che esegua una funzione.
    pub(super) fn wait_for_signal(&mut self, set: Option<u64>) -> Result<u64, Errno> {
        if let Some(set) = set {
            let [set] = self.memory.read_words(set)?;
            self.block_during_call(set);
        }
        self.pause = Some(Pause::new(Event::Nothing, None));
        Ok(0)
    }

    /// `sigtimedwait`: riceve un segnale senza eseguire la sua funzione.
    pub(super) fn take_signal(&mut self, arguments: [u64; 6]) -> Result<u64, Errno> {
        let [set, target, timeout, ..] = arguments;
        let [set] = self.memory.read_words(set)?;
        let set = set & !NEVER_BLOCKED;
        let deadline = self.thread.progress.deadline(|| match timeout {
            0 => Ok(None),
            _ => duration(self.memory.read_words(timeout)?).map(Some),
        })?;
        self.thread.signals.wanted.set(set);
        self.collect();
        let ready = (self.thread.signals.pending.get() | self.signals.pending) & set;
        if ready == 0 {
            if is_past(deadline) {
                self.thread.signals.wanted.set(0);
                return Err(Errno::TryAgain);
            }
            self.pause = Some(Pause::new(Event::Nothing, deadline));
            return Ok(0);
        }
        self.thread.signals.wanted.set(0);
        let signal = u64::from(ready.trailing_zeros()) + 1;
        self.forget(signal);
        if target != 0 {
            let words = self.signals.information[signal as usize - 1].to_words(signal);
            self.memory.write_words(target, &words)?;
        }
        Ok(signal)
    }

    /// Tempo rimasto e intervallo del timer.
    fn timer(&self) -> [Duration; 2] {
        let timer = self.signals.timer;
        timer.map_or([Duration::ZERO; 2], |(deadline, interval)| {
            let rest = deadline.saturating_sub(nova_rt::now());
            // Zero vorrebbe dire che non c'è.
            [rest.max(Duration::from_micros(1)), interval]
        })
    }

    fn set_timer(&mut self, first: Duration, interval: Duration) {
        let deadline = nova_rt::now().checked_add(first);
        self.signals.timer = deadline
            .filter(|_| !first.is_zero())
            .map(|deadline| (deadline, interval));
        // Le attese in corso conoscono solo la scadenza precedente.
        self.wake_all();
    }

    pub(super) fn set_alarm(&mut self, seconds: u64) -> u64 {
        let [rest, _] = self.timer();
        self.set_timer(Duration::from_secs(seconds as u32 as u64), Duration::ZERO);
        rest.as_nanos().div_ceil(NANOSECONDS.into()) as u64
    }

    /// `setitimer` e `getitimer`, solo per il tempo reale: gli altri misurano quello del processore.
    pub(super) fn control_timer(&mut self, kind: u64, new: u64, old: u64) -> Result<u64, Errno> {
        if kind != 0 {
            return Err(Errno::Invalid);
        }
        let read = |[seconds, microseconds]: [u64; 2]| {
            duration([seconds, microseconds.saturating_mul(1000)])
        };
        let wanted = match new {
            0 => None,
            _ => {
                let [a, b, c, d] = self.memory.read_words(new)?;
                Some((read([a, b])?, read([c, d])?))
            }
        };
        if old != 0 {
            let [rest, interval] = self.timer();
            let words =
                [interval, rest].map(|time| [time.as_secs(), u64::from(time.subsec_micros())]);
            self.memory.write_words(old, words.as_flattened())?;
        }
        if let Some((interval, first)) = wanted {
            self.set_timer(first, interval);
        }
        Ok(0)
    }

    /// All'inizio di un altro programma: le funzioni che ricevevano i segnali non esistono più.
    pub(super) fn reset_signals(&mut self) {
        for action in &mut self.signals.actions {
            if action[0] != IGNORE {
                *action = [0; 4];
            }
        }
        self.thread.stack = [0; 3];
        self.publish();
    }
}
