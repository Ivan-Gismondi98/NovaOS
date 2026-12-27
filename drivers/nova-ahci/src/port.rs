use nova_registers::Registers;

/// Posizioni dei registri di una porta.
const COMMANDS: usize = 0x00;
const RECEIVED: usize = 0x08;
const EVENTS: usize = 0x10;
const ENABLED_EVENTS: usize = 0x14;
const CONTROL: usize = 0x18;
const DISK_STATUS: usize = 0x20;
const SIGNATURE: usize = 0x24;
const LINK: usize = 0x28;
const LINK_CONTROL: usize = 0x2c;
const LINK_ERRORS: usize = 0x30;
const ISSUED: usize = 0x38;

/// Controllo (`PxCMD`).
const START: u32 = 1;
const SPIN_UP: u32 = 1 << 1;
const POWER_ON: u32 = 1 << 2;
const RECEIVE: u32 = 1 << 4;
const IS_RECEIVING: u32 = 1 << 14;
const IS_RUNNING: u32 = 1 << 15;

/// Eventi (`PxIS`): risposta del disco, anche insieme ai dati, e collegamento cambiato.
const ANSWERS: u32 = 0b1111;
const LINK_CHANGED: u32 = 1 << 6;
/// Errori del collegamento, della memoria e del disco.
const FAILURES: u32 = 1 << 24 | 1 << 27 | 1 << 28 | 1 << 29 | 1 << 30;

/// Stato del disco (`PxTFD`).
const DISK_ERROR: u32 = 1;
const DISK_BUSY: u32 = 1 << 3 | 1 << 7;

/// Collegamento (`PxSSTS`, `PxSCTL`).
const LINK_STATE: u32 = 0xf;
const LINK_READY: u32 = 3;
const LINK_RESET: u32 = 1;
/// Il collegamento non passa da solo al risparmio energetico.
const ALWAYS_ON: u32 = 0b11 << 8;
/// Il collegamento si è interrotto, o è arrivato un dispositivo nuovo (`PxSERR`).
const REPLACED: u32 = 1 << 16 | 1 << 26;

/// Ciò che è collegato a una porta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Disk,
    /// Lettore ottico, moltiplicatore di porte o altro.
    Other,
}

/// Esito del comando inviato con [`Port::issue`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Pending,
    Done,
    /// La porta va fermata e riavviata prima di un altro comando.
    Failed,
}

/// Registri di una porta, a cui si collega un solo disco.
#[derive(Clone, Copy, Debug)]
pub struct Port {
    registers: Registers,
}

impl Port {
    pub(crate) fn new(registers: Registers) -> Self {
        Self { registers }
    }

    fn change(&self, register: usize, clear: u32, set: u32) {
        let value: u32 = self.registers.read(register);
        self.registers.write(register, value & !clear | set);
    }

    /// Alimenta il disco e stabilisce il collegamento, se il controller non lo ha già fatto.
    pub fn power_on(&self) {
        self.change(CONTROL, 0, POWER_ON | SPIN_UP);
    }

    #[must_use]
    pub fn is_linked(&self) -> bool {
        self.registers.read::<u32>(LINK) & LINK_STATE == LINK_READY
    }

    /// Vero se non c'è traccia di un dispositivo. Subito dopo un ripristino può essercene uno non ancora scoperto.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.registers.read::<u32>(LINK) & LINK_STATE == 0
    }

    /// Interrompe il collegamento, che riporta il disco allo stato iniziale. La porta deve essere ferma. Dopo almeno
    /// 1 ms va chiamata [`Self::finish_link_reset`].
    pub fn start_link_reset(&self) {
        self.registers.write(LINK_CONTROL, ALWAYS_ON | LINK_RESET);
    }

    pub fn finish_link_reset(&self) {
        self.registers.write(LINK_CONTROL, ALWAYS_ON);
    }

    /// Indica dove si trovano i comandi e dove scrivere le risposte, poi comincia a riceverle. La porta deve essere
    /// ferma.
    pub fn receive(&self, commands: u64, received: u64) {
        debug_assert!(commands.is_multiple_of(1024) && received.is_multiple_of(256));
        self.registers.write_u64(COMMANDS, commands);
        self.registers.write_u64(RECEIVED, received);
        self.change(CONTROL, 0, RECEIVE);
    }

    /// Dimentica eventi ed errori precedenti: finché restano, lo stato del disco può non aggiornarsi. Restituisce ciò
    /// che valeva [`Self::is_replaced`].
    pub fn clear(&self) -> bool {
        // Si azzera solo ciò che si è letto: il resto va ancora scoperto.
        let errors: u32 = self.registers.read(LINK_ERRORS);
        self.registers.write(LINK_ERRORS, errors);
        self.registers.write(EVENTS, u32::MAX);
        errors & REPLACED != 0 || !self.is_linked()
    }

    /// Vero se il disco sta ancora eseguendo qualcosa, oppure si sta avviando.
    #[must_use]
    pub fn is_busy(&self) -> bool {
        self.registers.read::<u32>(DISK_STATUS) & DISK_BUSY != 0
    }

    /// Vale quando [`Self::is_busy`] è falso.
    #[must_use]
    pub fn kind(&self) -> Kind {
        const DISK: u32 = 0x101;
        if self.registers.read::<u32>(SIGNATURE) == DISK {
            Kind::Disk
        } else {
            Kind::Other
        }
    }

    /// Comincia ad accettare comandi, con i loro interrupt. Il disco non deve essere occupato.
    pub fn start(&self) {
        self.registers
            .write(ENABLED_EVENTS, ANSWERS | LINK_CHANGED | FAILURES);
        self.change(CONTROL, 0, START);
    }

    /// Interrompe i comandi. Finché [`Self::is_stopped`] è falso il controller può ancora usare la memoria.
    pub fn stop(&self) {
        self.registers.write(ENABLED_EVENTS, 0_u32);
        self.change(CONTROL, START, 0);
    }

    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.registers.read::<u32>(CONTROL) & IS_RUNNING == 0
    }

    /// Dopo [`Self::stop`], smette anche di ricevere risposte. Va poi atteso [`Self::is_silent`].
    pub fn stop_receiving(&self) {
        self.change(CONTROL, RECEIVE, 0);
    }

    #[must_use]
    pub fn is_silent(&self) -> bool {
        self.registers.read::<u32>(CONTROL) & (IS_RUNNING | IS_RECEIVING) == 0
    }

    /// Vero se da [`Self::clear`] il collegamento si è interrotto: il disco potrebbe essere un altro.
    #[must_use]
    pub fn is_replaced(&self) -> bool {
        self.registers.read::<u32>(LINK_ERRORS) & REPLACED != 0 || !self.is_linked()
    }

    /// Avvia il comando preparato con [`crate::Slot::prepare`].
    ///
    /// # Safety
    ///
    /// La memoria indicata dal comando deve restare valida, e nessun riferimento Rust può indicarla, finché
    /// [`Self::outcome`] non restituisce `Done` oppure la porta non è ferma.
    pub unsafe fn issue(&self) {
        self.registers.write(ISSUED, 1_u32);
    }

    /// Stato del comando. Accetta gli eventi arrivati finora: per il prossimo interrupt va poi chiamata
    /// [`crate::Controller::acknowledge`], e solo dopo conviene attendere.
    #[must_use]
    pub fn outcome(&self) -> Outcome {
        // Prima gli eventi, poi il comando: ciò che accade nel frattempo causa un altro interrupt.
        let events: u32 = self.registers.read(EVENTS);
        self.registers.write(EVENTS, events);
        let is_pending = self.registers.read::<u32>(ISSUED) & 1 != 0;
        let status: u32 = self.registers.read(DISK_STATUS);
        if events & FAILURES != 0 || self.is_replaced() {
            Outcome::Failed
        } else if is_pending {
            Outcome::Pending
        } else if status & (DISK_BUSY | DISK_ERROR) != 0 {
            Outcome::Failed
        } else {
            Outcome::Done
        }
    }
}
