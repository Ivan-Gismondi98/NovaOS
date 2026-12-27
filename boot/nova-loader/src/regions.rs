//! Mappa della memoria: da quella del firmware a quella del protocollo di avvio.

use nova_boot_protocol::{PAGE_SIZE, RawBootInfo, RawRegion, RegionKind};

/// Tipo UEFI scelto per la memoria del kernel e dei moduli, tra quelli riservati ai sistemi operativi.
pub const KERNEL_MEMORY: u32 = 0x8000_0001;

/// Area descritta dal firmware.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Descriptor {
    /// Tipo UEFI.
    pub kind: u32,
    pub start: u64,
    pub pages: u64,
}

/// Uso di un tipo di memoria UEFI dopo la fine dei servizi di avvio.
#[must_use]
pub fn memory_kind(uefi: u32) -> RegionKind {
    match uefi {
        // Programmi e dati del caricatore e dei servizi di avvio. Vi stanno ancora stack, segmenti e parte delle
        // tabelle di pagina: il kernel li sostituisce prima di riusare la memoria.
        1..=4 => RegionKind::LoaderReclaimable,
        6 => RegionKind::Firmware,
        7 => RegionKind::Usable,
        8 => RegionKind::Bad,
        9 => RegionKind::AcpiReclaimable,
        10 => RegionKind::AcpiNvs,
        KERNEL_MEMORY => RegionKind::KernelAndModules,
        _ => RegionKind::Reserved,
    }
}

/// Area dello schermo indicato nella struttura di avvio, in pagine intere.
#[must_use]
pub fn screen_region(info: &RawBootInfo) -> Option<RawRegion> {
    let screen = &info.framebuffer;
    let length = u64::from(screen.pitch) * u64::from(screen.height);
    let base = screen.physical_base & !(PAGE_SIZE - 1);
    (screen.physical_base != 0).then_some(RawRegion {
        base,
        length: (screen.physical_base + length).next_multiple_of(PAGE_SIZE) - base,
        kind: RegionKind::Framebuffer as u32,
        reserved: 0,
    })
}

/// Scrive nella struttura di avvio la mappa della memoria, compresa quella dello schermo già indicato. Unisce
/// le aree vicine dello stesso tipo. `descriptors` si può leggere più volte e non ha un ordine preciso.
///
/// Se le aree superano il massimo il conteggio resta quello vero, e il kernel rifiuta la mappa.
pub fn add_regions(info: &mut RawBootInfo, descriptors: impl Iterator<Item = Descriptor> + Clone) {
    let screen = screen_region(info);
    let regions = descriptors
        .filter(|descriptor| descriptor.pages > 0)
        .map(|descriptor| RawRegion {
            base: descriptor.start,
            length: descriptor.pages.saturating_mul(PAGE_SIZE),
            kind: memory_kind(descriptor.kind) as u32,
            reserved: 0,
        })
        .chain(screen);

    let mut count = 0_usize;
    let mut last = None::<RawRegion>;
    let mut store = |region: Option<RawRegion>| {
        if let Some(region) = region {
            if let Some(place) = info.regions.get_mut(count) {
                *place = region;
            }
            count += 1;
        }
    };
    // Le aree si prendono in ordine una alla volta: sono poche centinaia, e non serve altra memoria. A
    // parità di inizio decide la posizione nell'elenco.
    let mut previous = None::<(u64, usize)>;
    while let Some((position, region)) = regions
        .clone()
        .enumerate()
        .filter(|(index, region)| previous.is_none_or(|previous| (region.base, *index) > previous))
        .min_by_key(|(index, region)| (region.base, *index))
    {
        previous = Some((region.base, position));
        match &mut last {
            Some(last) if last.kind == region.kind && last.base + last.length == region.base => {
                last.length += region.length;
            }
            _ => store(last.replace(region)),
        }
    }
    store(last);
    info.region_count = u32::try_from(count).unwrap_or(u32::MAX);
}
