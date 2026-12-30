//! Tabelle di pagina a quattro livelli, comuni a tutte le architetture.
//!
//! Le tabelle si leggono e si scrivono tramite la mappa diretta: a ogni indirizzo fisico si somma
//! uno scostamento fisso. Le pagine sono da 4 KiB, o da 2 MiB quando intervallo e allineamento lo
//! permettono. Il significato di ogni voce dipende dal processore: vedere [`Format`].

use core::marker::PhantomData;

use crate::{Access, MapError, PAGE_SIZE};

pub(crate) const LARGE_PAGE_SIZE: u64 = 2 * 1024 * 1024;
const ENTRIES: usize = 512;
/// Fine degli indirizzi dei programmi, uguale per ogni architettura.
const LOWER_END: u64 = 1 << 47;

/// Voci delle tabelle di un processore, e comandi per usarle.
///
/// Una voce nulla è assente. `large` indica una voce del secondo livello che descrive una pagina da 2 MiB.
pub trait Format {
    /// Inizio della metà superiore, quella del kernel.
    const UPPER_START: u64;
    /// Le due metà hanno radici diverse. Altrimenti ogni processo ripete nella propria le voci del kernel.
    const HAS_TWO_ROOTS: bool;
    /// Bit di una voce che contengono un indirizzo fisico.
    const ADDRESS: u64;

    fn is_present(entry: u64) -> bool;
    /// Vale per una voce presente sopra l'ultimo livello.
    fn is_large(entry: u64) -> bool;
    /// Voce che indica la tabella successiva. Con `user` permette anche pagine dei programmi.
    fn table(physical: u64, user: bool) -> u64;
    fn page(physical: u64, access: Access, large: bool) -> u64;
    /// Permessi del processo, anche quando la pagina è in comune.
    fn access(entry: u64, large: bool) -> Access;
    /// Voce assente che ricorda i permessi, vedere [`Space::reserve`]. Non contiene alcun indirizzo, che il processore
    /// potrebbe usare in anticipo.
    fn reservation(access: Access) -> u64;
    /// Permessi di una voce creata da [`Self::reservation`].
    fn reserved(entry: u64) -> Option<Access>;
    /// Voce di una pagina in comune, vedere [`Space::share`].
    fn shared(entry: u64) -> u64;
    fn is_shared(entry: u64) -> bool;

    /// Rende visibile al processore una voce prima assente.
    fn publish();
    /// Scarta la traduzione di un indirizzo.
    fn flush(address: u64);
    /// Passa alle tabelle indicate, della metà inferiore e di quella superiore.
    ///
    /// # Safety
    ///
    /// Come per [`Space::activate`].
    unsafe fn activate(lower: u64, upper: u64);
}

/// Spazio di indirizzamento virtuale.
///
/// Le tabelle occupano pagine fornite da chi chiama e non vengono restituite.
pub struct Space<F> {
    /// Radice della metà inferiore, che identifica lo spazio.
    root: u64,
    /// Radice della metà superiore: è la stessa, se [`Format::HAS_TWO_ROOTS`] è falso.
    upper: u64,
    direct_map: u64,
    active: bool,
    format: PhantomData<F>,
}

/// Fornisce una pagina fisica libera, con qualunque contenuto.
type Frames<'a> = &'a mut dyn FnMut() -> Option<u64>;

impl<F: Format> Space<F> {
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
            upper: 0,
            direct_map,
            active: false,
            format: PhantomData,
        };
        space.root = space.new_table(frames)?;
        space.upper = if F::HAS_TWO_ROOTS {
            space.new_table(frames)?
        } else {
            space.root
        };
        Ok(space)
    }

    /// Crea lo spazio di un processo: condivide la metà superiore con `shared`, la metà inferiore è
    /// vuota.
    ///
    /// `shared` è lo spazio del kernel oppure, se [`crate::has_separate_tables`], uno che contiene
    /// solo ciò che serve a entrarvi. Con una sola radice, le aree aggiunte in seguito compaiono qui solo se la loro
    /// voce di primo livello esisteva già.
    ///
    /// # Safety
    ///
    /// Come per [`Self::new`]. Le tabelle di `shared` devono esistere più a lungo.
    pub unsafe fn for_process(shared: &Self, frames: Frames<'_>) -> Result<Self, MapError> {
        let mut space = Self {
            // Può essere in uso su questo processore: le rimozioni devono scartare le traduzioni.
            active: true,
            ..*shared
        };
        space.root = space.new_table(frames)?;
        if F::HAS_TWO_ROOTS {
            return Ok(space);
        }
        space.upper = space.root;
        for index in index(F::UPPER_START, 4)..ENTRIES {
            // SAFETY: entrambe le tabelle esistono e l'indice è valido.
            unsafe {
                space
                    .entry(space.upper, index)
                    .write(shared.entry(shared.upper, index).read());
            }
        }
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
        for index in 0..=index(LOWER_END - 1, 4) {
            self.release_entry(self.root, index, 4, release);
        }
        release(self.root);
    }

    fn release_entry(&self, table: u64, index: usize, level: u32, release: &mut dyn FnMut(u64)) {
        // SAFETY: indica una voce di una tabella di questo spazio.
        let value = unsafe { self.entry(table, index).read() };
        if !F::is_present(value) {
            return;
        }
        if level > 1 {
            assert!(!F::is_large(value), "pagina grande in un processo");
            for index in 0..ENTRIES {
                self.release_entry(value & F::ADDRESS, index, level - 1, release);
            }
        }
        release(value & F::ADDRESS);
    }

    /// Passa a `visit` indirizzo e permessi di ogni pagina presente nella metà superiore, cioè di ciò
    /// che lo spazio di un processo contiene del kernel. Serve alle prove.
    pub fn visit_kernel_pages(&self, visit: &mut dyn FnMut(u64, Access)) {
        let first = index(F::UPPER_START, 4);
        for index in first..ENTRIES {
            let address = F::UPPER_START + ((index - first) as u64) * table_reach(4);
            self.visit_entry(self.upper, index, 4, address, visit);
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
        if !F::is_present(value) {
            return;
        }
        if level == 1 || F::is_large(value) {
            if let Some((_, access)) = self.translate(address) {
                visit(address, access);
            }
            return;
        }
        for index in 0..ENTRIES {
            let address = address + index as u64 * table_reach(level - 1);
            self.visit_entry(value & F::ADDRESS, index, level - 1, address, visit);
        }
    }

    /// Identifica lo spazio in [`activate_space`].
    #[must_use]
    pub fn root(&self) -> u64 {
        self.root
    }

    /// Radice della metà superiore.
    #[cfg(target_arch = "aarch64")]
    pub(crate) fn upper(&self) -> u64 {
        self.upper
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
        check_range::<F>(virtual_start, length)?;
        let physical_end = physical.checked_add(length).ok_or(MapError::Address)?;
        if !physical.is_multiple_of(PAGE_SIZE) || physical_end > F::ADDRESS + PAGE_SIZE {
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
        let physical = unsafe { entry.replace(0) } & F::ADDRESS;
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
        check_range::<F>(address, PAGE_SIZE)?;
        if self.reserved(address).is_some() {
            return Err(MapError::AlreadyMapped);
        }
        self.write_entry(address, F::reservation(access), access.user, false, frames)
    }

    /// Permessi di una pagina prenotata.
    #[must_use]
    pub fn reserved(&self, address: u64) -> Option<Access> {
        let entry = self.reservation(address)?;
        // SAFETY: `reservation` restituisce una voce di una tabella di questo spazio.
        F::reserved(unsafe { entry.read() })
    }

    /// Prima pagina presente o prenotata da `start` in poi, prima di `end`, con i suoi permessi e l'indirizzo fisico,
    /// se presente. Vale per la metà inferiore, senza pagine grandi.
    #[must_use]
    pub fn next_page(&self, start: u64, end: u64) -> Option<(u64, Option<u64>, Access)> {
        let mut address = start & !(PAGE_SIZE - 1);
        'pages: while address < end.min(LOWER_END) {
            let mut table = self.root;
            for level in (2..=4).rev() {
                // SAFETY: indica una voce di una tabella di questo spazio.
                let value = unsafe { self.entry(table, index(address, level)).read() };
                if !F::is_present(value) || F::is_large(value) {
                    let reach = table_reach(level);
                    address = address / reach * reach + reach;
                    continue 'pages;
                }
                table = value & F::ADDRESS;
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
        check_range::<F>(address & !(PAGE_SIZE - 1), PAGE_SIZE).ok()?;
        let mut table = self.root_of(address);
        for level in (1..=4).rev() {
            let entry = self.entry(table, index(address, level));
            // SAFETY: `entry` indica una voce di una tabella di questo spazio.
            let value = unsafe { entry.read() };
            if level == 1 {
                return F::reserved(value).map(|_| entry);
            }
            if !F::is_present(value) || F::is_large(value) {
                return None;
            }
            table = value & F::ADDRESS;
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
            unsafe { entry.write(F::reservation(access)) };
            return Ok(());
        }
        if access.write && access.execute {
            return Err(MapError::Permissions);
        }
        let entry = self.small_entry(address)?;
        // SAFETY: `small_entry` restituisce una voce di una tabella di questo spazio.
        let before = unsafe { entry.read() };
        let mut value = F::page(before & F::ADDRESS, access, false);
        if F::is_shared(before) {
            value = F::shared(value);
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
            if !F::is_shared(value) {
                entry.write(F::shared(value));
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
            .is_ok_and(|entry| F::is_shared(unsafe { entry.read() }))
    }

    /// Voce di una pagina presente da 4 KiB.
    fn small_entry(&self, address: u64) -> Result<*mut u64, MapError> {
        check_range::<F>(address, PAGE_SIZE)?;
        match self.find(address).ok_or(MapError::NotMapped)? {
            (_, true) => Err(MapError::LargePage),
            (entry, false) => Ok(entry),
        }
    }

    /// Indirizzo fisico e permessi di un indirizzo virtuale.
    #[must_use]
    pub fn translate(&self, address: u64) -> Option<(u64, Access)> {
        check_range::<F>(address & !(PAGE_SIZE - 1), PAGE_SIZE).ok()?;
        let (entry, large) = self.find(address)?;
        // SAFETY: `find` restituisce una voce di una tabella di questo spazio.
        let entry = unsafe { entry.read() };
        let size = if large { LARGE_PAGE_SIZE } else { PAGE_SIZE };
        let physical = (entry & F::ADDRESS & !(size - 1)) + address % size;
        Some((physical, F::access(entry, large)))
    }

    /// Passa a questo spazio.
    ///
    /// # Safety
    ///
    /// Codice in esecuzione, stack, tabelle del processore e ogni riferimento in uso devono essere
    /// mappati agli stessi indirizzi e con permessi sufficienti.
    pub unsafe fn activate(&mut self) {
        self.active = true;
        // SAFETY: garantito da chi chiama.
        unsafe { F::activate(self.root, self.upper) };
    }

    fn root_of(&self, address: u64) -> u64 {
        if address < LOWER_END {
            self.root
        } else {
            self.upper
        }
    }

    /// Vero se all'indirizzo resta una tabella di pagine da 4 KiB, anche vuota.
    fn has_small_pages(&self, address: u64) -> bool {
        let mut table = self.root_of(address);
        (2..=4).rev().all(|level| {
            // SAFETY: la voce appartiene a una tabella di questo spazio.
            let value = unsafe { self.entry(table, index(address, level)).read() };
            table = value & F::ADDRESS;
            F::is_present(value) && !F::is_large(value)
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
        let value = F::page(physical, access, large);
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
        let mut table = self.root_of(address);
        for level in (last + 1..=4).rev() {
            let entry = self.entry(table, index(address, level));
            // SAFETY: `entry` indica una voce di una tabella di questo spazio.
            let mut value = unsafe { entry.read() };
            if !F::is_present(value) {
                value = F::table(self.new_table(frames)?, user);
            } else if F::is_large(value) {
                return Err(MapError::AlreadyMapped);
            }
            // Le tabelle intermedie sono permissive: decide l'ultima voce.
            value |= F::table(0, user);
            // SAFETY: come sopra.
            unsafe { entry.write(value) };
            table = value & F::ADDRESS;
        }

        let entry = self.entry(table, index(address, last));
        // SAFETY: come sopra.
        unsafe {
            if F::is_present(entry.read()) {
                return Err(MapError::AlreadyMapped);
            }
            // Una voce prima assente non è mai nella cache degli indirizzi: non serve svuotarla.
            entry.write(last_value);
        }
        if self.active {
            F::publish();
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
        check_range::<F>(start, length)?;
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
        let mut table = self.root_of(address);
        for level in (1..=4).rev() {
            let entry = self.entry(table, index(address, level));
            // SAFETY: `entry` indica una voce di una tabella di questo spazio.
            let value = unsafe { entry.read() };
            if !F::is_present(value) {
                return None;
            }
            if level == 1 {
                return Some((entry, false));
            }
            if F::is_large(value) {
                return Some((entry, true));
            }
            table = value & F::ADDRESS;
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
            F::flush(address);
        }
    }
}

/// Memoria descritta da una voce di una tabella del livello indicato.
fn table_reach(level: u32) -> u64 {
    PAGE_SIZE << (9 * (level - 1))
}

fn index(address: u64, level: u32) -> usize {
    (address >> (12 + 9 * (level - 1))) as usize % ENTRIES
}

/// Intervallo non vuoto, allineato, che non attraversa gli indirizzi non rappresentabili.
fn check_range<F: Format>(start: u64, length: u64) -> Result<(), MapError> {
    let last = (length > 0 && (start | length).is_multiple_of(PAGE_SIZE))
        .then(|| start.checked_add(length - 1))
        .flatten()
        .ok_or(MapError::Address)?;
    if last < LOWER_END || start >= F::UPPER_START {
        Ok(())
    } else {
        Err(MapError::Address)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;
    use std::vec::Vec;

    use super::*;
    use crate::Cache;
    use crate::entries;

    const KERNEL: u64 = 0xffff_ffff_8000_0000;
    const DATA: Access = Access::READ_WRITE;

    #[repr(C, align(4096))]
    #[derive(Clone)]
    struct Page([u64; ENTRIES]);

    /// Voci di ARM64, senza i comandi per il processore: queste prove non attivano nessuno spazio.
    struct Arm;

    impl Format for Arm {
        const UPPER_START: u64 = entries::UPPER_START;
        const HAS_TWO_ROOTS: bool = entries::HAS_TWO_ROOTS;
        const ADDRESS: u64 = entries::ADDRESS_BITS;

        fn is_present(entry: u64) -> bool {
            entries::is_present(entry)
        }

        fn is_large(entry: u64) -> bool {
            entries::is_large(entry)
        }

        fn table(physical: u64, _user: bool) -> u64 {
            entries::table(physical)
        }

        fn page(physical: u64, access: Access, large: bool) -> u64 {
            entries::page(physical, access, large)
        }

        fn access(entry: u64, _large: bool) -> Access {
            entries::access(entry)
        }

        fn reservation(access: Access) -> u64 {
            entries::reservation(access)
        }

        fn reserved(entry: u64) -> Option<Access> {
            entries::reserved(entry)
        }

        fn shared(entry: u64) -> u64 {
            entries::shared(entry)
        }

        fn is_shared(entry: u64) -> bool {
            entries::is_shared(entry)
        }

        fn publish() {}

        fn flush(_address: u64) {}

        unsafe fn activate(_lower: u64, _upper: u64) {
            unreachable!("spazio di prova attivato");
        }
    }

    macro_rules! for_each_format {
        ($($name:ident)*) => {
            mod x86_64 {
                $(#[test] fn $name() { super::$name::<crate::arch::Native>(); })*
            }
            mod aarch64 {
                $(#[test] fn $name() { super::$name::<super::Arm>(); })*
            }
        };
    }

    for_each_format! {
        a_reserved_page_is_absent_until_used
        a_shared_page_is_never_writable
        mapping_can_be_read_back_and_removed
        large_pages_are_used_only_when_aligned
        failed_mappings_leave_nothing_behind
        process_spaces_share_only_the_kernel_half
        invalid_requests_are_rejected
    }

    /// Radici create da `Space::new`.
    fn roots<F: Format>() -> usize {
        if F::HAS_TWO_ROOTS { 2 } else { 1 }
    }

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

        fn space<F: Format>(&mut self) -> Space<F> {
            let base = self.pages.as_mut_ptr() as u64;
            // SAFETY: `frames` fornisce pagine del vettore, ciascuna una sola volta.
            unsafe { Space::new(base, &mut || self.frame()).unwrap() }
        }

        fn frame(&mut self) -> Option<u64> {
            let frame = (self.used < self.pages.len()).then_some(self.used as u64 * PAGE_SIZE);
            self.used += 1;
            frame
        }

        fn map<F: Format>(
            &mut self,
            space: &mut Space<F>,
            start: u64,
            physical: u64,
            length: u64,
            access: Access,
        ) -> Result<(), MapError> {
            // SAFETY: lo spazio non viene attivato: le mappe non creano accessi alla memoria.
            unsafe { space.map(start, physical, length, access, &mut || self.frame()) }
        }
    }

    fn unmap<F: Format>(space: &mut Space<F>, address: u64) -> Result<u64, MapError> {
        // SAFETY: lo spazio non viene attivato.
        unsafe { space.unmap(address) }
    }

    fn a_reserved_page_is_absent_until_used<F: Format>() {
        let mut memory = Memory::new(16);
        let mut space = memory.space::<F>();
        let start = 0x40_0000;
        let user = Access { user: true, ..DATA };
        let mut reserve = |space: &mut Space<F>, address, access| {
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
        let entry = unsafe { entry.read() };
        assert!(entry & F::ADDRESS == 0 && !F::is_present(entry));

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
        // Tabelle e pagina mappata, che qui non viene da `frame`. La metà superiore non appartiene a un processo.
        assert_eq!(count, released + 1 - (roots::<F>() - 1));
    }

    fn a_shared_page_is_never_writable<F: Format>() {
        let mut memory = Memory::new(16);
        let mut space = memory.space::<F>();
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
        let is_writable = |space: &Space<F>| {
            // SAFETY: indica una voce della memoria simulata.
            let entry = unsafe { space.small_entry(start).unwrap().read() };
            // I permessi per il processore, senza quelli ricordati per la copia.
            !F::is_shared(entry) && F::access(entry, false).write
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

    fn mapping_can_be_read_back_and_removed<F: Format>() {
        let mut memory = Memory::new(16);
        let mut space = memory.space::<F>();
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
        assert_eq!(memory.used, 3 + roots::<F>());
    }

    fn large_pages_are_used_only_when_aligned<F: Format>() {
        let mut memory = Memory::new(16);
        let mut space = memory.space::<F>();
        let access = Access {
            cache: Cache::WriteCombining,
            ..DATA
        };
        let length = 2 * LARGE_PAGE_SIZE + PAGE_SIZE;
        memory.map(&mut space, KERNEL, 0, length, access).unwrap();
        assert_eq!(memory.used, 3 + roots::<F>());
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

    fn failed_mappings_leave_nothing_behind<F: Format>() {
        let mut memory = Memory::new(16);
        let mut space = memory.space::<F>();
        let blocked = KERNEL + 3 * PAGE_SIZE;
        memory.map(&mut space, blocked, 0, PAGE_SIZE, DATA).unwrap();
        assert_eq!(
            memory.map(&mut space, KERNEL, 0x10000, 5 * PAGE_SIZE, DATA),
            Err(MapError::AlreadyMapped)
        );
        assert_eq!(space.translate(KERNEL), None);
        assert_eq!(space.translate(blocked), Some((0, DATA)));

        let mut memory = Memory::new(3 + roots::<F>());
        let mut space = memory.space::<F>();
        // La seconda metà richiede un'altra tabella, che non c'è.
        let start = KERNEL + LARGE_PAGE_SIZE - PAGE_SIZE;
        assert_eq!(
            memory.map(&mut space, start, 0, 2 * PAGE_SIZE, DATA),
            Err(MapError::OutOfMemory)
        );
        assert_eq!(space.translate(start), None);
    }

    fn process_spaces_share_only_the_kernel_half<F: Format>() {
        let mut memory = Memory::new(32);
        let mut kernel = memory.space::<F>();
        memory.map(&mut kernel, KERNEL, 0, PAGE_SIZE, DATA).unwrap();
        let first = memory.used as u64;
        // SAFETY: `frame` fornisce pagine del vettore, ciascuna una sola volta.
        let mut process = unsafe { Space::for_process(&kernel, &mut || memory.frame()).unwrap() };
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

    fn invalid_requests_are_rejected<F: Format>() {
        let mut memory = Memory::new(8);
        let mut space = memory.space::<F>();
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
            (KERNEL, F::ADDRESS + PAGE_SIZE, PAGE_SIZE),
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
