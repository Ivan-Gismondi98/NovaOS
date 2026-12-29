//! Ricerca nella tabella del sistema UEFI di ciò che `nova-boot-selector` lascia al kernel. Si leggono solo dati: nessun
//! codice del firmware viene eseguito.

use core::ptr;

use nova_boot_protocol::{RawBootInfo, RegionKind, secure_boot};

/// Primi otto byte della tabella del sistema.
const SIGNATURE: u64 = u64::from_le_bytes(*b"IBI SYST");
/// Posizione del numero di tabelle di configurazione e del loro indirizzo, con un firmware a 64 bit.
const COUNT: u64 = 104;
const TABLES: u64 = 112;
/// Una tabella di configurazione: identificatore e indirizzo.
const ENTRY: u64 = 24;
/// I firmware ne hanno una ventina: un numero più grande è un errore.
const MAX_TABLES: u64 = 256;

/// `table` è l'indirizzo fisico della tabella del sistema. Ciò che non è dove dovrebbe non dice nulla.
pub(super) fn secure_boot(table: u64, info: &RawBootInfo) -> Option<bool> {
    let number = |address| Some(u64::from_le_bytes(read(address, info)?));
    if number(table)? != SIGNATURE {
        return None;
    }
    let count = number(table.checked_add(COUNT)?)?;
    let tables = number(table.checked_add(TABLES)?)?;
    if count > MAX_TABLES {
        return None;
    }
    let mut entries = (0..count).map(|index| tables.checked_add(index * ENTRY));
    let entry = entries.find_map(|entry| {
        let entry = entry?;
        (read::<16>(entry, info)? == secure_boot::TABLE).then_some(entry)
    })?;
    secure_boot::decode(&read(number(entry.checked_add(16)?)?, info)?)
}

/// Legge memoria fisica tramite la mappa di Limine, solo dove questa esiste.
fn read<const N: usize>(address: u64, info: &RawBootInfo) -> Option<[u8; N]> {
    let end = address.checked_add(N as u64)?;
    let count = usize::try_from(info.region_count).ok()?;
    let is_mapped = info.regions.get(..count)?.iter().any(|region| {
        let kind = RegionKind::from_raw(region.kind);
        let is_firmware = matches!(
            kind,
            Some(RegionKind::Firmware | RegionKind::AcpiReclaimable | RegionKind::AcpiNvs)
        );
        let region_end = region.base.saturating_add(region.length);
        is_firmware && region.base <= address && end <= region_end
    });
    if !is_mapped {
        return None;
    }
    let pointer = ptr::with_exposed_provenance::<[u8; N]>(
        usize::try_from(info.direct_map_offset.checked_add(address)?).ok()?,
    );
    // SAFETY: Limine garantisce che queste aree si leggano tramite la sua mappa, ancora in uso, e nessuno le modifica.
    Some(unsafe { pointer.read_unaligned() })
}
