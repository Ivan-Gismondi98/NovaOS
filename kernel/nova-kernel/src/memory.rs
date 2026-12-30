//! Memoria del kernel: pagine fisiche, tabelle di pagina e intervalli virtuali.
//!
//! Disposizione virtuale:
//!
//! - **mappa diretta**, allo scostamento scelto dal loader: tutta la memoria utile, mai
//!   eseguibile, in sola lettura per l'immagine del kernel e le tabelle del firmware;
//! - **area dinamica**, 512 GiB: heap, stack e altre pagine assegnate dal kernel;
//! - **kernel**, negli ultimi 2 GiB: ogni segmento con i propri permessi.
//!
//! La metà inferiore è vuota nel kernel. Ogni processo ha la propria, vedere [`UserSpace`]. Quella
//! superiore gli è sempre vietata e contiene tutto il kernel oppure, sui processori esposti a Meltdown,
//! solo ciò che serve a entrarvi: vedere [`separate_programs`].

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ops::Range;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use core::{mem, ptr, slice};

use nova_abi::{DEFAULT_STACK_PAGES, MAX_SHARED_PAGES, PLACED_END, PLACED_START, PlacedAccess};
use nova_acpi::Nodes;
use nova_boot_protocol::{BootInfo, PhysRange, RegionKind};
use nova_hal::{Access, AddressSpace, Cache, Lock, MapError, PAGE_SIZE};
use nova_iommu::Tables;
use nova_memory::{Budget, FrameAllocator, RangeAllocator, RangeError, bitmap_words};
use nova_speculation::{barrier, confine};

use crate::device::Control;
use crate::object::{ContentWriter, SharedMemory, SharedPages};
use crate::{boot_screen, entry, heap, processors};

/// La memoria più bassa resta fuori dall'allocatore: alcuni firmware la usano senza dichiararlo e
/// servirà ad avviare gli altri processori.
const LOW_MEMORY_END: u64 = 1024 * 1024;
const DYNAMIC_SIZE: u64 = 512 * 1024 * 1024 * 1024;
/// Primo indirizzo dell'area dinamica preferita, subito sotto quella del kernel.
const DYNAMIC_START: u64 = 0xffff_ff00_0000_0000;

struct Memory {
    frames: FrameAllocator<'static>,
    space: AddressSpace,
    /// Ciò che del kernel resta nelle tabelle dei programmi, se sono separate.
    entry: Option<AddressSpace>,
    ranges: RangeAllocator,
    direct_map: u64,
}

static KERNEL_ROOT: AtomicU64 = AtomicU64::new(0);
static MEMORY: Lock<Option<Memory>> = Lock::new(None);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MemoryError {
    OutOfFrames,
    Map(MapError),
    Range(RangeError),
}

impl From<MapError> for MemoryError {
    fn from(error: MapError) -> Self {
        Self::Map(error)
    }
}

impl From<RangeError> for MemoryError {
    fn from(error: RangeError) -> Self {
        Self::Range(error)
    }
}

/// Sostituisce le tabelle di pagina del loader, ne recupera la memoria e prepara lo heap.
///
/// # Panics
///
/// Se viene chiamata più di una volta o se la memoria non basta: senza memoria il kernel non può
/// proseguire.
pub(crate) fn init(info: &BootInfo<'_>) {
    let mut memory = MEMORY.lock();
    assert!(memory.is_none(), "memoria già inizializzata");

    let mut frames = frame_allocator(info);
    let direct_map = info.direct_map_offset();
    // SAFETY: l'allocatore fornisce solo RAM libera, che la mappa diretta rende scrivibile sia
    // prima sia dopo il cambio di tabelle.
    let space = unsafe { AddressSpace::new(direct_map, &mut || frames.allocate()) };
    let mut space = match space {
        Ok(space) => space,
        Err(error) => panic!("tabelle di pagina non create: {error:?}"),
    };
    if let Err(error) = map_kernel(info, &mut space, &mut frames) {
        panic!("kernel non mappato: {error:?}");
    }

    let protections = nova_hal::enable_protections();
    boot_screen::forget();
    // SAFETY: il nuovo spazio contiene il kernel e il suo stack agli stessi indirizzi e la stessa
    // mappa diretta. Segmenti ed eccezioni stanno nell'immagine del kernel. È attivo un solo
    // processore.
    unsafe { space.activate() };
    KERNEL_ROOT.store(space.root(), Ordering::Relaxed);

    // Le tabelle del loader non sono più in uso e i suoi dati sono già stati copiati.
    let reclaimed = add_regions(info, &mut frames, RegionKind::LoaderReclaimable);

    let start = dynamic_start(info);
    let mut ranges = RangeAllocator::new(start, start + DYNAMIC_SIZE);
    let heap_start = match ranges.allocate(heap::MAX_SIZE) {
        Ok(start) => start,
        Err(error) => panic!("spazio virtuale non disponibile: {error:?}"),
    };
    let free = frames.free_count();
    *memory = Some(Memory {
        frames,
        space,
        entry: None,
        ranges,
        direct_map,
    });
    drop(memory);

    // SAFETY: l'intervallo è appena stato riservato e non viene mai restituito.
    unsafe { heap::init(heap_start) };
    println!(
        "Tabelle di pagina attive: {} KiB liberi, {} KiB recuperati dal loader",
        free as u64 * PAGE_SIZE / 1024,
        reclaimed as u64 * PAGE_SIZE / 1024
    );
    let [execution, user_access] = nova_hal::PROTECTION_NAMES;
    println!(
        "Protezioni: dati non eseguibili, {execution} {}, {user_access} {}",
        yes_no(protections.user_execution),
        yes_no(protections.user_access)
    );
}

/// Attiva sul primo processore le difese dall'esecuzione speculativa. Va chiamata una volta, dopo [`init`] e
/// [`crate::power::init`], da cui su ARM64 dipendono le risposte del firmware, e prima degli altri processori.
pub(crate) fn defend() {
    // SAFETY: gli interrupt sono ancora disabilitati, le tabelle attive sono quelle definitive e nessun programma
    // è partito.
    let defenses = unsafe { nova_hal::enable_defenses() };
    println!("Esecuzione speculativa: {defenses}");
    if let Some(name) = nova_hal::WIDE_VECTORS {
        println!(
            "Istruzioni {name} nei programmi: {}",
            if nova_hal::has_wide_vectors() {
                "permesse"
            } else {
                "vietate"
            }
        );
    }
}

/// Prepara ciò che i programmi condividono con il kernel, se il processore richiede tabelle separate.
/// Va chiamata dopo l'avvio di tutti i processori e prima del primo processo.
///
/// # Panics
///
/// Se la memoria non basta.
pub(crate) fn separate_programs() {
    if !nova_hal::has_separate_tables() {
        return;
    }
    let result = with(|memory| {
        let (direct_map, frames) = (memory.direct_map, &mut memory.frames);
        // SAFETY: come per lo spazio del kernel, in `init`.
        let mut entry = unsafe { AddressSpace::new(direct_map, &mut || frames.allocate()) }?;
        let code = entry::entry_code().step_by(PAGE_SIZE as usize);
        let code = code.map(|page| (page, Access::READ_EXECUTE));
        for (page, access) in code.chain(nova_hal::entry_pages()) {
            let (physical, _) = memory.space.translate(page).ok_or(MapError::NotMapped)?;
            // SAFETY: stesso indirizzo e stessa memoria dello spazio del kernel, con permessi non
            // maggiori.
            unsafe { entry.map(page, physical, PAGE_SIZE, access, &mut || frames.allocate()) }?;
        }
        // SAFETY: lo spazio contiene ciò che serve e resta nella memoria del kernel. Nessun programma è partito.
        unsafe { nova_hal::use_entry_space(&entry) };
        memory.entry = Some(entry);
        Ok::<_, MapError>(())
    });
    if let Err(error) = result {
        panic!("tabelle separate non preparate: {error:?}");
    }
}

fn yes_no(value: bool) -> &'static str {
    if value { "attivo" } else { "assente" }
}

/// Crea l'allocatore con la sola RAM libera. Le sue mappe occupano l'inizio della prima area
/// abbastanza grande.
fn frame_allocator(info: &BootInfo<'_>) -> FrameAllocator<'static> {
    let usable = |range: PhysRange| range.start().max(LOW_MEMORY_END)..range.end();
    let end = info
        .memory()
        .iter()
        .filter(|region| {
            matches!(
                region.kind,
                RegionKind::Usable | RegionKind::LoaderReclaimable
            )
        })
        .map(|region| region.range.end())
        .max()
        .unwrap_or(0);
    let words = bitmap_words((end / PAGE_SIZE) as usize);
    let sharers = words * u64::BITS as usize;
    let size = (2 * words * size_of::<u64>() + sharers * size_of::<u16>()) as u64;

    let Some(maps) = info
        .memory()
        .iter()
        .filter(|region| region.kind == RegionKind::Usable)
        .map(|region| usable(region.range))
        .find(|range| range.end.saturating_sub(range.start) >= size)
        .map(|range| range.start)
    else {
        panic!("nessuna area di memoria contiene le mappe dell'allocatore");
    };

    let address = (info.direct_map_offset() + maps) as *mut u64;
    // SAFETY: le tre porzioni sono separate, allineate alla pagina e dentro RAM libera, mappata in
    // scrittura e non affidata all'allocatore. Un intero accetta qualunque contenuto iniziale.
    let (managed, free, sharers) = unsafe {
        (
            slice::from_raw_parts_mut(address, words),
            slice::from_raw_parts_mut(address.add(words), words),
            slice::from_raw_parts_mut(address.add(2 * words).cast::<u16>(), sharers),
        )
    };
    let mut frames = FrameAllocator::new(managed, free, sharers);
    for region in info.memory().iter() {
        if region.kind == RegionKind::Usable {
            let range = usable(region.range);
            let start = if range.start == maps {
                (maps + size).next_multiple_of(PAGE_SIZE)
            } else {
                range.start
            };
            frames.add(start, range.end);
        }
    }
    frames
}

fn add_regions(info: &BootInfo<'_>, frames: &mut FrameAllocator<'_>, kind: RegionKind) -> usize {
    info.memory()
        .iter()
        .filter(|region| region.kind == kind)
        .map(|region| frames.add(region.range.start().max(LOW_MEMORY_END), region.range.end()))
        .sum()
}

fn map_kernel(
    info: &BootInfo<'_>,
    space: &mut AddressSpace,
    frames: &mut FrameAllocator<'_>,
) -> Result<(), MapError> {
    let kernel = info.kernel();
    for (start, end, access) in entry::segments() {
        let physical = kernel.physical.start() + (start - kernel.virtual_base);
        // SAFETY: stessi indirizzi e stessa memoria delle tabelle del loader.
        unsafe {
            space.map(start, physical, end - start, access, &mut || {
                frames.allocate()
            })?
        };
    }
    for (address, physical) in nova_hal::board_pages() {
        let access = Access {
            cache: Cache::Device,
            ..Access::READ_WRITE
        };
        // SAFETY: registri di dispositivi, che la HAL usa solo in modo volatile.
        unsafe {
            space.map(address, physical, PAGE_SIZE, access, &mut || {
                frames.allocate()
            })?;
        }
    }

    for region in info.memory().iter() {
        let Some(access) = direct_access(region.kind) else {
            continue;
        };
        let start = region.range.start() & !(PAGE_SIZE - 1);
        let end = region.range.end().next_multiple_of(PAGE_SIZE);
        // SAFETY: stessi indirizzi e stessa memoria delle tabelle del loader. Le aree in sola
        // lettura non hanno riferimenti in scrittura tramite la mappa diretta.
        let result = unsafe {
            space.map(
                info.direct_map_offset() + start,
                start,
                end - start,
                access,
                &mut || frames.allocate(),
            )
        };
        match result {
            // Le aree del firmware possono toccarsi nella stessa pagina: si procede pagina per
            // pagina e si conserva il primo permesso.
            Err(MapError::AlreadyMapped) => map_missing(info, space, frames, start..end, access)?,
            other => other?,
        }
    }
    Ok(())
}

fn map_missing(
    info: &BootInfo<'_>,
    space: &mut AddressSpace,
    frames: &mut FrameAllocator<'_>,
    range: Range<u64>,
    access: Access,
) -> Result<(), MapError> {
    for physical in range.step_by(PAGE_SIZE as usize) {
        let address = info.direct_map_offset() + physical;
        if space.translate(address).is_none() {
            // SAFETY: come in `map_kernel`.
            unsafe {
                space.map(address, physical, PAGE_SIZE, access, &mut || {
                    frames.allocate()
                })?;
            }
        }
    }
    Ok(())
}

/// Permessi nella mappa diretta. Nessuna area è eseguibile; quella del kernel è in sola lettura,
/// altrimenti da qui si potrebbe modificarne il codice.
fn direct_access(kind: RegionKind) -> Option<Access> {
    Some(match kind {
        RegionKind::Usable | RegionKind::LoaderReclaimable => Access::READ_WRITE,
        RegionKind::KernelAndModules
        | RegionKind::AcpiReclaimable
        | RegionKind::AcpiNvs
        | RegionKind::Firmware => Access::READ,
        RegionKind::Framebuffer => Access {
            cache: Cache::WriteCombining,
            ..Access::READ_WRITE
        },
        RegionKind::Reserved | RegionKind::Bad => return None,
    })
}

/// Il loader sceglie la posizione della mappa diretta: l'area dinamica scende finché non la evita.
fn dynamic_start(info: &BootInfo<'_>) -> u64 {
    let direct_start = info.direct_map_offset();
    let direct_end = info
        .memory()
        .iter()
        .map(|region| direct_start + region.range.end())
        .max()
        .unwrap_or(direct_start);
    let mut start = DYNAMIC_START;
    while start < direct_end && direct_start < start + DYNAMIC_SIZE {
        start -= DYNAMIC_SIZE;
    }
    start
}

/// Vedere [`nova_hal::publish_code`], per memoria fisica di un programma.
fn publish_code(direct_map: u64, physical: u64, length: u64) {
    // SAFETY: è RAM, sempre leggibile dalla mappa diretta.
    unsafe { nova_hal::publish_code((direct_map + physical) as *const u8, length as usize) };
}

/// Esegue un'operazione sulla memoria già inizializzata.
fn with<T>(operation: impl FnOnce(&mut Memory) -> T) -> T {
    match MEMORY.lock().as_mut() {
        Some(memory) => {
            // Finché il blocco è occupato il thread non cambia processore.
            memory.frames.prefer(processors::current_node());
            operation(memory)
        }
        None => panic!("memoria non ancora inizializzata"),
    }
}

impl Memory {
    /// Mappa pagine fisiche nuove e azzerate. In caso di errore le restituisce tutte.
    fn map_new(&mut self, start: u64, length: u64, access: Access) -> Result<(), MemoryError> {
        for offset in (0..length).step_by(PAGE_SIZE as usize) {
            let result = self.map_new_page(start + offset, access);
            if result.is_err() {
                self.unmap(start, offset);
                return result;
            }
        }
        Ok(())
    }

    fn map_new_page(&mut self, address: u64, access: Access) -> Result<(), MemoryError> {
        let frame = self.frames.allocate().ok_or(MemoryError::OutOfFrames)?;
        // SAFETY: la pagina è appena stata assegnata: nessun altro la usa, e la mappa diretta la
        // rende scrivibile. Azzerarla evita di esporre dati precedenti.
        unsafe { ptr::write_bytes((self.direct_map + frame) as *mut u8, 0, PAGE_SIZE as usize) };
        // SAFETY: la pagina non ha altri riferimenti.
        let result = unsafe {
            self.space.map(address, frame, PAGE_SIZE, access, &mut || {
                self.frames.allocate()
            })
        };
        if let Err(error) = result {
            self.release(frame);
            return Err(error.into());
        }
        Ok(())
    }

    /// Rimuove pagine mappate con [`Self::map_new`] e le restituisce.
    fn unmap(&mut self, start: u64, length: u64) {
        const BATCH: usize = 64;
        let mut frames = [0; BATCH];
        let mut address = start;
        while address < start + length {
            let remaining = (start + length - address) / PAGE_SIZE;
            let count = BATCH.min(remaining as usize);
            for frame in &mut frames[..count] {
                // SAFETY: chi chiama rinuncia all'intervallo.
                *frame = match unsafe { self.space.unmap(address) } {
                    Ok(frame) => frame,
                    Err(error) => panic!("pagina {address:#x} non rimossa: {error:?}"),
                };
                address += PAGE_SIZE;
            }
            // Solo dopo nessun processore può più scrivere nelle pagine, che tornano disponibili.
            nova_hal::flush_all_processors();
            for frame in &frames[..count] {
                self.release(*frame);
            }
        }
    }

    fn release(&mut self, frame: u64) {
        if let Err(error) = self.frames.free(frame) {
            panic!("pagina fisica {frame:#x} non restituita: {error:?}");
        }
    }
}

/// Memoria di un processo: spazio di indirizzamento e pagine.
pub(crate) struct UserSpace {
    /// Assente dopo [`Self::clear`].
    space: Option<AddressSpace>,
    /// Area in cui il processo può aggiungere memoria.
    ranges: RangeAllocator<Box<[(u64, u64)]>>,
    area: Range<u64>,
    /// Pagine in uso, comprese le tabelle, già sottratte dal budget.
    pages: usize,
    /// Assente dopo [`Self::clear`], così le pagine tornano subito a chi le ha cedute.
    budget: Option<Arc<Budget>>,
    /// Parti che il processo non può togliere una pagina alla volta.
    mappings: Vec<Mapping>,
    /// Il processo ha, o ha avuto, più di un thread: altri processori possono conservarne le
    /// traduzioni.
    threaded: bool,
    /// Può usare [`Self::place`].
    can_place: bool,
    /// Parti di memoria condivisa tra gli indirizzi scelti dal programma, secondo il loro inizio. Non si
    /// sovrappongono.
    pages_shared: BTreeMap<u64, PlacedPages>,
}

/// Memoria condivisa che un processo non usa più.
pub(crate) type Released = Vec<Arc<SharedPages>>;

/// Parte di [`SharedPages`] tra gli indirizzi scelti dal programma.
#[derive(Clone)]
struct PlacedPages {
    end: u64,
    pages: Arc<SharedPages>,
    /// Pagina che corrisponde all'inizio.
    first: u64,
    /// Assente se il programma la può solo leggere, o eseguire.
    writer: Option<ContentWriter>,
}

/// Parte di un processo con regole proprie. Le sue pagine, tranne quelle degli stack, appartengono a
/// qualcun altro e non tornano al kernel insieme alle altre.
struct Mapping {
    range: Range<u64>,
    owner: Owner,
}

/// Resta in uso finché il processo può raggiungerlo.
pub(crate) enum Owner {
    /// Registri e memoria di un dispositivo.
    Device {
        _control: Arc<Control>,
    },
    Memory {
        _memory: Arc<SharedMemory>,
    },
    /// Solo per eliminarla insieme alle altre, vedere [`UserSpace::clear`].
    Pages {
        _pages: Arc<SharedPages>,
    },
    /// Stack di un thread, preceduto da una pagina assente.
    Stack,
}

/// Pagine contigue, che un processo può condividere. Tornano libere quando il valore viene eliminato:
/// deve succedere dopo che processi e dispositivi hanno smesso di usarle.
pub(crate) struct ContiguousPages {
    start: u64,
    pages: usize,
    budget: Arc<Budget>,
}

impl ContiguousPages {
    /// Pagine azzerate, contate a `budget`. `length` è un multiplo di una pagina, diverso da zero.
    pub(crate) fn new(length: u64, budget: &Arc<Budget>) -> Result<Self, MemoryError> {
        let pages = (length / PAGE_SIZE) as usize;
        if !budget.take(pages) {
            return Err(MemoryError::OutOfFrames);
        }
        let align = pages.next_power_of_two();
        let (start, direct_map) = with(|memory| {
            let start = memory.frames.allocate_contiguous(pages, align);
            (start, memory.direct_map)
        });
        let Some(start) = start else {
            budget.give_back(pages);
            return Err(MemoryError::OutOfFrames);
        };
        // Fuori dal blocco: azzerare molta memoria fermerebbe gli altri processori.
        // SAFETY: le pagine sono appena state assegnate, solo a questo valore, e la mappa diretta le
        // rende scrivibili.
        unsafe { ptr::write_bytes((direct_map + start) as *mut u8, 0, length as usize) };
        Ok(Self {
            start,
            pages,
            budget: Arc::clone(budget),
        })
    }

    fn range(&self) -> Range<u64> {
        self.start..self.start + self.length()
    }

    /// Indirizzo per il dispositivo.
    pub(crate) fn address(&self) -> u64 {
        self.start
    }

    /// Indirizzo per il kernel.
    pub(crate) fn kernel_address(&self) -> u64 {
        self.start + with(|memory| memory.direct_map)
    }

    pub(crate) fn length(&self) -> u64 {
        self.pages as u64 * PAGE_SIZE
    }
}

impl Drop for ContiguousPages {
    fn drop(&mut self) {
        with(|memory| {
            for page in 0..self.pages as u64 {
                memory.release(self.start + page * PAGE_SIZE);
            }
        });
        self.budget.give_back(self.pages);
    }
}

/// Pagine azzerate che si occupano al primo uso, contate a chi le ha create. Ognuna torna libera quando non la usa più
/// nemmeno un processo.
pub(crate) struct SparsePages(Lock<SparseTable>);

/// Come le tabelle del processore: ogni pagina di un livello contiene gli indirizzi di quelle del successivo. L'ultimo
/// indica le pagine condivise. Così l'elenco non occupa lo heap del kernel e conta nello stesso limite.
struct SparseTable {
    tables: TablePages,
    root: Option<u64>,
}

const SPARSE_LEVELS: u32 = 3;
const SPARSE_ENTRIES: u64 = PAGE_SIZE / 8;
const _: () = assert!(SPARSE_ENTRIES.pow(SPARSE_LEVELS) >= MAX_SHARED_PAGES);

impl SparseTable {
    fn get(&mut self, index: u64) -> Option<u64> {
        let mut page = match self.root {
            Some(root) => root,
            None => *self.root.insert(self.tables.allocate()?),
        };
        for level in (0..SPARSE_LEVELS).rev() {
            let entry = page + index / SPARSE_ENTRIES.pow(level) % SPARSE_ENTRIES * 8;
            page = match self.tables.read(entry) {
                0 => {
                    let new = self.tables.allocate()?;
                    self.tables.write(entry, new);
                    new
                }
                page => page,
            };
        }
        Some(page)
    }

    /// Libera una pagina e tutto ciò che indica, se `level` non è zero.
    fn release(&mut self, page: u64, level: u32) {
        if level > 0 {
            for entry in 0..SPARSE_ENTRIES {
                match self.tables.read(page + entry * 8) {
                    0 => {}
                    next => self.release(next, level - 1),
                }
            }
        }
        self.tables.release(page);
    }
}

impl SparsePages {
    pub(crate) fn new(budget: Arc<Budget>) -> Self {
        Self(Lock::new(SparseTable {
            tables: TablePages::new(Some(budget), false),
            root: None,
        }))
    }

    /// Indirizzo fisico di una pagina, minore di [`MAX_SHARED_PAGES`], che un processo in più sta per usare: la
    /// restituirà come le proprie.
    fn get(&self, index: u64) -> Result<u64, MemoryError> {
        let mut table = self.0.lock();
        let page = table.get(index).ok_or(MemoryError::OutOfFrames)?;
        // Con il blocco: la pagina resta nella tabella, quindi assegnata.
        with(|memory| memory.frames.share(page))
            .then_some(page)
            .ok_or(MemoryError::OutOfFrames)
    }
}

impl Drop for SparsePages {
    fn drop(&mut self) {
        let mut table = self.0.lock();
        if let Some(root) = table.root.take() {
            table.release(root, SPARSE_LEVELS);
        }
    }
}

/// Pagine contate a un processo finché il valore esiste.
pub(crate) struct Reserved {
    budget: Arc<Budget>,
    pages: usize,
}

impl Drop for Reserved {
    fn drop(&mut self) {
        self.budget.give_back(self.pages);
    }
}

/// Pagine per le tabelle lette dall'unità che isola i dispositivi.
pub(crate) struct TablePages {
    direct_map: u64,
    /// Assente per le tabelle del kernel.
    budget: Option<Arc<Budget>>,
    /// L'unità non legge la cache del processore.
    write_back: bool,
}

impl TablePages {
    pub(crate) fn new(budget: Option<Arc<Budget>>, write_back: bool) -> Self {
        Self {
            direct_map: with(|memory| memory.direct_map),
            budget,
            write_back,
        }
    }

    /// Come [`Tables::allocate`], per una tabella del kernel di più pagine. L'indirizzo è un multiplo di `length`, che è
    /// una potenza di due.
    pub(crate) fn allocate_large(&mut self, length: u64) -> Option<u64> {
        let pages = (length / PAGE_SIZE) as usize;
        let start = with(|memory| memory.frames.allocate_contiguous(pages, pages))?;
        let bytes = (self.direct_map + start) as *mut u8;
        // SAFETY: le pagine sono appena state assegnate e la mappa diretta le rende scrivibili.
        unsafe { ptr::write_bytes(bytes, 0, length as usize) };
        if self.write_back {
            nova_hal::write_back(bytes, length as usize);
        }
        Some(start)
    }
}

/// `nova-iommu` e `isolation` usano solo indirizzi dentro pagine ottenute da `allocate` e `allocate_large`.
impl Tables for TablePages {
    fn allocate(&mut self) -> Option<u64> {
        let page = with(|memory| match &self.budget {
            Some(budget) => budget.allocate(&mut memory.frames),
            None => memory.frames.allocate(),
        })?;
        let start = (self.direct_map + page) as *mut u8;
        // SAFETY: la pagina è appena stata assegnata e la mappa diretta la rende scrivibile.
        unsafe { ptr::write_bytes(start, 0, PAGE_SIZE as usize) };
        if self.write_back {
            nova_hal::write_back(start, PAGE_SIZE as usize);
        }
        Some(page)
    }

    fn release(&mut self, page: u64) {
        with(|memory| memory.release(page));
        if let Some(budget) = &self.budget {
            budget.give_back(1);
        }
    }

    fn read(&self, address: u64) -> u64 {
        // SAFETY: l'indirizzo, allineato, sta in una pagina di `allocate`. L'unità può modificarla,
        // perciò la lettura è volatile.
        unsafe { ((self.direct_map + address) as *const u64).read_volatile() }
    }

    fn write(&mut self, address: u64, value: u64) {
        let target = (self.direct_map + address) as *mut u64;
        // SAFETY: come sopra. Nessun riferimento a queste pagine esiste mai.
        unsafe { target.write_volatile(value) };
        if self.write_back {
            nova_hal::write_back(target.cast(), size_of::<u64>());
        }
    }
}

/// Fine degli indirizzi utilizzabili dai programmi. L'ultima pagina resta libera: alcuni processori
/// gestiscono male un'istruzione che termina esattamente al confine.
pub(crate) const USER_END: u64 = 0x7fff_ffff_f000;

/// L'elenco sta nella memoria del kernel, che un processo non deve poter esaurire.
const MAX_MAPPINGS: usize = 256;
/// Bastano per togliere le aree in qualsiasi ordine, con un margine per il resto della memoria.
const MAX_FREE_RANGES: usize = MAX_MAPPINGS + 128;

/// Parti di [`SharedPages`] in un processo. L'elenco sta nella memoria del kernel.
const MAX_PLACED_PAGES: usize = 4096;

const LARGE_PAGE_SIZE: u64 = 2 * 1024 * 1024;

/// Parte alta di uno stack occupata subito: quasi tutti i thread non vanno oltre.
const READY_STACK: u64 = DEFAULT_STACK_PAGES as u64 * PAGE_SIZE;

/// La parte che contiene un indirizzo, e il suo inizio.
fn part_at(parts: &BTreeMap<u64, PlacedPages>, address: u64) -> Option<(u64, &PlacedPages)> {
    let (start, part) = parts.range(..=address).next_back()?;
    (address < part.end).then_some((*start, part))
}

fn is_shared(parts: &BTreeMap<u64, PlacedPages>, address: u64) -> bool {
    part_at(parts, address).is_some()
}

fn placed_access(access: PlacedAccess) -> Access {
    Access {
        write: access.write,
        execute: access.execute,
        user: access != PlacedAccess::default(),
        ..Access::READ
    }
}

impl UserSpace {
    /// `area` è riservata a [`Self::add`].
    pub(crate) fn new(
        area: Range<u64>,
        can_place: bool,
        budget: Arc<Budget>,
    ) -> Result<Self, MemoryError> {
        assert!(area.end <= USER_END, "area oltre la memoria utente");
        let mut pages = 0;
        let space = with(|memory| {
            let shared = memory.entry.as_ref().unwrap_or(&memory.space);
            // SAFETY: l'allocatore fornisce pagine libere, scrivibili dalla mappa diretta. Lo
            // spazio del kernel non viene mai eliminato.
            unsafe {
                AddressSpace::for_process(shared, &mut || {
                    budget.allocate(&mut memory.frames).inspect(|_| pages += 1)
                })
            }
        })?;
        Ok(Self {
            space: Some(space),
            ranges: RangeAllocator::in_heap(area.start, area.end, MAX_FREE_RANGES),
            area,
            pages,
            budget: Some(budget),
            mappings: Vec::new(),
            threaded: false,
            can_place,
            pages_shared: BTreeMap::new(),
        })
    }

    pub(crate) fn budget(&self) -> Option<Arc<Budget>> {
        self.budget.clone()
    }

    /// Cede una parte delle pagine a un nuovo processo.
    pub(crate) fn split_budget(&self, pages: usize) -> Option<Arc<Budget>> {
        self.budget.as_ref()?.split(pages)
    }

    /// Permette a un nuovo processo di usare le stesse pagine, fino a un proprio limite.
    pub(crate) fn share_budget(&self, pages: usize) -> Option<Arc<Budget>> {
        Some(self.budget.as_ref()?.share(pages))
    }

    pub(crate) fn root(&self) -> u64 {
        self.space.as_ref().map_or(0, AddressSpace::root)
    }

    /// Pagine del kernel presenti nelle tabelle del processo. Serve alle prove.
    pub(crate) fn visit_kernel_pages(&self, visit: &mut dyn FnMut(u64, Access)) {
        if let Some(space) = &self.space {
            space.visit_kernel_pages(visit);
        }
    }

    /// Mappa pagine azzerate all'indirizzo indicato.
    pub(crate) fn map(
        &mut self,
        start: u64,
        length: u64,
        access: Access,
    ) -> Result<(), MemoryError> {
        let end = start.checked_add(length);
        if !end.is_some_and(|end| end <= USER_END) || !length.is_multiple_of(PAGE_SIZE) {
            return Err(MemoryError::Map(MapError::Address));
        }
        let access = Access {
            user: true,
            ..access
        };
        for offset in (0..length).step_by(PAGE_SIZE as usize) {
            let result = self.map_page(start + offset, access);
            if result.is_err() {
                self.unmap(start, offset);
                return result;
            }
        }
        Ok(())
    }

    fn map_page(&mut self, address: u64, access: Access) -> Result<(), MemoryError> {
        let (Some(space), pages, Some(budget)) = (&mut self.space, &mut self.pages, &self.budget)
        else {
            return Err(MemoryError::OutOfFrames);
        };
        with(|memory| {
            let mut allocate = || budget.allocate(&mut memory.frames).inspect(|_| *pages += 1);
            let frame = allocate().ok_or(MemoryError::OutOfFrames)?;
            // SAFETY: la pagina è appena stata assegnata e la mappa diretta la rende scrivibile.
            unsafe {
                ptr::write_bytes(
                    (memory.direct_map + frame) as *mut u8,
                    0,
                    PAGE_SIZE as usize,
                );
            }
            if access.execute {
                publish_code(memory.direct_map, frame, PAGE_SIZE);
            }
            // SAFETY: la pagina non ha altri riferimenti; l'indirizzo è nella metà inferiore.
            let result = unsafe { space.map(address, frame, PAGE_SIZE, access, &mut allocate) };
            if let Err(error) = result {
                memory.release(frame);
                budget.give_back(1);
                *pages -= 1;
                return Err(error.into());
            }
            Ok(())
        })
    }

    /// Rimuove pagine sicuramente mappate con [`Self::map`] o prenotate con [`Self::reserve_page`].
    fn unmap(&mut self, start: u64, length: u64) {
        const BATCH: usize = 64;
        let Some(space) = &mut self.space else {
            return;
        };
        let mut frames = [0; BATCH];
        let mut address = start;
        let mut pages = 0;
        while address < start + length {
            let mut count = 0;
            while count < BATCH && address < start + length {
                if !space.cancel(address) {
                    // SAFETY: le pagine tornano libere solo dopo che nessun processore può più usarle. Un
                    // altro thread del programma che vi accede riceve un errore.
                    frames[count] = match unsafe { space.unmap(address) } {
                        Ok(frame) => frame,
                        Err(error) => panic!("pagina utente {address:#x} non rimossa: {error:?}"),
                    };
                    count += 1;
                    // Quelle condivise contano a chi le ha create.
                    pages += usize::from(!is_shared(&self.pages_shared, address));
                }
                address += PAGE_SIZE;
            }
            if self.threaded && count > 0 {
                nova_hal::flush_all_processors();
            }
            with(|memory| {
                frames[..count]
                    .iter()
                    .for_each(|frame| memory.release(*frame))
            });
        }
        self.pages -= pages;
        if let Some(budget) = &self.budget {
            budget.give_back(pages);
        }
    }

    /// Aggiunge memoria leggibile e scrivibile, a un indirizzo scelto dal kernel.
    pub(crate) fn add(&mut self, length: u64) -> Result<u64, MemoryError> {
        let start = self.ranges.allocate(length)?;
        if let Err(error) = self.map(start, length, Access::READ_WRITE) {
            self.ranges.free(start, length)?;
            return Err(error);
        }
        Ok(start)
    }

    /// Restituisce memoria ottenuta con [`Self::add`], anche solo in parte. Il risultato è memoria di altri, da eliminare
    /// senza tenere blocchi.
    pub(crate) fn remove(&mut self, start: u64, length: u64) -> Result<Released, MemoryError> {
        let invalid = MemoryError::Range(RangeError::Invalid);
        let end = start.checked_add(length).ok_or(invalid)?;
        if end <= PLACED_END {
            self.check_placed(start, length)?;
            if self.pages_shared.len() >= MAX_PLACED_PAGES {
                // Toglierne solo il centro ne crea una in più.
                return Err(MemoryError::OutOfFrames);
            }
            self.unmap(start, length);
            return Ok(self.forget_pages(start..end));
        }
        let shared = self.mappings.iter().position(|mapping| {
            mapping.range == (start..end) && matches!(mapping.owner, Owner::Memory { .. })
        });
        if let Some(index) = shared {
            self.ranges.free(start, length)?;
            // La memoria si elimina solo dopo aver tolto le pagine.
            let mapping = self.mappings.swap_remove(index);
            self.unmap_shared_pages(&mapping.range);
            return Ok(Vec::new());
        }
        if length == 0
            || !(start | length).is_multiple_of(PAGE_SIZE)
            || start < self.area.start
            || end > self.area.end
            || self
                .mappings
                .iter()
                .any(|mapping| mapping.range.start < end && start < mapping.range.end)
        {
            return Err(invalid);
        }
        // Prima di cambiare qualcosa: dopo, le due operazioni devono riuscire entrambe.
        let mut pages = (start..end).step_by(PAGE_SIZE as usize);
        if !pages.all(|page| self.translate(page).is_some()) {
            return Err(MemoryError::Map(MapError::NotMapped));
        }
        self.ranges.free(start, length)?;
        self.unmap(start, length);
        Ok(Vec::new())
    }

    /// Aggiunge memoria azzerata a un indirizzo scelto dal programma. Le pagine si occupano al primo uso, che
    /// termina il programma se sono finite: qui si rifiuta solo ciò che non potrebbe mai avere.
    pub(crate) fn place(
        &mut self,
        start: u64,
        length: u64,
        access: PlacedAccess,
    ) -> Result<(), MemoryError> {
        self.check_place(start, length)?;
        let limit = self.budget.as_ref().map_or(0, |budget| budget.limit());
        if length / PAGE_SIZE > limit as u64 {
            return Err(MemoryError::OutOfFrames);
        }
        let access = placed_access(access);
        for offset in (0..length).step_by(PAGE_SIZE as usize) {
            if let Err(error) = self.reserve_page(start + offset, access) {
                self.unmap(start, offset);
                return Err(error);
            }
        }
        Ok(())
    }

    fn reserve_page(&mut self, address: u64, access: Access) -> Result<(), MemoryError> {
        let (Some(space), pages, Some(budget)) = (&mut self.space, &mut self.pages, &self.budget)
        else {
            return Err(MemoryError::OutOfFrames);
        };
        with(|memory| {
            let mut allocate = || budget.allocate(&mut memory.frames).inspect(|_| *pages += 1);
            // SAFETY: l'indirizzo è nella metà inferiore e la pagina sarà solo del programma.
            unsafe { space.reserve(address, access, &mut allocate) }
        })?;
        Ok(())
    }

    /// Aggiunge una copia di ciò che un altro processo ha ottenuto con [`Self::place`], agli stessi indirizzi. Se
    /// nel frattempo quello cambia la propria memoria la copia può contenerne solo una parte. In caso di errore
    /// resta ciò che è già stato copiato.
    ///
    /// Le pagine restano in comune finché uno dei due non le modifica.
    pub(crate) fn copy_placed(&mut self, source: &Lock<Self>) -> Result<(), MemoryError> {
        let mut address = PLACED_START;
        while address < PLACED_END {
            let mut source = source.lock();
            let result = self.copy_part(&mut source, address);
            // Prima di lasciare il blocco, e anche dopo un errore: poi un thread della sorgente può ricevere
            // una propria copia di queste pagine, e gli altri non devono più modificare quelle in comune.
            if source.threaded {
                nova_hal::flush_all_processors();
            }
            address = result?;
        }
        Ok(())
    }

    /// Copia poche pagine da `address` in poi e restituisce dove proseguire: con il blocco preso gli interrupt
    /// restano fermi.
    fn copy_part(&mut self, source: &mut Self, mut address: u64) -> Result<u64, MemoryError> {
        const PART: usize = 64;
        let shared = &source.pages_shared;
        let source = source.space.as_mut().ok_or(MemoryError::OutOfFrames)?;
        for _ in 0..PART {
            let Some((page, physical, access)) = source.next_page(address, PLACED_END) else {
                return Ok(PLACED_END);
            };
            if let Some((start, part)) = part_at(shared, page) {
                // La troverà al primo uso, come quelle solo prenotate.
                self.reserve_page(page, access)?;
                self.add_copied(start, part, page);
                address = page + PAGE_SIZE;
                continue;
            }
            match physical {
                Some(physical) => {
                    self.map_common(page, physical, access)?;
                    // SAFETY: la pagina resta leggibile. Per modificarla il processo ne riceve una copia.
                    unsafe { source.share(page) }?;
                }
                None => self.reserve_page(page, access)?,
            }
            address = page + PAGE_SIZE;
        }
        Ok(address)
    }

    /// Mette in comune con un altro processo la pagina fisica, che questo usa già con `access`.
    fn map_common(
        &mut self,
        address: u64,
        physical: u64,
        access: Access,
    ) -> Result<(), MemoryError> {
        let (Some(space), pages, Some(budget)) = (&mut self.space, &mut self.pages, &self.budget)
        else {
            return Err(MemoryError::OutOfFrames);
        };
        // Conta per intero: la copia, se servirà, è già nel limite del processo.
        if !budget.take(1) {
            return Err(MemoryError::OutOfFrames);
        }
        *pages += 1;
        let result = with(|memory| {
            if !memory.frames.share(physical) {
                return Err(MemoryError::OutOfFrames);
            }
            let mut allocate = || budget.allocate(&mut memory.frames).inspect(|_| *pages += 1);
            // SAFETY: la pagina resta assegnata finché la usa anche solo uno dei due, e nessuno la può più
            // modificare da quando l'altro la trova in comune. Questo processo non è ancora partito.
            let result = unsafe {
                space
                    .map(address, physical, PAGE_SIZE, access, &mut allocate)
                    .and_then(|()| space.share(address))
            };
            result.map_err(|error| {
                memory.release(physical);
                error.into()
            })
        });
        if result.is_err() {
            budget.give_back(1);
            *pages -= 1;
        }
        result
    }

    /// Dà al processo una copia propria di una pagina in comune. Se gli altri non la usano più, tiene quella.
    fn separate(&mut self, address: u64) -> Result<(), MemoryError> {
        let page = address / PAGE_SIZE * PAGE_SIZE;
        let threaded = self.threaded;
        let space = self.space.as_mut().ok_or(MemoryError::OutOfFrames)?;
        let (old, access) = space.translate(page).ok_or(MapError::NotMapped)?;
        // La pagina è già nel limite del processo, che finora la contava senza averne una sua.
        let copy: Result<_, MemoryError> = with(|memory| {
            if !memory.frames.is_shared(old) {
                return Ok(None);
            }
            let new = memory.frames.allocate().ok_or(MemoryError::OutOfFrames)?;
            Ok(Some((new, memory.direct_map)))
        });
        let new = copy?.map(|(new, direct_map)| {
            let [from, to] = [old, new].map(|page| (direct_map + page) as *mut u8);
            // SAFETY: entrambe le pagine sono RAM visibile dalla mappa diretta. La prima resta assegnata finché
            // questo processo non la restituisce, e nessuno la può modificare; la seconda è appena stata
            // assegnata.
            unsafe { nova_hal::copy_shared(from, to, PAGE_SIZE as usize) };
            new
        });
        // SAFETY: un altro thread che la usa nel frattempo riceve un errore, attende questo blocco e riprova.
        unsafe { space.unmap(page) }?;
        if threaded && new.is_some() {
            // Nessuno deve leggere ancora la vecchia pagina quando un altro modifica la nuova.
            nova_hal::flush_all_processors();
        }
        // SAFETY: la pagina è ora solo di questo processo. Le tabelle necessarie ci sono già.
        unsafe { space.map(page, new.unwrap_or(old), PAGE_SIZE, access, &mut || None) }?;
        if new.is_some() {
            with(|memory| memory.release(old));
        }
        Ok(())
    }

    fn is_common(&self, address: u64) -> bool {
        self.space
            .as_ref()
            .is_some_and(|space| space.is_shared(address))
    }

    pub(crate) fn can_place(&self) -> bool {
        self.can_place
    }

    /// Occupa la pagina che contiene `address`, se è solo prenotata. Falso se non lo è, o senza `user` tra i
    /// permessi.
    fn commit(&mut self, address: u64) -> Result<bool, MemoryError> {
        let access = self
            .space
            .as_ref()
            .and_then(|space| space.reserved(address).filter(|access| access.user));
        let Some(access) = access else {
            return Ok(false);
        };
        let page = address / PAGE_SIZE * PAGE_SIZE;
        if let Some((start, part)) = part_at(&self.pages_shared, page) {
            let pages = Arc::clone(&part.pages);
            let index = part.first + (page - start) / PAGE_SIZE;
            self.map_shared_page(page, &pages, index, access)?;
        } else {
            self.map_page(page, access)?;
        }
        Ok(true)
    }

    fn map_shared_page(
        &mut self,
        address: u64,
        shared: &SharedPages,
        index: u64,
        access: Access,
    ) -> Result<(), MemoryError> {
        let frame = shared.content.get(index)?;
        self.map_shared(address, &(frame..frame + PAGE_SIZE), access)
            .inspect_err(|_| with(|memory| memory.release(frame)))
    }

    /// Aggiunge una parte di memoria condivisa a indirizzi scelti dal programma, dalla pagina `first` in poi.
    pub(crate) fn place_pages(
        &mut self,
        pages: &Arc<SharedPages>,
        first: u64,
        range: Range<u64>,
        access: PlacedAccess,
        can_write: bool,
    ) -> Result<(), MemoryError> {
        let length = range.end.saturating_sub(range.start);
        self.check_place(range.start, length)?;
        let writer = can_write.then(|| pages.writer()).flatten();
        let last = first.checked_add(length / PAGE_SIZE);
        if last.is_none_or(|last| last > MAX_SHARED_PAGES)
            || access.write && writer.is_none()
            // Ciò che si esegue non deve più cambiare, nemmeno per mano di un altro processo.
            || access.execute && pages.writer().is_some()
        {
            return Err(MemoryError::Map(MapError::Permissions));
        }
        if self.pages_shared.len() >= MAX_PLACED_PAGES {
            return Err(MemoryError::OutOfFrames);
        }
        let access = placed_access(access);
        for page in range.clone().step_by(PAGE_SIZE as usize) {
            if let Err(error) = self.reserve_page(page, access) {
                self.unmap(range.start, page - range.start);
                return Err(error);
            }
        }
        let part = PlacedPages {
            end: range.end,
            pages: Arc::clone(pages),
            first,
            writer,
        };
        self.pages_shared.insert(range.start, part);
        Ok(())
    }

    /// Aggiunge la pagina di una parte condivisa, che nel processo di origine inizia a `start`. Va usata in ordine di
    /// indirizzo: l'altro può togliere una parte durante la copia, e qui non ne deve restare più di ciò che si è copiato.
    fn add_copied(&mut self, start: u64, part: &PlacedPages, page: u64) {
        let first = part.first + (page - start) / PAGE_SIZE;
        let end = page + PAGE_SIZE;
        if let Some((start, last)) = self.pages_shared.iter_mut().next_back()
            && last.end == page
            && Arc::ptr_eq(&last.pages, &part.pages)
            && last.writer.is_some() == part.writer.is_some()
            && last.first + (page - start) / PAGE_SIZE == first
        {
            last.end = end;
            return;
        }
        let copy = PlacedPages {
            end,
            first,
            ..part.clone()
        };
        self.pages_shared.insert(page, copy);
    }

    /// Dimentica le parti condivise in un intervallo da cui le pagine sono già state tolte.
    fn forget_pages(&mut self, range: Range<u64>) -> Released {
        for edge in [range.start, range.end] {
            let Some((start, part)) = part_at(&self.pages_shared, edge) else {
                continue;
            };
            if start < edge {
                let mut rest = part.clone();
                rest.first += (edge - start) / PAGE_SIZE;
                if let Some(part) = self.pages_shared.get_mut(&start) {
                    part.end = edge;
                }
                self.pages_shared.insert(edge, rest);
            }
        }
        self.pages_shared
            .extract_if(range, |_, _| true)
            .map(|(_, part)| part.pages)
            .collect()
    }

    /// La memoria condivisa in cui si trova un indirizzo, e la posizione al suo interno.
    pub(crate) fn shared_position(&self, address: u64) -> Option<(Arc<SharedPages>, u64)> {
        let (start, part) = part_at(&self.pages_shared, address)?;
        Some((
            Arc::clone(&part.pages),
            part.first * PAGE_SIZE + (address - start),
        ))
    }

    /// Il programma ha usato un indirizzo assente. Vero se ora esiste e può riprovare; un accesso non permesso
    /// provoca allora un altro errore.
    pub(crate) fn on_missing(&mut self, address: u64) -> bool {
        if address >= USER_END {
            return false;
        }
        // Nemmeno in anticipo la ricerca deve toccare le tabelle del kernel.
        let address = confine(address as usize, USER_END as usize) as u64;
        let result = self.commit(address);
        if matches!(result, Err(MemoryError::OutOfFrames)) {
            println!("Memoria finita");
        }
        // Un altro thread può averla occupata dopo l'errore.
        matches!(result, Ok(true)) || self.translate(address).is_some()
    }

    /// Il programma ha cercato di modificare una pagina presente. Vero se ora può e deve riprovare.
    pub(crate) fn on_refused_write(&mut self, address: u64) -> bool {
        // Un altro thread può averla già ottenuta dopo l'errore.
        self.translate(address)
            .is_some_and(|(_, access)| access.write)
            && (!self.is_common(address) || self.separate(address).is_ok())
    }

    /// Cambia i permessi di memoria ottenuta con [`Self::place`].
    pub(crate) fn protect(
        &mut self,
        start: u64,
        length: u64,
        access: PlacedAccess,
    ) -> Result<(), MemoryError> {
        self.check_placed(start, length)?;
        // Quella condivisa non diventa scrivibile senza il diritto, né eseguibile finché qualcuno la può cambiare.
        if access.execute || access.write {
            let mut parts = self.pages_shared.range(..start + length).rev();
            let mut parts = parts.by_ref().take_while(|(_, part)| part.end > start);
            if parts.any(|(_, part)| {
                access.write && part.writer.is_none()
                    || access.execute && part.pages.writer().is_some()
            }) {
                return Err(MemoryError::Map(MapError::Permissions));
            }
        }
        let access = placed_access(access);
        if access.execute {
            self.publish(start, length);
        }
        let space = self.space.as_mut().ok_or(MemoryError::OutOfFrames)?;
        for page in (start..start + length).step_by(PAGE_SIZE as usize) {
            // SAFETY: la pagina appartiene al programma. Se la usa un altro suo thread, vale uno dei due
            // permessi.
            unsafe { space.protect(page, access) }?;
        }
        if self.threaded {
            nova_hal::flush_all_processors();
        }
        Ok(())
    }

    /// Controlla che il programma possa mettere memoria in questi indirizzi.
    fn check_place(&self, start: u64, length: u64) -> Result<(), MemoryError> {
        let is_valid = self.can_place
            && length != 0
            && (start | length).is_multiple_of(PAGE_SIZE)
            && start >= PLACED_START
            && start
                .checked_add(length)
                .is_some_and(|end| end <= PLACED_END);
        is_valid
            .then_some(())
            .ok_or(MemoryError::Map(MapError::Address))
    }

    /// Come [`Self::check_place`], per memoria già presente.
    fn check_placed(&self, start: u64, length: u64) -> Result<(), MemoryError> {
        self.check_place(start, length)?;
        let space = self.space.as_ref().ok_or(MemoryError::OutOfFrames)?;
        // Indirizzi scelti da un programma: nemmeno in anticipo la ricerca deve uscirne.
        barrier();
        let mut pages = (start..start + length).step_by(PAGE_SIZE as usize);
        pages
            .all(|page| space.reserved(page).is_some() || space.translate(page).is_some())
            .then_some(())
            .ok_or(MemoryError::Map(MapError::NotMapped))
    }

    /// Aggiunge lo stack di un nuovo thread e ne restituisce la fine. Sotto resta una pagina assente:
    /// esaurirlo provoca un errore.
    pub(crate) fn add_stack(&mut self, length: u64) -> Result<u64, MemoryError> {
        if self.mappings.len() == MAX_MAPPINGS {
            return Err(MemoryError::OutOfFrames);
        }
        self.threaded = true;
        let start = self.ranges.allocate(PAGE_SIZE + length)?;
        let end = start + PAGE_SIZE + length;
        if let Err(error) = self.map_stack(start + PAGE_SIZE, length) {
            self.ranges.free(start, PAGE_SIZE + length)?;
            return Err(error);
        }
        self.mappings.push(Mapping {
            range: start..end,
            owner: Owner::Stack,
        });
        Ok(end)
    }

    /// Mappa uno stack all'indirizzo indicato. Le pagine più lontane dalla fine si occupano al primo uso, che
    /// termina il programma se sono finite.
    pub(crate) fn map_stack(&mut self, start: u64, length: u64) -> Result<(), MemoryError> {
        let ready = length.min(READY_STACK);
        let rest = length - ready;
        self.map(start + rest, ready, Access::READ_WRITE)?;
        let access = Access {
            user: true,
            ..Access::READ_WRITE
        };
        for offset in (0..rest).step_by(PAGE_SIZE as usize) {
            if let Err(error) = self.reserve_page(start + offset, access) {
                self.unmap(start, offset);
                self.unmap(start + rest, ready);
                return Err(error);
            }
        }
        Ok(())
    }

    /// Toglie lo stack che termina a `end`, ottenuto con [`Self::add_stack`].
    pub(crate) fn remove_stack(&mut self, end: u64) -> Result<(), MemoryError> {
        let index = self
            .mappings
            .iter()
            .position(|mapping| mapping.range.end == end && matches!(mapping.owner, Owner::Stack));
        let index = index.ok_or(MemoryError::Range(RangeError::Invalid))?;
        let Range { start, end } = self.mappings.swap_remove(index).range;
        self.unmap(start + PAGE_SIZE, end - start - PAGE_SIZE);
        self.ranges.free(start, end - start)?;
        Ok(())
    }

    /// Pagine che il kernel usa per conto del processo.
    pub(crate) fn reserve(&self, pages: usize) -> Option<Reserved> {
        let budget = self.budget.as_ref()?;
        budget.take(pages).then(|| Reserved {
            budget: Arc::clone(budget),
            pages,
        })
    }

    /// Mappa registri o memoria di un dispositivo, tranne le pagine in `reserved`.
    pub(crate) fn add_registers(
        &mut self,
        control: &Arc<Control>,
        physical: Range<u64>,
        reserved: Range<u64>,
        cache: Cache,
    ) -> Result<u64, MemoryError> {
        let access = Access {
            user: true,
            cache,
            ..Access::READ_WRITE
        };
        let managed = |page| with(|memory| memory.frames.manages(page));
        if physical.clone().step_by(PAGE_SIZE as usize).any(managed) {
            return Err(MemoryError::Map(MapError::Address));
        }
        let owner = Owner::Device {
            _control: Arc::clone(control),
        };
        self.add_mapping(owner, slice::from_ref(&physical), reserved, access)
    }

    /// Rende accessibile al programma memoria che resta di `control`.
    pub(crate) fn add_device_memory(
        &mut self,
        control: &Arc<Control>,
        physical: Range<u64>,
    ) -> Result<u64, MemoryError> {
        let access = Access {
            user: true,
            ..Access::READ_WRITE
        };
        self.add_mapping(
            Owner::Device {
                _control: Arc::clone(control),
            },
            slice::from_ref(&physical),
            0..0,
            access,
        )
    }

    /// Rende accessibile memoria condivisa.
    pub(crate) fn add_shared_memory(
        &mut self,
        memory: &Arc<SharedMemory>,
        write: bool,
    ) -> Result<u64, MemoryError> {
        let access = Access {
            user: true,
            write,
            ..Access::READ
        };
        let owner = Owner::Memory {
            _memory: Arc::clone(memory),
        };
        let blocks: Vec<_> = memory.blocks().iter().map(ContiguousPages::range).collect();
        self.add_mapping(owner, &blocks, 0..0, access)
    }

    /// Mappa uno dopo l'altro i blocchi `physical`, tranne le pagine in `reserved`.
    fn add_mapping(
        &mut self,
        owner: Owner,
        physical: &[Range<u64>],
        reserved: Range<u64>,
        access: Access,
    ) -> Result<u64, MemoryError> {
        if self.mappings.len() == MAX_MAPPINGS {
            return Err(MemoryError::OutOfFrames);
        }
        let length = physical.iter().map(|block| block.end - block.start).sum();
        // Con lo stesso allineamento della memoria fisica bastano poche pagine grandi.
        let align = if length < LARGE_PAGE_SIZE {
            PAGE_SIZE
        } else {
            LARGE_PAGE_SIZE
        };
        let start = self.ranges.allocate_aligned(length, align)?;
        let mut address = start;
        let result = physical
            .iter()
            .try_for_each(|&Range { start: first, end }| {
                for part in [
                    first..reserved.start.clamp(first, end),
                    reserved.end.clamp(first, end)..end,
                ] {
                    if !part.is_empty() {
                        self.map_shared(address + (part.start - first), &part, access)?;
                    }
                }
                address += end - first;
                Ok(())
            });
        if let Err(error) = result {
            self.unmap_shared_pages(&(start..start + length));
            self.ranges.free(start, length)?;
            return Err(error);
        }
        self.mappings.push(Mapping {
            range: start..start + length,
            owner,
        });
        Ok(start)
    }

    fn map_shared(
        &mut self,
        address: u64,
        physical: &Range<u64>,
        access: Access,
    ) -> Result<(), MemoryError> {
        let (Some(space), pages, Some(budget)) = (&mut self.space, &mut self.pages, &self.budget)
        else {
            return Err(MemoryError::OutOfFrames);
        };
        with(|memory| {
            let mut allocate = || budget.allocate(&mut memory.frames).inspect(|_| *pages += 1);
            let length = physical.end - physical.start;
            if access.execute {
                publish_code(memory.direct_map, physical.start, length);
            }
            // SAFETY: gli indirizzi sono nella metà inferiore. Le pagine appartengono al
            // proprietario di questa parte, che resta in uso finché sono mappate.
            unsafe { space.map(address, physical.start, length, access, &mut allocate) }
        })?;
        Ok(())
    }

    fn unmap_shared_pages(&mut self, range: &Range<u64>) {
        let Some(space) = &mut self.space else {
            return;
        };
        // SAFETY: come in `unmap`. Le pagine restano del loro proprietario.
        let result = unsafe { space.unmap_range(range.start, range.end - range.start) };
        assert!(result.is_ok(), "area non valida: {range:x?}");
        if self.threaded {
            nova_hal::flush_all_processors();
        }
    }

    /// Indirizzo fisico e permessi di memoria normale del processo. Sono esclusi i registri dei
    /// dispositivi, che il kernel non deve leggere o scrivere per conto di un programma, e la memoria
    /// condivisa, che un altro processo potrebbe modificare durante la copia.
    fn translate(&self, address: u64) -> Option<(u64, Access)> {
        let is_shared = |mapping: &Mapping| {
            mapping.range.contains(&address) && matches!(mapping.owner, Owner::Memory { .. })
        };
        if self.mappings.iter().any(is_shared) {
            return None;
        }
        if address >= USER_END {
            return None;
        }
        // Nemmeno in anticipo la ricerca deve toccare le tabelle del kernel.
        let address = confine(address as usize, USER_END as usize) as u64;
        self.space
            .as_ref()?
            .translate(address)
            .filter(|(_, access)| access.user && access.cache == Cache::Normal)
    }

    /// Copia nel kernel memoria del processo, solo se tutta leggibile dal processo.
    pub(crate) fn read(&mut self, start: u64, target: &mut [u8]) -> Result<(), MemoryError> {
        let mut done = 0;
        while done < target.len() {
            let (source, available) = self.page_part(start, done, false)?;
            let count = available.min(target.len() - done);
            // SAFETY: `page_part` indica RAM del processo, visibile dalla mappa diretta, che resta sua
            // finché dura il prestito di `self`. Un altro suo thread la può modificare.
            unsafe { nova_hal::copy_shared(source, target[done..].as_mut_ptr(), count) };
            done += count;
        }
        Ok(())
    }

    /// Valore di 32 bit che altri thread possono modificare. L'indirizzo deve essere multiplo di 4.
    pub(crate) fn read_atomic(&mut self, address: u64) -> Result<u32, MemoryError> {
        if !address.is_multiple_of(4) {
            return Err(MemoryError::Map(MapError::Address));
        }
        let (source, _) = self.page_part(address, 0, false)?;
        // SAFETY: come in `read`. Un indirizzo allineato non attraversa due pagine.
        Ok(unsafe { AtomicU32::from_ptr(source.cast()) }.load(Ordering::SeqCst))
    }

    /// Controlla che il processo possa leggere e scrivere tutta la memoria indicata.
    pub(crate) fn check_writable(&mut self, start: u64, length: usize) -> Result<(), MemoryError> {
        let mut done = 0;
        while done < length {
            done += self.page_part(start, done, true)?.1;
        }
        Ok(())
    }

    /// Copia dati del kernel in memoria scrivibile dal processo.
    pub(crate) fn write(&mut self, start: u64, source: &[u8]) -> Result<(), MemoryError> {
        self.check_writable(start, source.len())?;
        self.load(start, source)
    }

    /// Scrive il contenuto iniziale di un programma, anche in pagine per lui di sola lettura. Va
    /// usata solo prima che parta.
    pub(crate) fn load(&mut self, start: u64, source: &[u8]) -> Result<(), MemoryError> {
        let mut done = 0;
        while done < source.len() {
            let (target, available) = self.page_part(start, done, false)?;
            let count = available.min(source.len() - done);
            // SAFETY: come in `read`.
            unsafe { nova_hal::copy_shared(source[done..].as_ptr(), target, count) };
            done += count;
        }
        Ok(())
    }

    /// Fa vedere al processore, come istruzioni, ciò che è stato scritto in memoria che il programma può o potrà eseguire.
    pub(crate) fn publish(&self, start: u64, length: u64) {
        let Some(space) = &self.space else {
            return;
        };
        let direct_map = with(|memory| memory.direct_map);
        for page in (start..start + length).step_by(PAGE_SIZE as usize) {
            if let Some((physical, _)) = space.translate(page) {
                publish_code(direct_map, physical, PAGE_SIZE);
            }
        }
    }

    /// Puntatore del kernel al byte `start + offset` del processo e byte rimasti nella sua pagina.
    /// Con `write` la pagina deve essere scrivibile dal processo.
    fn page_part(
        &mut self,
        start: u64,
        offset: usize,
        write: bool,
    ) -> Result<(*mut u8, usize), MemoryError> {
        let missing = MemoryError::Map(MapError::NotMapped);
        let address = start.checked_add(offset as u64).ok_or(missing)?;
        let mut found = self.translate(address);
        if found.is_none()
            && address < USER_END
            && self.commit(confine(address as usize, USER_END as usize) as u64)?
        {
            found = self.translate(address);
        }
        let (mut physical, access) = found.ok_or(missing)?;
        if write {
            if !access.write {
                return Err(missing);
            }
            if self.is_common(address) {
                self.separate(address)?;
                (physical, _) = self.translate(address).ok_or(missing)?;
            }
        }
        // L'indirizzo viene da un programma: fino a qui il processore può aver ignorato i controlli.
        barrier();
        let direct_map = with(|memory| memory.direct_map);
        Ok((
            (direct_map + physical) as *mut u8,
            (PAGE_SIZE - address % PAGE_SIZE) as usize,
        ))
    }
}

impl UserSpace {
    /// Restituisce subito tutta la memoria. Il programma deve essere terminato.
    ///
    /// Il risultato riunisce dispositivi e memoria di altri: va eliminato senza tenere blocchi.
    #[must_use]
    pub(crate) fn clear(&mut self) -> Vec<Owner> {
        let mappings = mem::take(&mut self.mappings);
        for mapping in &mappings {
            // Le pagine degli stack tornano libere con le altre del processo.
            if !matches!(mapping.owner, Owner::Stack) {
                self.unmap_shared_pages(&mapping.range);
            }
        }
        if let Some(space) = self.space.take() {
            // SAFETY: il programma è terminato o mai partito, e i suoi thread sono tornati allo spazio
            // del kernel, come ogni processore che li aveva eseguiti. Le pagine appartengono solo a questo
            // spazio.
            with(|memory| unsafe { space.destroy(&mut |frame| memory.release(frame)) });
            if let Some(budget) = self.budget.take() {
                budget.give_back(mem::take(&mut self.pages));
                budget.close();
            }
        }
        let shared = mem::take(&mut self.pages_shared).into_values();
        let shared = shared.map(|part| Owner::Pages { _pages: part.pages });
        let mappings = mappings.into_iter().map(|mapping| mapping.owner);
        mappings.chain(shared).collect()
    }
}

impl Drop for UserSpace {
    fn drop(&mut self) {
        drop(self.clear());
    }
}

/// Radice delle tabelle di pagina del kernel. Si legge durante il cambio di thread, dove il blocco
/// della memoria non si può prendere.
pub(crate) fn kernel_root() -> u64 {
    KERNEL_ROOT.load(Ordering::Relaxed)
}

/// Mappa memoria nuova per lo heap, in un intervallo che gli è già riservato.
pub(crate) fn map_new(start: u64, length: u64) -> Result<(), MemoryError> {
    with(|memory| memory.map_new(start, length, Access::READ_WRITE))
}

/// Mappa per sempre i registri di un dispositivo, senza cache. Restituisce l'indirizzo virtuale.
pub(crate) fn map_device(physical: u64, length: u64) -> Result<u64, MemoryError> {
    map_outside(physical, length, Cache::Device)
}

/// Mappa per sempre memoria di un dispositivo.
///
/// Rifiuta la RAM affidata al kernel: un errore nei dati del firmware non deve dare accesso alla
/// memoria di qualcun altro.
pub(crate) fn map_outside(physical: u64, length: u64, cache: Cache) -> Result<u64, MemoryError> {
    let access = Access {
        cache,
        ..Access::READ_WRITE
    };
    with(|memory| {
        let end = physical
            .checked_add(length)
            .ok_or(MemoryError::Map(MapError::Address))?;
        let mut pages = (physical..end).step_by(PAGE_SIZE as usize);
        if pages.any(|page| memory.frames.manages(page)) {
            return Err(MemoryError::Map(MapError::Address));
        }
        let start = memory.ranges.allocate(length)?;
        // SAFETY: l'intervallo virtuale è nuovo e la memoria fisica non è RAM del kernel.
        let result = unsafe {
            memory.space.map(start, physical, length, access, &mut || {
                memory.frames.allocate()
            })
        };
        if let Err(error) = result {
            // Una parte può essere stata mappata per poco tempo.
            nova_hal::flush_all_processors();
            memory.ranges.free(start, length)?;
            return Err(error.into());
        }
        Ok(start)
    })
}

/// Pagina per il codice di avvio dei processori, che non si restituisce mai.
pub(crate) fn startup_page(info: &BootInfo<'_>) -> Option<u64> {
    if nova_hal::STARTS_IN_LOW_MEMORY {
        low_page(info)
    } else {
        with(|memory| memory.frames.allocate())
    }
}

/// Cerca una pagina libera sotto il primo MiB, che l'allocatore non usa mai.
pub(crate) fn low_page(info: &BootInfo<'_>) -> Option<u64> {
    info.memory()
        .iter()
        .filter(|region| region.kind == RegionKind::Usable)
        // La prima pagina contiene dati del firmware anche quando risulta libera.
        .map(|region| (region.range.start().max(PAGE_SIZE), region.range.end()))
        .find(|(start, end)| end.min(&LOW_MEMORY_END).saturating_sub(*start) >= PAGE_SIZE)
        .map(|(start, _)| start)
}

/// Rende eseguibile una pagina ottenuta da [`startup_page`], allo stesso indirizzo virtuale e fisico,
/// finché `operation` non termina. `operation` riceve l'indirizzo da cui scriverla.
pub(crate) fn with_startup_page<T>(
    page: u64,
    operation: impl FnOnce(*mut u8) -> T,
) -> Result<T, MemoryError> {
    let writable = with(|memory| {
        // SAFETY: la pagina non ha altri usi e la metà inferiore dello spazio è vuota.
        unsafe {
            memory
                .space
                .map(page, page, PAGE_SIZE, Access::READ_EXECUTE, &mut || {
                    memory.frames.allocate()
                })
        }?;
        Ok::<_, MemoryError>((memory.direct_map + page) as *mut u8)
    })?;
    let result = operation(writable);
    with(|memory| {
        // SAFETY: `operation` è terminata e la pagina non serve più.
        unsafe { memory.space.unmap(page) }
    })?;
    nova_hal::flush_all_processors();
    Ok(result)
}

/// Indica quali aree di memoria sono vicine a quali processori.
pub(crate) fn set_nodes(nodes: &Nodes<'_>) {
    with(|memory| {
        for (area, node) in nodes.memory() {
            if !memory.frames.set_node(area.start, area.end, node) {
                println!("Aree di memoria oltre il limite: vicinanza ignorata per le altre");
                break;
            }
        }
    });
}

/// Pagine di un'area che si trovano nel nodo del processore corrente.
pub(crate) fn count_near(pages: &Pages) -> usize {
    let node = processors::current_node();
    with(|memory| {
        (pages.start..pages.start + pages.length)
            .step_by(PAGE_SIZE as usize)
            .filter_map(|address| memory.space.translate(address))
            .filter(|(physical, _)| memory.frames.node_of(*physical) == Some(node))
            .count()
    })
}

/// Pagine libere.
pub(crate) fn free_frames() -> usize {
    with(|memory| memory.frames.free_count())
}

/// Pagine libere e pagine che il kernel può assegnare in tutto.
pub(crate) fn frames() -> (usize, usize) {
    with(|memory| (memory.frames.free_count(), memory.frames.managed_count()))
}

/// Pagine virtuali contigue, azzerate, precedute da una pagina non mappata. Si liberano quando il
/// valore viene eliminato.
#[derive(Debug)]
pub(crate) struct Pages {
    start: u64,
    length: u64,
}

impl Pages {
    pub(crate) fn new(length: u64, access: Access) -> Result<Self, MemoryError> {
        let length = length
            .checked_next_multiple_of(PAGE_SIZE)
            .filter(|length| *length <= DYNAMIC_SIZE)
            .ok_or(MemoryError::Range(RangeError::Invalid))?;
        with(|memory| {
            let guard = memory.ranges.allocate(length + PAGE_SIZE)?;
            let start = guard + PAGE_SIZE;
            if let Err(error) = memory.map_new(start, length, access) {
                memory.ranges.free(guard, length + PAGE_SIZE)?;
                return Err(error);
            }
            Ok(Self { start, length })
        })
    }

    pub(crate) fn start(&self) -> u64 {
        self.start
    }

    pub(crate) fn bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: le pagine sono mappate, inizializzate e appartengono solo a questo valore. Chi
        // le crea senza permesso di scrittura ottiene un'eccezione, non un accesso indebito.
        unsafe { slice::from_raw_parts_mut(self.start as *mut u8, self.length as usize) }
    }
}

impl Drop for Pages {
    fn drop(&mut self) {
        with(|memory| {
            memory.unmap(self.start, self.length);
            // Se l'elenco degli intervalli è pieno si perdono indirizzi virtuali, non memoria.
            if let Err(error) = memory
                .ranges
                .free(self.start - PAGE_SIZE, self.length + PAGE_SIZE)
            {
                println!("Intervallo virtuale non recuperato: {error:?}");
            }
        });
    }
}

/// Mappa per una prova una pagina azzerata, accessibile al codice utente.
pub(crate) fn map_user_test_page(address: u64, access: Access) -> Result<(), MemoryError> {
    let access = Access {
        user: true,
        ..access
    };
    with(|memory| memory.map_new(address, PAGE_SIZE, access))
}

/// Assegna tutte le pagine fisiche, scrive in ciascuna il proprio indirizzo, lo rilegge quando
/// sono tutte occupate e le restituisce. Serve a una prova: dimostra che nessuna pagina viene
/// assegnata due volte e che tutte sono RAM scrivibile. Restituisce il numero di pagine.
pub(crate) fn check_every_frame() -> Result<usize, u64> {
    with(|memory| {
        let direct_map = memory.direct_map;
        let slot = |frame: u64| (direct_map + frame) as *mut [u64; 2];
        // Le pagine occupate formano un elenco: ognuna contiene il proprio indirizzo e quello
        // della precedente.
        let mut last = 0;
        let mut count = 0;
        while let Some(frame) = memory.frames.allocate() {
            // SAFETY: la pagina è appena stata assegnata e la mappa diretta la rende scrivibile.
            unsafe { slot(frame).write_volatile([frame, last]) };
            last = frame;
            count += 1;
        }
        let mut result = Ok(count);
        while last != 0 {
            // SAFETY: la pagina è ancora assegnata a questa funzione.
            let [own, previous] = unsafe { slot(last).read_volatile() };
            if own != last {
                // L'elenco è alterato: non si può proseguire con la restituzione.
                return Err(last);
            }
            memory.release(last);
            last = previous;
            count -= 1;
        }
        if count != 0 {
            result = Err(0);
        }
        result
    })
}
