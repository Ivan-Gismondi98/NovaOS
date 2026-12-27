//! Registri del controller, comandi per i codec e flussi.

use nova_registers::Registers;
use nova_sound::{PERIOD_LENGTH, SLOTS};

/// Byte dei registri comuni, prima di quelli dei flussi.
const REGISTERS: usize = 0x80;
/// Byte dei registri di un flusso.
const STREAM: usize = 0x20;

const CAPABILITIES: usize = 0x00;
const CONTROL: usize = 0x08;
const WAKE: usize = 0x0c;
const CODECS: usize = 0x0e;
const INTERRUPTS: usize = 0x20;
const CAUSES: usize = 0x24;

const COMMANDS: usize = 0x40;
const COMMANDS_WRITTEN: usize = 0x48;
const COMMANDS_READ: usize = 0x4a;
const COMMANDS_CONTROL: usize = 0x4c;
const COMMANDS_SIZE: usize = 0x4e;
const RESPONSES: usize = 0x50;
const RESPONSES_WRITTEN: usize = 0x58;
const RESPONSES_COUNT: usize = 0x5a;
const RESPONSES_CONTROL: usize = 0x5c;
const RESPONSES_STATUS: usize = 0x5d;
const RESPONSES_SIZE: usize = 0x5e;

/// Risposta arrivata, oppure persa.
const RESPONSE_CAUSES: u8 = 1 << 2 | 1;

const RUN: u8 = 1 << 1;
/// Bit che riporta all'inizio la posizione di una delle due file.
const REWIND: u16 = 1 << 15;

/// Controller, raggiunto dai suoi registri. L'uso previsto è [`Self::reset`], [`Self::leave_reset`],
/// [`Commands::new`] e poi [`Self::start`], ciascuno quando il precedente è concluso.
#[derive(Clone, Copy, Debug)]
pub struct Controller {
    registers: Registers,
}

impl Controller {
    /// `None` se i registri sono troppo pochi per i flussi dichiarati.
    #[must_use]
    pub fn new(registers: Registers) -> Option<Self> {
        if registers.length() < REGISTERS {
            return None;
        }
        let controller = Self { registers };
        let count = controller.inputs() + controller.outputs();
        (registers.length() >= REGISTERS + count * STREAM).then_some(controller)
    }

    fn capabilities(&self) -> u16 {
        self.registers.read(CAPABILITIES)
    }

    fn inputs(&self) -> usize {
        usize::from(self.capabilities() >> 8 & 0xf)
    }

    fn outputs(&self) -> usize {
        usize::from(self.capabilities() >> 12)
    }

    /// Vero se la scheda raggiunge questa memoria.
    #[must_use]
    pub fn reaches(&self, address: u64) -> bool {
        self.capabilities() & 1 != 0 || u32::try_from(address).is_ok()
    }

    /// Ferma tutto e riporta controller e codec allo stato iniziale.
    pub fn reset(&self) {
        self.registers.write(INTERRUPTS, 0_u32);
        self.registers.write(CONTROL, 0_u32);
    }

    /// Vero quando la scheda ha concluso [`Self::reset`].
    #[must_use]
    pub fn is_reset(&self) -> bool {
        self.registers.read::<u32>(CONTROL) & 1 == 0
    }

    /// Riattiva la scheda. Poi i codec hanno bisogno di circa mezzo millisecondo per presentarsi.
    pub fn leave_reset(&self) {
        self.registers.write(CONTROL, 1_u32);
    }

    /// Vero quando la scheda ha concluso [`Self::leave_reset`].
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.registers.read::<u32>(CONTROL) & 1 != 0
    }

    /// Indirizzi dei codec presenti.
    pub fn codecs(&self) -> impl Iterator<Item = u8> + use<> {
        let present: u16 = self.registers.read(CODECS);
        (0..15).filter(move |codec| present >> codec & 1 != 0)
    }

    /// Permette alla scheda di inviare interrupt e ai codec di avvisare da soli.
    pub fn start(&self) {
        const NOTICES: u32 = 1 << 8;
        const ALL: u32 = 1 << 31 | 1 << 30;
        // Un codec non deve risvegliare un computer spento.
        self.registers.write(WAKE, 0_u16);
        self.registers.write(CONTROL, 1 | NOTICES);
        let streams = (1 << (self.inputs() + self.outputs())) - 1;
        self.registers.write(INTERRUPTS, ALL | streams);
    }

    /// Conferma gli interrupt ricevuti. Va chiamata prima di leggere le posizioni e le risposte.
    pub fn acknowledge(&self) {
        // La scheda ne invia un altro solo dopo che tutte le cause sono sparite insieme. Il limite evita di
        // attendere per sempre una scheda guasta.
        for _ in 0..8 {
            let causes = self.registers.read::<u32>(CAUSES) & !(1 << 31);
            if causes == 0 {
                return;
            }
            for index in 0..self.inputs() + self.outputs() {
                if causes >> index & 1 != 0 {
                    self.stream(index).acknowledge();
                }
            }
            if causes >> 30 != 0 {
                self.registers.write(RESPONSES_STATUS, RESPONSE_CAUSES);
            }
        }
    }

    /// Primo flusso di registrazione, se esiste.
    #[must_use]
    pub fn input(&self) -> Option<Stream> {
        (self.inputs() > 0).then(|| self.stream(0))
    }

    /// Primo flusso di riproduzione, se esiste.
    #[must_use]
    pub fn output(&self) -> Option<Stream> {
        (self.outputs() > 0).then(|| self.stream(self.inputs()))
    }

    fn stream(&self, index: usize) -> Stream {
        Stream {
            registers: self.registers,
            start: REGISTERS + index * STREAM,
        }
    }
}

/// Risposta di un codec.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Response {
    pub codec: u8,
    pub value: u32,
    /// Il codec la invia da solo, per esempio quando si collegano le cuffie.
    pub is_notice: bool,
}

/// File dei comandi e delle risposte, nella stessa pagina.
#[derive(Debug)]
pub struct Commands {
    registers: Registers,
    memory: Registers,
    /// Numero di posti delle due file.
    counts: [u16; 2],
    /// Ultima risposta letta.
    read: u16,
}

impl Commands {
    /// Memoria per le due file: 256 comandi di 4 byte e 256 risposte di 8.
    pub const LENGTH: usize = 4096;
    const RESPONSES: usize = 2048;

    /// Prepara le file in `memory`, che per la scheda si trova ad `address`. Il controller deve essere stato
    /// appena ripristinato: le file sono ferme e vuote.
    ///
    /// # Panics
    ///
    /// Se la memoria è più corta di [`Self::LENGTH`].
    #[must_use]
    pub fn new(controller: &Controller, memory: Registers, address: u64) -> Self {
        assert!(memory.length() >= Self::LENGTH, "memoria dei comandi corta");
        let registers = controller.registers;
        let counts = [COMMANDS_SIZE, RESPONSES_SIZE].map(|register| {
            // Di solito esiste solo la dimensione più grande, e allora il registro non cambia.
            let supported = registers.read::<u8>(register) >> 4;
            let (code, count) = match supported {
                _ if supported & 4 != 0 || supported == 0 => (2, 256),
                _ if supported & 2 != 0 => (1, 16),
                _ => (0, 2),
            };
            registers.write(register, code as u8);
            count
        });
        registers.write_u64(COMMANDS, address);
        registers.write_u64(RESPONSES, address + Self::RESPONSES as u64);
        registers.write(COMMANDS_WRITTEN, 0_u16);
        registers.write(RESPONSES_WRITTEN, REWIND);
        // Un interrupt per ogni risposta.
        registers.write(RESPONSES_COUNT, 1_u16);
        const NOTIFY: u8 = 1;
        registers.write(COMMANDS_CONTROL, RUN);
        registers.write(RESPONSES_CONTROL, RUN | NOTIFY);
        Self {
            registers,
            memory,
            counts,
            read: 0,
        }
    }

    /// Chiede di riportare all'inizio la fila dei comandi, prima di [`Self::new`]. Alcune schede lo
    /// confermano con [`Self::is_rewound`], poi serve [`Self::finish_rewind`].
    pub fn rewind(controller: &Controller) {
        controller.registers.write(COMMANDS_READ, REWIND);
    }

    #[must_use]
    pub fn is_rewound(controller: &Controller) -> bool {
        controller.registers.read::<u16>(COMMANDS_READ) & REWIND != 0
    }

    pub fn finish_rewind(controller: &Controller) {
        controller.registers.write(COMMANDS_READ, 0_u16);
    }

    /// Invia un comando a un codec. Va inviato uno per volta, attendendo la risposta.
    pub fn send(&mut self, codec: u8, verb: u32) {
        let written: u16 = self.registers.read(COMMANDS_WRITTEN);
        let next = (written + 1) % self.counts[0];
        let command = u32::from(codec) << 28 | verb;
        self.memory.write(usize::from(next) * 4, command);
        self.registers.write(COMMANDS_WRITTEN, next);
    }

    /// Prossima risposta, se è arrivata.
    pub fn receive(&mut self) -> Option<Response> {
        // Prima della lettura: una risposta che arriva subito dopo lo segnala di nuovo.
        if self.registers.read::<u8>(RESPONSES_STATUS) & RESPONSE_CAUSES != 0 {
            self.registers.write(RESPONSES_STATUS, RESPONSE_CAUSES);
        }
        let written = self.registers.read::<u16>(RESPONSES_WRITTEN) & 0xff;
        if written == self.read {
            return None;
        }
        self.read = (self.read + 1) % self.counts[1];
        let place = Self::RESPONSES + usize::from(self.read) * 8;
        let source: u32 = self.memory.read(place + 4);
        Some(Response {
            codec: source as u8 & 0xf,
            value: self.memory.read(place),
            is_notice: source & 1 << 4 != 0,
        })
    }
}

/// Flusso: legge o scrive in continuazione una memoria divisa in [`SLOTS`] periodi, e segnala la fine di ognuno.
#[derive(Clone, Copy, Debug)]
pub struct Stream {
    registers: Registers,
    start: usize,
}

impl Stream {
    const CONTROL: usize = 0x00;
    const STATUS: usize = 0x03;
    const POSITION: usize = 0x04;
    const LENGTH: usize = 0x08;
    const LAST: usize = 0x0c;
    const FORMAT: usize = 0x12;
    const LIST: usize = 0x18;

    const RESET: u32 = 1;
    const RUN: u32 = 1 << 1;
    const NOTIFY: u32 = 1 << 2;

    fn control(&self) -> u32 {
        // L'ultimo byte è lo stato.
        self.registers.read::<u32>(self.start + Self::CONTROL) & 0xff_ffff
    }

    fn set_control(&self, value: u32) {
        self.registers.write(self.start + Self::CONTROL, value);
    }

    /// Ferma il flusso e ne chiede il ripristino.
    pub fn reset(&self) {
        self.set_control(0);
        self.set_control(Self::RESET);
    }

    #[must_use]
    pub fn is_reset(&self) -> bool {
        self.control() & Self::RESET != 0
    }

    /// Conclude il ripristino, dopo [`Self::is_reset`].
    pub fn leave_reset(&self) {
        self.set_control(0);
    }

    /// Prepara il flusso, con il numero `tag` che lo collega ai convertitori. All'indirizzo indicato c'è la memoria
    /// di [`crate::Playback`] o di [`crate::Capture`]. Va chiamata dopo un ripristino.
    pub fn prepare(&self, address: u64, tag: u8) {
        let write = |register, value: u32| self.registers.write(self.start + register, value);
        self.set_control(u32::from(tag) << 20 | Self::NOTIFY);
        write(Self::LENGTH, SLOTS * PERIOD_LENGTH as u32);
        self.registers
            .write(self.start + Self::LAST, SLOTS as u16 - 1);
        self.registers
            .write(self.start + Self::FORMAT, crate::codec::FORMAT);
        self.registers.write_u64(self.start + Self::LIST, address);
    }

    pub fn start(&self) {
        self.set_control(self.control() | Self::RUN);
    }

    /// Byte della memoria già letti o scritti dal giro in corso.
    #[must_use]
    pub fn position(&self) -> u32 {
        self.registers.read(self.start + Self::POSITION)
    }

    fn acknowledge(&self) {
        const ALL: u8 = 1 << 4 | 1 << 3 | 1 << 2;
        self.registers.write(self.start + Self::STATUS, ALL);
    }
}
