//! Mappa della memoria fisica.

use crate::{PAGE_SIZE, PHYSICAL_LIMIT, RawRegion};

/// Uso di un'area di memoria fisica.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum RegionKind {
    /// RAM libera.
    Usable = 1,
    /// Non utilizzabile e non accessibile tramite la mappa diretta.
    Reserved = 2,
    /// Tabelle ACPI, recuperabile dopo averle lette.
    AcpiReclaimable = 3,
    AcpiNvs = 4,
    /// RAM difettosa.
    Bad = 5,
    /// Dati e codice del loader, compresi stack e tabelle di pagina iniziali. Recuperabile solo
    /// quando il kernel ha sostituito tutto ciò che vi si trova.
    LoaderReclaimable = 6,
    KernelAndModules = 7,
    Framebuffer = 8,
    /// Tabelle e servizi del firmware, accessibili tramite la mappa diretta.
    Firmware = 9,
}

impl RegionKind {
    #[must_use]
    pub fn from_raw(value: u32) -> Option<Self> {
        Some(match value {
            1 => Self::Usable,
            2 => Self::Reserved,
            3 => Self::AcpiReclaimable,
            4 => Self::AcpiNvs,
            5 => Self::Bad,
            6 => Self::LoaderReclaimable,
            7 => Self::KernelAndModules,
            8 => Self::Framebuffer,
            9 => Self::Firmware,
            _ => return None,
        })
    }

    #[must_use]
    pub fn is_direct_mapped(self) -> bool {
        !matches!(self, Self::Reserved | Self::Bad)
    }

    /// Il kernel potrà assegnare queste aree: non devono toccarne altre.
    fn is_exclusive(self) -> bool {
        matches!(self, Self::Usable | Self::LoaderReclaimable)
    }

    pub(crate) fn holds_firmware_tables(self) -> bool {
        matches!(self, Self::AcpiReclaimable | Self::AcpiNvs | Self::Firmware)
    }
}

/// Intervallo non vuoto di indirizzi fisici, entro [`PHYSICAL_LIMIT`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhysRange {
    start: u64,
    end: u64,
}

impl PhysRange {
    #[must_use]
    pub fn new(start: u64, length: u64) -> Option<Self> {
        let end = start.checked_add(length)?;
        (length > 0 && end <= PHYSICAL_LIMIT).then_some(Self { start, end })
    }

    #[must_use]
    pub fn start(self) -> u64 {
        self.start
    }

    /// Primo indirizzo dopo l'intervallo.
    #[must_use]
    pub fn end(self) -> u64 {
        self.end
    }

    #[must_use]
    pub fn length(self) -> u64 {
        self.end - self.start
    }

    #[must_use]
    pub fn overlaps(self, other: Self) -> bool {
        self.start < other.end && other.start < self.end
    }

    #[must_use]
    pub fn contains(self, other: Self) -> bool {
        self.start <= other.start && other.end <= self.end
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub range: PhysRange,
    pub kind: RegionKind,
}

/// Errore nella mappa, con la posizione dell'area che lo ha causato.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapError {
    TooMany,
    NoUsableMemory,
    UnknownKind(usize),
    /// Area vuota oppure oltre i limiti degli indirizzi fisici.
    Range(usize),
    /// Area assegnabile non allineata alla pagina.
    Alignment(usize),
    /// Aree non in ordine di indirizzo.
    Order(usize),
    /// Area assegnabile sovrapposta a un'altra.
    Overlap(usize),
}

/// Mappa controllata: aree in ordine di indirizzo, con quelle assegnabili allineate alla pagina e
/// separate da tutte le altre. Le aree riservate possono invece sovrapporsi tra loro, perché
/// alcuni firmware le descrivono così.
#[derive(Clone, Copy)]
pub struct MemoryMap<'a> {
    regions: &'a [RawRegion],
    end: u64,
}

impl<'a> MemoryMap<'a> {
    pub(crate) const EMPTY: Self = Self {
        regions: &[],
        end: 0,
    };

    pub(crate) fn new(regions: &'a [RawRegion]) -> Result<Self, MapError> {
        let mut previous_start = 0;
        // Fine più alta tra tutte le aree già viste e tra le sole aree assegnabili.
        let mut end = 0;
        let mut exclusive_end = 0;
        let mut usable = false;

        for (index, raw) in regions.iter().enumerate() {
            let kind = RegionKind::from_raw(raw.kind).ok_or(MapError::UnknownKind(index))?;
            let range = PhysRange::new(raw.base, raw.length).ok_or(MapError::Range(index))?;
            if range.start < previous_start {
                return Err(MapError::Order(index));
            }
            if range.start < exclusive_end || (kind.is_exclusive() && range.start < end) {
                return Err(MapError::Overlap(index));
            }
            if kind.is_exclusive() {
                if !range.start.is_multiple_of(PAGE_SIZE) || !range.end.is_multiple_of(PAGE_SIZE) {
                    return Err(MapError::Alignment(index));
                }
                exclusive_end = range.end;
            }
            usable |= kind == RegionKind::Usable;
            previous_start = range.start;
            end = end.max(range.end);
        }
        if !usable {
            return Err(MapError::NoUsableMemory);
        }
        Ok(Self { regions, end })
    }

    pub fn iter(self) -> impl Iterator<Item = Region> + use<'a> {
        // Il costruttore ha già accettato ogni area: filter_map non ne scarta nessuna.
        self.regions.iter().filter_map(|raw| {
            Some(Region {
                range: PhysRange::new(raw.base, raw.length)?,
                kind: RegionKind::from_raw(raw.kind)?,
            })
        })
    }

    /// Byte complessivi delle aree di un tipo.
    #[must_use]
    pub fn total(self, kind: RegionKind) -> u64 {
        self.iter()
            .filter(|region| region.kind == kind)
            .map(|region| region.range.length())
            .fold(0, u64::saturating_add)
    }

    /// Primo indirizzo dopo l'ultima area.
    pub(crate) fn end(self) -> u64 {
        self.end
    }

    /// Vero se una sola area, di tipo accettato, contiene tutto l'intervallo.
    pub(crate) fn contains(self, range: PhysRange, accept: impl Fn(RegionKind) -> bool) -> bool {
        self.iter()
            .any(|region| accept(region.kind) && region.range.contains(range))
    }

    /// Vero se l'intervallo tocca memoria che il kernel potrà assegnare.
    pub(crate) fn touches_assignable(self, range: PhysRange) -> bool {
        self.iter()
            .any(|region| region.kind.is_exclusive() && region.range.overlaps(range))
    }
}
