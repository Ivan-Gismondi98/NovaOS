//! Tabelle di pagina a quattro livelli.
//!
//! Le tabelle si leggono e si scrivono tramite la mappa diretta: a ogni indirizzo fisico si somma
//! uno scostamento fisso. Le pagine sono da 4 KiB, o da 2 MiB quando intervallo e allineamento lo
//! permettono.

use core::arch::asm;

use super::{registers, segments};
use crate::{Access, Cache, MapError, PAGE_SIZE, Protections};

const LARGE_PAGE_SIZE: u64 = 2 * 1024 * 1024;
const ENTRIES: usize = 512;

const PRESENT: u64 = 1 << 0;
const WRITABLE: u64 = 1 << 1;
const USER: u64 = 1 << 2;
const WRITE_THROUGH: u64 = 1 << 3;
const CACHE_DISABLE: u64 = 1 << 4;
/// Pagina grande, nelle tabelle del secondo livello.
const LARGE: u64 = 1 << 7;
/// Bit che, con i due precedenti, sceglie la riga della tabella PAT.
const PAT_SMALL: u64 = 1 << 7;
const PAT_LARGE: u64 = 1 << 12;
/// Con [`PRESENT`] spento: pagina prenotata, vedere [`AddressSpace::reserve`]. Il processore ignora questo bit,
/// e gli altri dicono solo i permessi: nessun indirizzo, che potrebbe usare in anticipo.
const RESERVED: u64 = 1 << 9;
/// Pagina usata anche da altri processi, vedere [`AddressSpace::share`]. [`WRITABLE`] è spento; il bit che segue
/// indica se il processo può modificarla, dopo averne avuta una copia. Il processore li ignora entrambi.
const SHARED: u64 = 1 << 10;
const WRITABLE_COPY: u64 = 1 << 11;
const NO_EXECUTE: u64 = 1 << 63;
const ADDRESS: u64 = 0x000f_ffff_ffff_f000;

/// Tipi di cache: le prime quattro righe sono quelle iniziali del processore, la quinta è a
/// scrittura protetta e la sesta combina le scritture, per il framebuffer. È la stessa tabella del
/// protocollo Limine.
const PAT: u64 = 0x0007_0105_0007_0406;
const PAT_REGISTER: u32 = 0x277;

/// Spazio di indirizzamento virtuale.
///
/// Le tabelle occupano pagine fornite da chi chiama e non vengono restituite.
pub struct AddressSpace {
    root: u64,
    direct_map: u64,
    active: bool,
}

/// Fornisce una pagina fisica libera, con qualunque contenuto.
type Frames<'a> = &'a mut dyn FnMut() -> Option<u64>;

impl AddressSpace {
    /// Crea uno spazio vuoto.
    ///
    /// # Safety
    ///
    /// Le pagine fornite da `frames`, qui e in [`Self::map`], devono essere riservate a questo
    /// spazio e accessibili in scrittura all'indirizzo fisico più `direct_map`, finché lo spazio
    /// esiste.
    pub unsafe fn new(direct_map: u64, frames: Frames<'_>) -> Result<Self, MapError> {
        let mut space = Self {
            root: 0,
            direct_map,
            active: false,
        };
        space.root = space.new_table(frames)?;
        Ok(space)
    }

    /// Crea lo spazio di un processo: condivide la metà superiore con `shared`, la metà inferiore è
    /// vuota.
    ///
    /// `shared` è lo spazio del kernel oppure, se [`super::has_separate_tables`], uno che contiene
    /// solo ciò che serve a entrarvi. Le aree aggiunte in seguito compaiono qui solo se la loro voce di primo livello
    /// esisteva già.
    ///
    /// # Safety
    ///
    /// Come per [`Self::new`]. Le tabelle di `shared` devono esistere più a lungo.
    pub unsafe fn for_process(shared: &Self, frames: Frames<'_>) -> Result<Self, MapError> {
        // SAFETY: garantito da chi chiama.
        let mut space = unsafe { Self::new(shared.direct_map, frames)? };
        for index in ENTRIES / 2..ENTRIES {
            // SAFETY: entrambe le tabelle esistono e l'indice è valido.
            unsafe {
                space
                    .entry(space.root, index)
                    .write(shared.entry(shared.root, index).read());
            }
        }
        // Può essere in uso su questo processore: le rimozioni devono scartare le traduzioni.
        space.active = true;
        Ok(space)
    }

    /// Smonta lo spazio di un processo e restituisce ogni pagina della metà inferiore, tabelle
    /// comprese.
    ///
    /// # Safety
    ///
    /// Lo spazio viene da [`Self::for_process`] e nessun processore lo sta usando. Le pagine mappate
    /// nella metà inferiore devono appartenere solo a questo spazio ed essere da 4 KiB.
    pub unsafe fn destroy(self, release: &mut dyn FnMut(u64)) {
        for index in 0..ENTRIES / 2 {
            self.release_entry(self.root, index, 4, release);
        }
        release(self.root);
    }

    fn release_entry(&self, table: u64, index: usize, level: u32, release: &mut dyn FnMut(u64)) {
        // SAFETY: indica una voce di una tabella di questo spazio.
        let value = unsafe { self.entry(table, index).read() };
        if value & PRESENT == 0 {
            return;
        }
        if level > 1 {
            assert!(value & LARGE == 0, "pagina grande in un processo");
            for index in 0..ENTRIES {
                self.release_entry(value & ADDRESS, index, level - 1, release);
            }
        }
        release(value & ADDRESS);
    }

    /// Passa a `visit` indirizzo e permessi di ogni pagina presente nella metà superiore, cioè di ciò
    /// che lo spazio di un processo contiene del kernel. Serve alle prove.
    pub fn visit_kernel_pages(&self, visit: &mut dyn FnMut(u64, Access)) {
        const HALF: u64 = 0xffff_8000_0000_0000;
        for index in ENTRIES / 2..ENTRIES {
            let address = HALF + ((index - ENTRIES / 2) as u64) * table_reach(4);
            self.visit_entry(self.root, index, 4, address, visit);
        }
    }

    fn visit_entry(
        &self,
        table: u64,
        index: usize,
        level: u32,
        address: u64,
        visit: &mut dyn FnMut(u64, Access),
    ) {
        // SAFETY: indica una voce di una tabella di questo spazio.
        let value = unsafe { self.entry(table, index).read() };
        if value & PRESENT == 0 {
            return;
        }
        if level == 1 || value & LARGE != 0 {
            if let Some((_, access)) = self.translate(address) {
                visit(address, access);
            }
            return;
        }
        for index in 0..ENTRIES {
            let address = address + index as u64 * table_reach(level - 1);
            self.visit_entry(value & ADDRESS, index, level - 1, address, visit);
        }
    }

    /// Identifica lo spazio in [`activate_space`].
    #[must_use]
    pub fn root(&self) -> u64 {
        self.root
    }

    /// Mappa `length` byte da `physical` a `virtual_start`, entrambi allineati alla pagina.
    ///
    /// In caso di errore rimuove ciò che aveva già mappato. Rifiuta la memoria insieme scrivibile
    /// ed eseguibile.
    ///
    /// # Safety
    ///
    /// Chi chiama garantisce che la nuova mappa non crei accessi in conflitto con riferimenti Rust
    /// esistenti alla stessa memoria fisica.
    pub unsafe fn map(
        &mut self,
        virtual_start: u64,
        physical: u64,
        length: u64,
        access: Access,
        frames: Frames<'_>,
    ) -> Result<(), MapError> {
        if access.write && access.execute {
            return Err(MapError::Permissions);
        }
        check_range(virtual_start, length)?;
        let physical_end = physical.checked_add(length).ok_or(MapError::Address)?;
        if !physical.is_multiple_of(PAGE_SIZE) || physical_end > ADDRESS + PAGE_SIZE {
            return Err(MapError::Address);
        }

        let mut done = 0;
        while done < length {
            let (address, target) = (virtual_start + done, physical + done);
            let large = address.is_multiple_of(LARGE_PAGE_SIZE)
                && target.is_multiple_of(LARGE_PAGE_SIZE)
                && length - done >= LARGE_PAGE_SIZE
                && !self.has_small_pages(address);
            if let Err(error) = self.map_page(address, target, access, large, frames) {
                self.remove(virtual_start, done);
                return Err(error);
            }
            done += if large { LARGE_PAGE_SIZE } else { PAGE_SIZE };
        }
        Ok(())
    }

    /// Rimuove una pagina da 4 KiB e ne restituisce l'indirizzo fisico. Gli altri processori possono
    /// ancora raggiungerla fino a [`crate::flush_all_processors`].
    ///
    /// # Safety
    ///
    /// Nessuno deve più usare l'indirizzo virtuale.
    pub unsafe fn unmap(&mut self, address: u64) -> Result<u64, MapError> {
        let entry = self.small_entry(address)?;
        // SAFETY: `small_entry` restituisce una voce di una tabella di questo spazio.
        let physical = unsafe { entry.replace(0) } & ADDRESS;
        self.flush(address);
        Ok(physical)
    }

    /// Prenota una pagina da 4 KiB, assente finché non si mappa con [`Self::map`]. Fino ad allora si può solo
    /// leggerne i permessi con [`Self::reserved`], cambiarli e annullarla.
    ///
    /// # Safety
    ///
    /// Come per [`Self::map`].
    pub unsafe fn reserve(
        &mut self,
        address: u64,
        access: Access,
        frames: Frames<'_>,
    ) -> Result<(), MapError> {
        if access.write && access.execute {
            return Err(MapError::Permissions);
        }
        check_range(address, PAGE_SIZE)?;
        if self.reserved(address).is_some() {
            return Err(MapError::AlreadyMapped);
        }
        self.write_entry(address, reservation(access), access.user, false, frames)
    }

    /// Permessi di una pagina prenotata.
    #[must_use]
    pub fn reserved(&self, address: u64) -> Option<Access> {
        let entry = self.reservation(address)?;
        // SAFETY: `reservation` restituisce una voce di una tabella di questo spazio.
        let value = unsafe { entry.read() };
        Some(Access {
            write: value & WRITABLE != 0,
            execute: value & NO_EXECUTE == 0,
            user: value & USER != 0,
            cache: Cache::Normal,
        })
    }

    /// Prima pagina presente o prenotata da `start` in poi, prima di `end`, con i suoi permessi e l'indirizzo fisico,
    /// se presente. Vale per la metà inferiore, senza pagine grandi.
    #[must_use]
    pub fn next_page(&self, start: u64, end: u64) -> Option<(u64, Option<u64>, Access)> {
        let mut address = start & !(PAGE_SIZE - 1);
        'pages: while address < end.min(1 << 47) {
            let mut table = self.root;
            for level in (2..=4).rev() {
                // SAFETY: indica una voce di una tabella di questo spazio.
                let value = unsafe { self.entry(table, index(address, level)).read() };
                if value & PRESENT == 0 || value & LARGE != 0 {
                    let reach = table_reach(level);
                    address = address / reach * reach + reach;
                    continue 'pages;
                }
                table = value & ADDRESS;
            }
            if let Some((physical, access)) = self.translate(address) {
                return Some((address, Some(physical), access));
            }
            if let Some(access) = self.reserved(address) {
                return Some((address, None, access));
            }
            address += PAGE_SIZE;
        }
        None
    }

    /// Annulla una prenotazione. Falso se non c'è.
    pub fn cancel(&mut self, address: u64) -> bool {
        let entry = self.reservation(address);
        if let Some(entry) = entry {
            // SAFETY: come sopra. Una voce assente non è mai nella cache degli indirizzi.
            unsafe { entry.write(0) };
        }
        entry.is_some()
    }

    fn reservation(&self, address: u64) -> Option<*mut u64> {
        check_range(address & !(PAGE_SIZE - 1), PAGE_SIZE).ok()?;
        let mut table = self.root;
        for level in (1..=4).rev() {
            let entry = self.entry(table, index(address, level));
            // SAFETY: `entry` indica una voce di una tabella di questo spazio.
            let value = unsafe { entry.read() };
            if level == 1 {
                return (value & (PRESENT | RESERVED) == RESERVED).then_some(entry);
            }
            if value & PRESENT == 0 || value & LARGE != 0 {
                return None;
            }
            table = value & ADDRESS;
        }
        None
    }

    /// Cambia i permessi di una pagina da 4 KiB, anche solo prenotata. Gli altri processori possono usare quelli precedenti fino a
    /// [`crate::flush_all_processors`].
    ///
    /// # Safety
    ///
    /// Nessuno deve contare sui permessi precedenti.
    pub unsafe fn protect(&mut self, address: u64, access: Access) -> Result<(), MapError> {
        if let Some(entry) = self.reservation(address) {
            if access.write && access.execute {
                return Err(MapError::Permissions);
            }
            // SAFETY: `reservation` restituisce una voce di una tabella di questo spazio.
            unsafe { entry.write(reservation(access)) };
            return Ok(());
        }
        if access.write && access.execute {
            return Err(MapError::Permissions);
        }
        let entry = self.small_entry(address)?;
        // SAFETY: `small_entry` restituisce una voce di una tabella di questo spazio.
        let before = unsafe { entry.read() };
        let mut value = before & ADDRESS | flags(access, false);
        if before & SHARED != 0 {
            value = shared(value);
        }
        // SAFETY: come sopra. In un solo passaggio: altri processori non vedono stati intermedi.
        unsafe { entry.write(value) };
        self.flush(address);
        Ok(())
    }

    /// Rende di sola lettura una pagina da 4 KiB che un altro spazio usa insieme a questo. [`Self::translate`] e
    /// [`Self::protect`] continuano a trattare i permessi del processo. Per modificarla serve una pagina nuova,
    /// con [`Self::unmap`] e [`Self::map`]. Gli altri processori possono ancora modificarla fino a
    /// [`crate::flush_all_processors`].
    ///
    /// # Safety
    ///
    /// Come per [`Self::protect`].
    pub unsafe fn share(&mut self, address: u64) -> Result<(), MapError> {
        let entry = self.small_entry(address)?;
        // SAFETY: `small_entry` restituisce una voce di una tabella di questo spazio.
        unsafe {
            let value = entry.read();
            if value & SHARED == 0 {
                entry.write(shared(value));
            }
        }
        self.flush(address);
        Ok(())
    }

    /// Indica se una pagina è in comune, vedere [`Self::share`].
    #[must_use]
    pub fn is_shared(&self, address: u64) -> bool {
        self.small_entry(address & !(PAGE_SIZE - 1))
            // SAFETY: come sopra.
            .is_ok_and(|entry| unsafe { entry.read() } & SHARED != 0)
    }

    /// Voce di una pagina presente da 4 KiB.
    fn small_entry(&self, address: u64) -> Result<*mut u64, MapError> {
        check_range(address, PAGE_SIZE)?;
        match self.find(address).ok_or(MapError::NotMapped)? {
            (_, true) => Err(MapError::LargePage),
            (entry, false) => Ok(entry),
        }
    }

    /// Indirizzo fisico e permessi di un indirizzo virtuale.
    #[must_use]
    pub fn translate(&self, address: u64) -> Option<(u64, Access)> {
        check_range(address & !(PAGE_SIZE - 1), PAGE_SIZE).ok()?;
        let (entry, large) = self.find(address)?;
        // SAFETY: `find` restituisce una voce di una tabella di questo spazio.
        let entry = unsafe { entry.read() };
        let (size, pat) = if large {
            (LARGE_PAGE_SIZE, PAT_LARGE)
        } else {
            (PAGE_SIZE, PAT_SMALL)
        };
        let access = Access {
            write: entry & (WRITABLE | WRITABLE_COPY) != 0,
            execute: entry & NO_EXECUTE == 0,
            user: entry & USER != 0,
            cache: if entry & CACHE_DISABLE != 0 {
                Cache::Device
            } else if entry & pat != 0 {
                Cache::WriteCombining
            } else {
                Cache::Normal
            },
        };
        Some(((entry & ADDRESS & !(size - 1)) + address % size, access))
    }

    /// Passa a questo spazio.
    ///
    /// # Safety
    ///
    /// Codice in esecuzione, stack, tabelle del processore e ogni riferimento in uso devono essere
    /// mappati agli stessi indirizzi e con permessi sufficienti.
    ///
    /// # Panics
    ///
    /// Se il loader ha attivato le tabelle a cinque livelli, che questo codice non prevede.
    pub unsafe fn activate(&mut self) {
        const FIVE_LEVELS: u64 = 1 << 12;
        let control: u64;
        // SAFETY: legge soltanto un registro di controllo.
        unsafe { asm!("mov {}, cr4", out(reg) control, options(nomem, nostack, preserves_flags)) };
        assert!(
            control & FIVE_LEVELS == 0,
            "tabelle di pagina a cinque livelli non previste"
        );

        self.active = true;
        // SAFETY: garantito da chi chiama.
        unsafe { asm!("mov cr3, {}", in(reg) self.root, options(nostack, preserves_flags)) };
    }

    /// Vero se all'indirizzo resta una tabella di pagine da 4 KiB, anche vuota.
    fn has_small_pages(&self, address: u64) -> bool {
        let mut table = self.root;
        (2..=4).rev().all(|level| {
            // SAFETY: la voce appartiene a una tabella di questo spazio.
            let value = unsafe { self.entry(table, index(address, level)).read() };
            table = value & ADDRESS;
            value & PRESENT != 0 && value & LARGE == 0
        })
    }

    fn map_page(
        &mut self,
        address: u64,
        physical: u64,
        access: Access,
        large: bool,
        frames: Frames<'_>,
    ) -> Result<(), MapError> {
        let value = physical | flags(access, large);
        self.write_entry(address, value, access.user, large, frames)
    }

    /// Scrive l'ultima voce di un indirizzo, dopo aver creato le tabelle che mancano.
    fn write_entry(
        &mut self,
        address: u64,
        last_value: u64,
        user: bool,
        large: bool,
        frames: Frames<'_>,
    ) -> Result<(), MapError> {
        let last = if large { 2 } else { 1 };
        let mut table = self.root;
        for level in (last + 1..=4).rev() {
            let entry = self.entry(table, index(address, level));
            // SAFETY: `entry` indica una voce di una tabella di questo spazio.
            let mut value = unsafe { entry.read() };
            if value & PRESENT == 0 {
                value = self.new_table(frames)? | PRESENT | WRITABLE;
            } else if value & LARGE != 0 {
                return Err(MapError::AlreadyMapped);
            }
            // Le tabelle intermedie sono permissive: decide l'ultima voce.
            if user {
                value |= USER;
            }
            // SAFETY: come sopra.
            unsafe { entry.write(value) };
            table = value & ADDRESS;
        }

        let entry = self.entry(table, index(address, last));
        // SAFETY: come sopra.
        unsafe {
            if entry.read() & PRESENT != 0 {
                return Err(MapError::AlreadyMapped);
            }
            // Una voce prima assente non è mai nella cache degli indirizzi: non serve svuotarla.
            entry.write(last_value);
        }
        Ok(())
    }

    /// Rimuove un intervallo, senza restituirne le pagine. Quelle assenti si ignorano; quelle grandi
    /// devono essere comprese per intero. Gli altri processori possono ancora raggiungerlo fino a
    /// [`crate::flush_all_processors`].
    ///
    /// # Safety
    ///
    /// Nessuno deve più usare gli indirizzi virtuali.
    pub unsafe fn unmap_range(&mut self, start: u64, length: u64) -> Result<(), MapError> {
        check_range(start, length)?;
        self.remove(start, length);
        Ok(())
    }

    fn remove(&mut self, start: u64, length: u64) {
        let mut done = 0;
        while done < length {
            let Some((entry, large)) = self.find(start + done) else {
                done += PAGE_SIZE;
                continue;
            };
            // SAFETY: `find` restituisce una voce di una tabella di questo spazio.
            unsafe { entry.write(0) };
            self.flush(start + done);
            done += if large { LARGE_PAGE_SIZE } else { PAGE_SIZE };
        }
    }

    /// Ultima voce che descrive un indirizzo mappato. Il secondo valore indica una pagina grande.
    fn find(&self, address: u64) -> Option<(*mut u64, bool)> {
        let mut table = self.root;
        for level in (1..=4).rev() {
            let entry = self.entry(table, index(address, level));
            // SAFETY: `entry` indica una voce di una tabella di questo spazio.
            let value = unsafe { entry.read() };
            if value & PRESENT == 0 {
                return None;
            }
            if level == 1 {
                return Some((entry, false));
            }
            if value & LARGE != 0 {
                return Some((entry, true));
            }
            table = value & ADDRESS;
        }
        None
    }

    fn new_table(&self, frames: Frames<'_>) -> Result<u64, MapError> {
        let frame = frames().ok_or(MapError::OutOfMemory)?;
        // SAFETY: chi ha creato lo spazio garantisce che la pagina sia riservata e accessibile.
        unsafe { self.entry(frame, 0).write_bytes(0, ENTRIES) };
        Ok(frame)
    }

    fn entry(&self, table: u64, index: usize) -> *mut u64 {
        ((self.direct_map + table) as *mut u64).wrapping_add(index)
    }

    fn flush(&self, address: u64) {
        if self.active {
            // SAFETY: scarta soltanto una traduzione memorizzata dal processore.
            unsafe { asm!("invlpg [{}]", in(reg) address, options(nostack, preserves_flags)) };
        }
    }
}

/// Sceglie lo spazio del programma da riprendere. Se le tabelle sono separate diventa attivo solo al
/// ritorno al programma, altrimenti subito.
///
/// # Safety
///
/// Gli interrupt devono essere disabilitati. Lo spazio deve essere quello del kernel o venire da
/// [`AddressSpace::for_process`], ed esistere finché non se ne sceglie un altro.
pub unsafe fn activate_space(root: u64) {
    if super::has_separate_tables() {
        // SAFETY: garantito da chi chiama.
        unsafe { segments::set_user_root(root) };
        return;
    }
    // SAFETY: garantito da chi chiama: senza tabelle separate lo spazio contiene tutto il kernel.
    unsafe { asm!("mov cr3, {}", in(reg) root, options(nostack, preserves_flags)) };
}

/// Memoria descritta da una voce di una tabella del livello indicato.
fn table_reach(level: u32) -> u64 {
    PAGE_SIZE << (9 * (level - 1))
}

fn index(address: u64, level: u32) -> usize {
    (address >> (12 + 9 * (level - 1))) as usize % ENTRIES
}

/// Intervallo non vuoto, allineato, che non attraversa gli indirizzi non rappresentabili.
fn check_range(start: u64, length: u64) -> Result<(), MapError> {
    let last = (length > 0 && (start | length).is_multiple_of(PAGE_SIZE))
        .then(|| start.checked_add(length - 1))
        .flatten()
        .ok_or(MapError::Address)?;
    let half = |address: u64| address >> 47;
    if half(start) != half(last) || !matches!(half(start), 0 | 0x1_ffff) {
        return Err(MapError::Address);
    }
    Ok(())
}

/// Voce di una pagina prenotata.
fn reservation(access: Access) -> u64 {
    flags(access, false) & (WRITABLE | USER | NO_EXECUTE) | RESERVED
}

/// Voce di una pagina in comune, dalla voce precedente.
fn shared(value: u64) -> u64 {
    let copy = if value & WRITABLE != 0 {
        WRITABLE_COPY
    } else {
        0
    };
    value & !WRITABLE | copy | SHARED
}

fn flags(access: Access, large: bool) -> u64 {
    let mut flags = PRESENT;
    if access.write {
        flags |= WRITABLE;
    }
    if access.user {
        flags |= USER;
    }
    if !access.execute {
        flags |= NO_EXECUTE;
    }
    if large {
        flags |= LARGE;
    }
    flags
        | match access.cache {
            Cache::Normal => 0,
            // Sesta riga della tabella PAT.
            Cache::WriteCombining => WRITE_THROUGH | if large { PAT_LARGE } else { PAT_SMALL },
            // Quarta riga: nessuna cache.
            Cache::Device => WRITE_THROUGH | CACHE_DISABLE,
        }
}

/// Attiva le protezioni della memoria offerte dal processore.
///
/// # Panics
///
/// Se il processore non può impedire l'esecuzione dei dati.
pub fn enable_protections() -> Protections {
    use core::arch::x86_64::{__cpuid, __cpuid_count};

    const EXTENDED_FEATURES: u32 = 0x8000_0001;
    const FEATURE_REGISTER: u32 = 0xc000_0080;
    const NO_EXECUTE_ENABLE: u64 = 1 << 11;
    const WRITE_PROTECT: u64 = 1 << 16;
    /// Segnala gli errori di calcolo con le eccezioni #MF e #XM.
    const FLOATING_POINT_ERRORS: u64 = 1 << 1 | 1 << 5;
    /// Unità in virgola mobile assente, o da rendere disponibile al primo uso. Il kernel ne salva subito
    /// i registri: rimandarlo ha permesso, su alcuni processori, di leggere quelli di altri.
    const FLOATING_POINT_DISABLED: u64 = 1 << 2 | 1 << 3;
    /// Istruzioni SSE.
    const VECTOR_FEATURES: u64 = 1 << 9 | 1 << 10;
    /// Registri AVX e successivi, che il kernel non salva: un programma vi troverebbe i dati di un altro.
    const EXTENDED_STATE: u64 = 1 << 18;
    /// Lettura dei contatori di prestazioni e scrittura delle basi dei segmenti da parte dei
    /// programmi.
    const USER_FEATURES: u64 = 1 << 8 | 1 << 16;
    /// Istruzione alternativa per le chiamate, che il kernel non gestisce.
    const FAST_SYSTEM_CALL: u64 = 1 << 0;
    const USER_INSTRUCTION_PREVENTION: u64 = 1 << 11;
    const SUPERVISOR_EXECUTION_PREVENTION: u64 = 1 << 20;
    const SUPERVISOR_ACCESS_PREVENTION: u64 = 1 << 21;
    /// Conserva alcune traduzioni quando cambia lo spazio: va spento, o quelle del loader
    /// sopravvivrebbero alle sue tabelle.
    const GLOBAL_PAGES: u64 = 1 << 7;

    assert!(
        __cpuid(EXTENDED_FEATURES).edx & (1 << 20) != 0,
        "il processore non può impedire l'esecuzione dei dati"
    );
    let features = if __cpuid(0).eax >= 7 {
        let leaf = __cpuid_count(7, 0);
        (leaf.ebx, leaf.ecx)
    } else {
        (0, 0)
    };
    let protections = Protections {
        user_execution: features.0 & (1 << 7) != 0,
        user_access: features.0 & (1 << 20) != 0,
    };

    let mut control = 0;
    if features.1 & (1 << 2) != 0 {
        control |= USER_INSTRUCTION_PREVENTION;
    }
    if protections.user_execution {
        control |= SUPERVISOR_EXECUTION_PREVENTION;
    }
    if protections.user_access {
        control |= SUPERVISOR_ACCESS_PREVENTION;
    }

    // SAFETY: i bit attivati sono supportati, SSE da ogni processore a 64 bit, e quelli spenti
    // riguardano funzioni non usate. Il kernel non usa i registri vettoriali, non esegue dati, non scrive in pagine di sola lettura e non ha pagine utente in uso. La tabella
    // PAT coincide con quella impostata dal loader, quindi le mappe attuali non cambiano tipo.
    unsafe {
        registers::write(
            FEATURE_REGISTER,
            registers::read(FEATURE_REGISTER) & !FAST_SYSTEM_CALL | NO_EXECUTE_ENABLE,
        );
        registers::write(PAT_REGISTER, PAT);
        asm!(
            "mov {value}, cr0",
            "or {value}, {bits}",
            "and {value}, {cleared}",
            "mov cr0, {value}",
            "mov {value}, cr4",
            "or {value}, {control}",
            "and {value}, {kept}",
            "mov cr4, {value}",
            value = out(reg) _,
            bits = in(reg) WRITE_PROTECT | FLOATING_POINT_ERRORS,
            cleared = in(reg) !FLOATING_POINT_DISABLED,
            control = in(reg) control | VECTOR_FEATURES,
            kept = in(reg) !(GLOBAL_PAGES | EXTENDED_STATE | USER_FEATURES),
            options(nostack)
        );
    }
    protections
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;
    use std::vec::Vec;

    use super::*;

    const KERNEL: u64 = 0xffff_ffff_8000_0000;
    const DATA: Access = Access::READ_WRITE;

    #[repr(C, align(4096))]
    #[derive(Clone)]
    struct Page([u64; ENTRIES]);

    /// Memoria fisica simulata: l'indirizzo 0 corrisponde alla prima pagina del vettore.
    struct Memory {
        pages: Vec<Page>,
        used: usize,
    }

    impl Memory {
        fn new(count: usize) -> Self {
            Self {
                pages: vec![Page([u64::MAX; ENTRIES]); count],
                used: 0,
            }
        }

        fn space(&mut self) -> AddressSpace {
            let base = self.pages.as_mut_ptr() as u64;
            // SAFETY: `frames` fornisce pagine del vettore, ciascuna una sola volta.
            unsafe { AddressSpace::new(base, &mut || self.frame()).unwrap() }
        }

        fn frame(&mut self) -> Option<u64> {
            let frame = (self.used < self.pages.len()).then_some(self.used as u64 * PAGE_SIZE);
            self.used += 1;
            frame
        }

        fn map(
            &mut self,
            space: &mut AddressSpace,
            start: u64,
            physical: u64,
            length: u64,
            access: Access,
        ) -> Result<(), MapError> {
            // SAFETY: lo spazio non viene attivato: le mappe non creano accessi alla memoria.
            unsafe { space.map(start, physical, length, access, &mut || self.frame()) }
        }
    }

    fn unmap(space: &mut AddressSpace, address: u64) -> Result<u64, MapError> {
        // SAFETY: lo spazio non viene attivato.
        unsafe { space.unmap(address) }
    }

    #[test]
    fn a_reserved_page_is_absent_until_used() {
        let mut memory = Memory::new(16);
        let mut space = memory.space();
        let start = 0x40_0000;
        let user = Access { user: true, ..DATA };
        let mut reserve = |space: &mut AddressSpace, address, access| {
            // SAFETY: lo spazio non viene attivato.
            unsafe { space.reserve(address, access, &mut || memory.frame()) }
        };
        reserve(&mut space, start, user).unwrap();
        assert_eq!(
            reserve(&mut space, start, user),
            Err(MapError::AlreadyMapped)
        );
        assert_eq!(reserve(&mut space, start + 1, user), Err(MapError::Address));
        assert_eq!(space.translate(start), None);
        assert_eq!(space.reserved(start + 5), Some(user));
        assert_eq!(space.reserved(start + PAGE_SIZE), None);
        // Il processore non deve trovarvi un indirizzo.
        let entry = space.reservation(start).unwrap();
        // SAFETY: indica una voce della memoria simulata.
        assert_eq!(unsafe { entry.read() } & (ADDRESS | PRESENT), 0);

        let code = Access {
            execute: true,
            user: true,
            ..Access::READ
        };
        // SAFETY: come sopra.
        unsafe { space.protect(start, code) }.unwrap();
        assert_eq!(space.reserved(start), Some(code));
        let page = 5 * PAGE_SIZE;
        memory
            .map(&mut space, start, page, PAGE_SIZE, code)
            .unwrap();
        assert_eq!(space.reserved(start), None);
        assert_eq!(space.translate(start), Some((page, code)));
        assert!(!space.cancel(start));
        // SAFETY: come sopra.
        let again = unsafe { space.reserve(start, user, &mut || memory.frame()) };
        assert_eq!(again, Err(MapError::AlreadyMapped));

        let next = start + PAGE_SIZE;
        // SAFETY: come sopra.
        unsafe { space.reserve(next, DATA, &mut || memory.frame()) }.unwrap();
        let far = start + 5 * table_reach(3) + 7 * PAGE_SIZE;
        // SAFETY: come sopra.
        unsafe { space.reserve(far, user, &mut || memory.frame()) }.unwrap();
        let pages = [
            (start, Some(page), code),
            (next, None, DATA),
            (far, None, user),
        ];
        let mut from = 0;
        for expected in pages {
            assert_eq!(space.next_page(from, u64::MAX), Some(expected));
            assert_eq!(space.next_page(from, expected.0), None);
            from = expected.0 + PAGE_SIZE;
        }
        assert_eq!(space.next_page(from, u64::MAX), None);
        assert!(space.cancel(next) && !space.cancel(next));
        assert_eq!(space.reserved(next), None);
        let released = memory.used;
        let mut count = 0;
        // SAFETY: lo spazio non è attivo.
        unsafe { space.destroy(&mut |_| count += 1) };
        // Tabelle e pagina mappata, che qui non viene da `frame`.
        assert_eq!(count, released + 1);
    }

    #[test]
    fn a_shared_page_is_never_writable() {
        let mut memory = Memory::new(16);
        let mut space = memory.space();
        let start = 0x40_0000;
        let page = 5 * PAGE_SIZE;
        let data = Access { user: true, ..DATA };
        let code = Access {
            execute: true,
            user: true,
            ..Access::READ
        };
        memory
            .map(&mut space, start, page, PAGE_SIZE, data)
            .unwrap();
        let is_writable = |space: &AddressSpace| {
            // SAFETY: indica una voce della memoria simulata.
            unsafe { space.small_entry(start).unwrap().read() & WRITABLE != 0 }
        };
        assert!(is_writable(&space) && !space.is_shared(start));
        // SAFETY: lo spazio non viene attivato.
        unsafe { space.share(start) }.unwrap();
        for access in [
            data,
            code,
            data,
            Access {
                user: true,
                ..Access::READ
            },
            data,
        ] {
            // SAFETY: come sopra.
            unsafe { space.protect(start, access) }.unwrap();
            assert_eq!(space.translate(start), Some((page, access)));
            assert!(space.is_shared(start + 5) && !is_writable(&space));
            // Anche più volte, per esempio con un terzo processo.
            // SAFETY: come sopra.
            unsafe { space.share(start) }.unwrap();
            assert_eq!(space.translate(start), Some((page, access)));
        }
        assert_eq!(unmap(&mut space, start), Ok(page));
        assert!(!space.is_shared(start));
        memory
            .map(&mut space, start, page, PAGE_SIZE, data)
            .unwrap();
        assert!(is_writable(&space) && !space.is_shared(start));
        let absent = start + PAGE_SIZE;
        // SAFETY: come sopra.
        assert_eq!(unsafe { space.share(absent) }, Err(MapError::NotMapped));
    }

    #[test]
    fn mapping_can_be_read_back_and_removed() {
        let mut memory = Memory::new(16);
        let mut space = memory.space();
        for access in [
            Access::READ,
            DATA,
            Access::READ_EXECUTE,
            Access { user: true, ..DATA },
            Access {
                cache: Cache::Device,
                ..DATA
            },
            Access {
                cache: Cache::WriteCombining,
                ..DATA
            },
        ] {
            memory
                .map(&mut space, KERNEL, 0x5000, 2 * PAGE_SIZE, access)
                .unwrap();
            assert_eq!(space.translate(KERNEL + 0x1234), Some((0x6234, access)));
            assert_eq!(space.translate(KERNEL + 0x2000), None);
            assert_eq!(unmap(&mut space, KERNEL), Ok(0x5000));
            assert_eq!(unmap(&mut space, KERNEL + PAGE_SIZE), Ok(0x6000));
            assert_eq!(unmap(&mut space, KERNEL), Err(MapError::NotMapped));
        }
        // Una radice e tre tabelle intermedie, riusate ogni volta.
        assert_eq!(memory.used, 4);
    }

    #[test]
    fn large_pages_are_used_only_when_aligned() {
        let mut memory = Memory::new(16);
        let mut space = memory.space();
        let access = Access {
            cache: Cache::WriteCombining,
            ..DATA
        };
        let length = 2 * LARGE_PAGE_SIZE + PAGE_SIZE;
        memory.map(&mut space, KERNEL, 0, length, access).unwrap();
        assert_eq!(memory.used, 4);
        let address = LARGE_PAGE_SIZE + 0x12_3456;
        assert_eq!(space.translate(KERNEL + address), Some((address, access)));
        assert_eq!(unmap(&mut space, KERNEL), Err(MapError::LargePage));
        assert_eq!(
            memory.map(&mut space, KERNEL + PAGE_SIZE, 0, PAGE_SIZE, DATA),
            Err(MapError::AlreadyMapped)
        );

        // Lo scarto tra indirizzo virtuale e fisico impedisce le pagine grandi.
        let start = KERNEL + 16 * LARGE_PAGE_SIZE;
        memory
            .map(&mut space, start, PAGE_SIZE, LARGE_PAGE_SIZE, DATA)
            .unwrap();
        assert_eq!(unmap(&mut space, start), Ok(PAGE_SIZE));
    }

    #[test]
    fn failed_mappings_leave_nothing_behind() {
        let mut memory = Memory::new(16);
        let mut space = memory.space();
        let blocked = KERNEL + 3 * PAGE_SIZE;
        memory.map(&mut space, blocked, 0, PAGE_SIZE, DATA).unwrap();
        assert_eq!(
            memory.map(&mut space, KERNEL, 0x10000, 5 * PAGE_SIZE, DATA),
            Err(MapError::AlreadyMapped)
        );
        assert_eq!(space.translate(KERNEL), None);
        assert_eq!(space.translate(blocked), Some((0, DATA)));

        let mut memory = Memory::new(4);
        let mut space = memory.space();
        // La seconda metà richiede un'altra tabella, che non c'è.
        let start = KERNEL + LARGE_PAGE_SIZE - PAGE_SIZE;
        assert_eq!(
            memory.map(&mut space, start, 0, 2 * PAGE_SIZE, DATA),
            Err(MapError::OutOfMemory)
        );
        assert_eq!(space.translate(start), None);
    }

    #[test]
    fn process_spaces_share_only_the_kernel_half() {
        let mut memory = Memory::new(32);
        let mut kernel = memory.space();
        memory.map(&mut kernel, KERNEL, 0, PAGE_SIZE, DATA).unwrap();
        let first = memory.used as u64;
        // SAFETY: `frame` fornisce pagine del vettore, ciascuna una sola volta.
        let mut process =
            unsafe { AddressSpace::for_process(&kernel, &mut || memory.frame()).unwrap() };
        assert_eq!(process.translate(KERNEL), Some((0, DATA)));

        let user = Access { user: true, ..DATA };
        for address in [0x1000, 0x7fff_ffff_f000 - PAGE_SIZE] {
            let page = memory.frame().unwrap();
            memory
                .map(&mut process, address, page, PAGE_SIZE, user)
                .unwrap();
            assert_eq!(kernel.translate(address), None);
        }

        // Tornano tutte le pagine del processo, una volta ciascuna, e nessuna del kernel.
        let mut released = Vec::new();
        // SAFETY: lo spazio non è mai stato attivato.
        unsafe { process.destroy(&mut |frame| released.push(frame / PAGE_SIZE)) };
        released.sort_unstable();
        assert_eq!(released, (first..memory.used as u64).collect::<Vec<_>>());
        assert_eq!(kernel.translate(KERNEL), Some((0, DATA)));
    }

    #[test]
    fn invalid_requests_are_rejected() {
        let mut memory = Memory::new(8);
        let mut space = memory.space();
        let both = Access {
            execute: true,
            ..DATA
        };
        assert_eq!(
            memory.map(&mut space, KERNEL, 0, PAGE_SIZE, both),
            Err(MapError::Permissions)
        );
        for (start, physical, length) in [
            (KERNEL + 1, 0, PAGE_SIZE),
            (KERNEL, 1, PAGE_SIZE),
            (KERNEL, 0, 0),
            (KERNEL, 0, PAGE_SIZE + 1),
            (KERNEL, 1 << 52, PAGE_SIZE),
            (0x0000_8000_0000_0000, 0, PAGE_SIZE),
            (0x0000_7fff_ffff_f000, 0, 2 * PAGE_SIZE),
            (u64::MAX - PAGE_SIZE + 1, 0, 2 * PAGE_SIZE),
        ] {
            assert_eq!(
                memory.map(&mut space, start, physical, length, DATA),
                Err(MapError::Address),
                "{start:#x} {physical:#x} {length:#x}"
            );
        }
        // L'ultima pagina dello spazio è valida.
        let last = u64::MAX - PAGE_SIZE + 1;
        assert_eq!(memory.map(&mut space, last, 0, PAGE_SIZE, DATA), Ok(()));
        assert_eq!(space.translate(u64::MAX), Some((PAGE_SIZE - 1, DATA)));
    }
}
