//! Rinuncia ai permessi, come la chiedono i programmi che leggono contenuti non fidati: un processo isolato, senza
//! cartelle, con un filtro sulle proprie chiamate.
//!
//! Le richieste di Linux diventano fatti: chi rinuncia alla rete non ne riceve il canale, chi cambia radice perde quelli
//! delle cartelle e di ogni servizio, e chi infine aggiunge un filtro si chiude nel recinto del kernel. Il filtro e i
//! privilegi, invece, li applica questo traduttore, che sta nello stesso processo: servono al programma, non a proteggere.

use alloc::vec::Vec;

use nova_linux_abi::{
    Errno, Filter, FilteredCall, INSTRUCTION, MAX_FILTER, Machine, Verdict, judge,
};
use nova_rt::log_format;

use super::signals::{Information, SYSTEM};
use super::{HERE, Linux, Registers};
use crate::files::MAX_FILES;
use crate::load::STACK;
use crate::processes::Status;

/// Di `clone` e `unshare`: utenti, processi e rete propri.
pub(super) const OWN_USERS: u64 = 0x1000_0000;
pub(super) const OWN_PROCESSES: u64 = 0x2000_0000;
pub(super) const OWN_NETWORK: u64 = 0x4000_0000;
pub(super) const ISOLATION: u64 = OWN_USERS | OWN_PROCESSES | OWN_NETWORK;

/// Privilegi di chi ha appena creato i propri utenti. Valgono solo tra i processi che crea.
const PRIVILEGES: u64 = (1 << 41) - 1;
const MAY_CHANGE_ROOT: u64 = 1 << 18;
const MAY_ADMINISTER: u64 = 1 << 21;

/// Istruzioni di tutti i filtri di un processo, come su Linux.
const MAX_INSTRUCTIONS: usize = 32768;
/// Cartella vuota che i programmi scelgono come radice: chi lo fa non vede più alcun file.
const NOWHERE: &[u8] = b"/proc/self/fdinfo";

/// Ciò a cui il processo ha rinunciato.
#[derive(Clone, Default)]
pub(super) struct Guard {
    /// Ha utenti propri, o li ha chi lo ha avviato.
    pub(super) is_isolated: bool,
    /// È il primo di quelli che può vedere: per lui il proprio numero è uno.
    pub(super) is_first: bool,
    /// Non potrà ottenere altri privilegi.
    is_settled: bool,
    is_undumpable: bool,
    /// Privilegi concessi e in uso.
    allowed: u64,
    active: u64,
    /// Ogni filtro, e le istruzioni con cui è stato creato.
    filters: Vec<(Filter, Vec<u64>)>,
    /// Limiti che il programma si è dato, con il numero della risorsa: attuale e massimo.
    limits: Vec<[u64; 3]>,
}

impl Guard {
    pub(super) fn to_words(&self) -> Vec<u64> {
        let options = [
            self.is_isolated,
            self.is_first,
            self.is_settled,
            self.is_undumpable,
        ];
        let options = options.into_iter().rev();
        let options = options.fold(0, |bits, option| bits << 1 | u64::from(option));
        let count = self.filters.len() as u64;
        let mut words = Vec::from([options, self.allowed, self.active, count]);
        for (_, content) in &self.filters {
            words.push(content.len() as u64);
            words.extend(content);
        }
        words.push(self.limits.len() as u64);
        words.extend(self.limits.as_flattened());
        words
    }

    /// Contrario di [`Self::to_words`], con ciò che segue.
    pub(super) fn from_words(words: &[u64]) -> Option<(Self, &[u64])> {
        let (&[options, allowed, active, count], mut rest) = words.split_first_chunk()?;
        let mut filters = Vec::new();
        for _ in 0..count {
            let (length, others) = rest.split_first()?;
            let (content, others) = others.split_at_checked(usize::try_from(*length).ok()?)?;
            filters.push((parse(content)?, content.to_vec()));
            rest = others;
        }
        let (count, others) = rest.split_first()?;
        let count = usize::try_from(*count).ok()?.checked_mul(3)?;
        let (limits, rest) = others.split_at_checked(count)?;
        let guard = Self {
            is_isolated: options & 1 != 0,
            is_first: options & 2 != 0,
            is_settled: options & 4 != 0,
            is_undumpable: options & 8 != 0,
            allowed,
            active,
            filters,
            limits: limits.as_chunks().0.to_vec(),
        };
        Some((guard, rest))
    }

    /// Un altro programma ne prende il posto: i privilegi non passano, i filtri sì.
    pub(super) fn start_program(&mut self) {
        (self.allowed, self.active) = (0, 0);
        self.is_undumpable = false;
    }

    /// Per un nuovo processo, con le opzioni di `clone`.
    pub(super) fn for_child(&self, options: u64) -> Result<Self, Errno> {
        let mut guard = self.clone();
        guard.is_first = options & OWN_PROCESSES != 0;
        if options & OWN_USERS != 0 {
            guard.own_users();
        } else if options & ISOLATION != 0 && self.active & MAY_ADMINISTER == 0 {
            return Err(Errno::Permission);
        }
        Ok(guard)
    }

    fn own_users(&mut self) {
        self.is_isolated = true;
        (self.allowed, self.active) = (PRIVILEGES, PRIVILEGES);
    }

    pub(super) fn has_filters(&self) -> bool {
        !self.filters.is_empty()
    }
}

fn parse(content: &[u64]) -> Option<Filter> {
    let bytes: Vec<u8> = content.iter().flat_map(|word| word.to_le_bytes()).collect();
    Filter::parse(&bytes)
}

impl Linux {
    /// Numero con cui il programma vede un processo o un thread.
    pub(super) fn shown(&self, number: u64) -> u64 {
        if self.guard.is_first && number == self.processes.number {
            1
        } else {
            number
        }
    }

    /// Contrario di [`Self::shown`].
    pub(super) fn meant(&self, number: u64) -> u64 {
        if self.guard.is_first && number as u32 == 1 {
            self.processes.number
        } else {
            number
        }
    }

    /// Applica i filtri del programma a una chiamata. Vero se la chiamata non si deve eseguire.
    pub(super) fn is_filtered(&mut self, registers: &mut Registers) -> bool {
        if !self.guard.has_filters() {
            return false;
        }
        let call = FilteredCall {
            machine: Machine::OWN,
            number: registers.own_number(),
            instruction: registers.instruction,
            arguments: registers.arguments,
        };
        match judge(self.guard.filters.iter().map(|(filter, _)| filter), &call) {
            Verdict::Allow => return false,
            Verdict::Error(error) => registers.value = i64::from(error).wrapping_neg() as u64,
            Verdict::End => self.ending = Some(Status::Signal(SYSTEM as u8)),
            Verdict::Trap(data) => {
                let information = Information::filtered(data, call.instruction, call.number);
                // La funzione del programma trova il numero della chiamata al posto del risultato, e può cambiarlo.
                self.force(registers, SYSTEM, information);
            }
        }
        true
    }

    /// Indirizzo e lunghezza di un filtro, come li descrive il programma.
    pub(super) fn add_filter(&mut self, address: u64, for_all: bool) -> Result<u64, Errno> {
        let [length, start] = self.memory.read_words(address)?;
        let length = length as u16 as usize;
        if !(1..=MAX_FILTER).contains(&length) {
            return Err(Errno::Invalid);
        }
        let content = self.memory.read(start, (length * INSTRUCTION) as u64)?;
        let words = content.as_chunks().0.iter();
        let content: Vec<u64> = words.map(|word| u64::from_le_bytes(*word)).collect();
        let filter = parse(&content).ok_or(Errno::Invalid)?;
        if !self.guard.is_settled && self.guard.active & MAY_ADMINISTER == 0 {
            return Err(Errno::Access);
        }
        // Varrebbe solo per il thread che lo chiede, e qui i filtri sono di tutto il processo.
        if self.threads > 1 && !for_all || self.original.is_some() {
            return Err(Errno::Invalid);
        }
        let filters = &mut self.guard.filters;
        let total: usize = filters.iter().map(|(_, content)| content.len()).sum();
        if total + length > MAX_INSTRUCTIONS {
            return Err(Errno::NoMemory);
        }
        // Il programma ha finito di prepararsi. Chi vede ancora le cartelle ne ha bisogno, e resta con il solo filtro.
        if self.files.is_detached() && !self.files.has_network() {
            nova_rt::process::confine().map_err(|_| Errno::NoMemory)?;
            if self.guard.filters.is_empty() {
                let _ = log_format(format_args!("Processo chiuso nel recinto"));
            }
        }
        self.guard.filters.push((filter, content));
        Ok(0)
    }

    pub(super) fn control_filters(
        &mut self,
        operation: u64,
        options: u64,
        address: u64,
    ) -> Result<u64, Errno> {
        const ADD: u64 = 1;
        const IS_KNOWN: u64 = 2;
        /// Per tutti i thread, con una nota nel registro o senza una difesa: solo la prima cambia qualcosa.
        const FOR_ALL: u64 = 1;
        const HARMLESS: u64 = 2 | 4 | 0x10;
        match operation {
            ADD if options & !(FOR_ALL | HARMLESS) == 0 => {
                self.add_filter(address, options & FOR_ALL != 0)
            }
            IS_KNOWN if options == 0 => {
                /// Risultati di un filtro che qui hanno effetto.
                const KNOWN: [u32; 6] = [
                    0x8000_0000,
                    0,
                    0x0003_0000,
                    0x0005_0000,
                    0x7ffc_0000,
                    0x7fff_0000,
                ];
                let action = self.memory.read(address, 4)?.first_chunk().copied();
                let action = u32::from_le_bytes(action.unwrap_or_default());
                let is_known = KNOWN.contains(&action);
                is_known.then_some(0).ok_or(Errno::NotSupported)
            }
            _ => Err(Errno::Invalid),
        }
    }

    /// `prctl`.
    pub(super) fn control_process(&mut self, arguments: [u64; 6]) -> Result<u64, Errno> {
        const IS_DUMPABLE: u64 = 3;
        const SET_DUMPABLE: u64 = 4;
        const SET_NAME: u64 = 15;
        const FILTERING: u64 = 21;
        const SET_FILTER: u64 = 22;
        const DROP_FOREVER: u64 = 24;
        const SETTLE: u64 = 38;
        const IS_SETTLED: u64 = 39;
        /// Come il programma chiede un filtro, e come si dice che ne ha.
        const WITH_FILTER: u64 = 2;
        let [option, value, address, ..] = arguments;
        match option {
            SET_NAME => Ok(0),
            // Nessun altro può leggere la memoria di un processo, qualunque sia la scelta.
            IS_DUMPABLE => Ok((!self.guard.is_undumpable).into()),
            SET_DUMPABLE if value < 2 => {
                self.guard.is_undumpable = value == 0;
                Ok(0)
            }
            FILTERING if self.guard.has_filters() => Ok(WITH_FILTER),
            FILTERING => Ok(0),
            SET_FILTER if value == WITH_FILTER => self.add_filter(address, false),
            // Vale per i programmi che eseguirà, che qui non ne ricevono comunque.
            DROP_FOREVER if value < 64 && self.guard.active != 0 => Ok(0),
            DROP_FOREVER => Err(Errno::Permission),
            SETTLE if value == 1 => {
                self.guard.is_settled = true;
                Ok(0)
            }
            IS_SETTLED => Ok(self.guard.is_settled.into()),
            // Le librerie C ne fanno a meno.
            _ => Err(Errno::Invalid),
        }
    }

    /// Legge o abbassa un limite, `prlimit64`. Il traduttore li ricorda, ma non li applica: valgono quelli che NOVA OS dà
    /// all'applicazione.
    pub(super) fn limit(&mut self, resource: u64, new: u64, old: u64) -> Result<u64, Errno> {
        const STACK_SIZE: u64 = 3;
        const CORE_FILE: u64 = 4;
        const FILES: u64 = 7;
        let most = match resource {
            STACK_SIZE => STACK,
            CORE_FILE => 0,
            FILES => MAX_FILES as u64,
            0..16 => u64::MAX,
            _ => return Err(Errno::Invalid),
        };
        let limits = &mut self.guard.limits;
        let place = limits.iter().position(|limit| limit[0] == resource);
        let current = place.map_or([most; 2], |place| [limits[place][1], limits[place][2]]);
        if new != 0 {
            let [now, highest] = self.memory.read_words(new)?;
            if now > highest {
                return Err(Errno::Invalid);
            }
            if highest > current[1] {
                return Err(Errno::Permission);
            }
            let limit = [resource, now, highest];
            match place {
                Some(place) => limits[place] = limit,
                None => limits.push(limit),
            }
        }
        if old != 0 {
            self.memory.write_words(old, &current)?;
        }
        Ok(0)
    }

    /// Da ora il processo ha utenti o rete propri.
    pub(super) fn isolate(&mut self, options: u64) -> Result<u64, Errno> {
        /// Cartella corrente e file, che nessun altro processo ha in comune.
        const ALREADY: u64 = 0x200 | 0x400;
        if options & !(OWN_USERS | OWN_NETWORK | ALREADY) != 0
            || self.threads > 1
            || self.original.is_some()
        {
            return Err(Errno::Invalid);
        }
        if options & OWN_USERS != 0 {
            self.guard.own_users();
        }
        if options & OWN_NETWORK != 0 {
            if self.guard.active & MAY_ADMINISTER == 0 {
                return Err(Errno::Permission);
            }
            self.files.leave_network();
        }
        Ok(0)
    }

    /// Cambia la radice, solo verso il nulla.
    pub(super) fn change_root(&mut self, address: u64) -> Result<u64, Errno> {
        let path = self.path(HERE, address)?;
        if self.guard.active & MAY_CHANGE_ROOT == 0 || path != NOWHERE {
            return Err(Errno::Permission);
        }
        match &mut self.original {
            // Lo fa un nuovo processo che ha la stessa radice di questo: vale quando l'originale riprende.
            Some(original) if original.shares_root => original.loses_files = true,
            Some(_) => return Err(Errno::Permission),
            None => self.files.detach(),
        }
        Ok(0)
    }

    /// Legge o cambia i privilegi, `capget` e `capset`.
    pub(super) fn privileges(
        &mut self,
        header: u64,
        data: u64,
        changes: bool,
    ) -> Result<u64, Errno> {
        /// Le versioni con due gruppi di 32 privilegi.
        const VERSIONS: [u32; 2] = [0x2007_1026, 0x2008_0522];
        let [words] = self.memory.read_words(header)?;
        let (version, number) = (words as u32, words >> 32);
        if !VERSIONS.contains(&version) {
            let known = VERSIONS[1].to_le_bytes();
            self.memory.write(header, 4)?.copy_from_slice(&known);
            return match data {
                0 if !changes => Ok(0),
                _ => Err(Errno::Invalid),
            };
        }
        if number != 0 && self.meant(number) != self.thread.number {
            return Err(Errno::Permission);
        }
        let halves = |low: u64, high: u64| low & 0xffff_ffff | high << 32;
        if !changes {
            let (allowed, active) = (self.guard.allowed, self.guard.active);
            // In uso, concessi ed ereditabili: prima la metà bassa di ognuno.
            let words = [
                halves(active, allowed),
                halves(0, active >> 32),
                allowed >> 32,
            ];
            return self.memory.write_words(data, &words).map(|()| 0);
        }
        let [first, second, third]: [u64; 3] = self.memory.read_words(data)?;
        let active = halves(first, second >> 32);
        let allowed = halves(first >> 32, third);
        if allowed & !self.guard.allowed != 0 || active & !allowed != 0 {
            return Err(Errno::Permission);
        }
        (self.guard.allowed, self.guard.active) = (allowed, active);
        Ok(0)
    }

    /// File che descrivono l'isolamento di questo processo. Quelli che vi si scrivono non hanno contenuto.
    pub(super) fn is_isolation_file(&self, path: &[u8], writes: bool) -> bool {
        let name = path.strip_prefix(b"/proc/self/").unwrap_or_default();
        match name {
            b"ns/user" | b"ns/pid" | b"ns/net" => !writes,
            b"setgroups" | b"uid_map" | b"gid_map" => !writes || self.guard.is_isolated,
            _ => false,
        }
    }
}
