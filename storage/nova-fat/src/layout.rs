//! Primo settore del disco: dimensioni e posizione delle parti.

use nova_vfs::{Error, SECTOR};

use crate::blocks::{Area, Chain, Place, Width};
use crate::exfat;

/// Posizioni e dimensioni in settori da [`SECTOR`] byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Layout {
    pub(crate) area: Area,
    /// Cartella principale di FAT12 e FAT16, che precede i dati. Con FAT32 è vuota.
    pub(crate) root_start: u64,
    root_sectors: u64,
    /// Primo blocco della cartella principale, con FAT32.
    root: Option<u32>,
    /// Settore che indica lo spazio libero, con FAT32.
    pub(crate) summary: Option<u64>,
}

impl Layout {
    pub(crate) fn read(data: &[u8; SECTOR], sectors: u64) -> Result<Self, Error> {
        let short = |offset: usize| u16::from_le_bytes([data[offset], data[offset + 1]]);
        let long = |offset: usize| u32::from(short(offset)) | u32::from(short(offset + 2)) << 16;
        if data[510..] != [0x55, 0xaa] {
            return Err(Error::Damaged);
        }
        // Un formato diverso che comincia allo stesso modo.
        if &data[3..11] == b"NTFS    " {
            return Err(Error::Unsupported);
        }
        let sector = short(11);
        let (cluster, copies) = (data[13], data[16]);
        let reserved = short(14);
        let is_valid = matches!(sector, 512 | 1024 | 2048 | 4096)
            && cluster.is_power_of_two()
            && reserved != 0
            && copies != 0
            // Un disco qualsiasi può finire con gli stessi due byte.
            && (data[21] == 0xf0 || data[21] >= 0xf8);
        if !is_valid {
            return Err(Error::Damaged);
        }
        let scale = u64::from(sector) / SECTOR as u64;
        let is_large = short(22) == 0;
        let table_sectors = if is_large { long(36) } else { short(22).into() };
        let total = match short(19) {
            0 => long(32),
            total => total.into(),
        };
        // I dati seguono la tabella, in ogni sua copia, e la cartella principale.
        let table = u64::from(reserved) * scale;
        let table_length = u64::from(table_sectors) * scale;
        let root_start = table + u64::from(copies) * table_length;
        let root_bytes = u64::from(short(17)) * 32;
        let root_sectors = root_bytes.div_ceil(u64::from(sector)) * scale;
        let start = root_start + root_sectors;
        let end = u64::from(total) * scale;
        let cluster_sectors = u64::from(cluster) * scale;
        let clusters = end.saturating_sub(start) / cluster_sectors;
        if table_sectors == 0 || clusters == 0 || end > sectors {
            return Err(Error::Damaged);
        }
        let width = match clusters {
            _ if is_large => Width::Bits28,
            ..0xff5 => Width::Bits12,
            _ => Width::Bits16,
        };
        let area = Area {
            copies: copies.into(),
            ..Area::new(
                width,
                (table, table_length),
                start,
                cluster_sectors,
                clusters,
            )
        };
        let layout = Self {
            area,
            root_start,
            root_sectors,
            root: is_large.then(|| long(44)),
            summary: None,
        };
        let Some(root) = layout.root else {
            return if root_sectors == 0 {
                Err(Error::Damaged)
            } else {
                Ok(layout)
            };
        };
        area.check(root)?;
        let (flags, version, summary) = (short(40), short(42), short(48));
        if version != 0 || root_sectors != 0 {
            return Err(Error::Unsupported);
        }
        // Di solito le copie della tabella sono uguali, ma può valerne una sola.
        let current = if flags & 0x80 != 0 { flags & 0xf } else { 0 };
        if current >= copies.into() {
            return Err(Error::Damaged);
        }
        Ok(Self {
            area: Area {
                table: table + u64::from(current) * table_length,
                // Se ne vale una sola le altre non si toccano.
                copies: if flags & 0x80 != 0 { 1 } else { copies.into() },
                ..area
            },
            summary: (1..reserved)
                .contains(&summary)
                .then(|| u64::from(summary) * scale),
            ..layout
        })
    }

    pub(crate) fn root(&self) -> Place {
        match self.root {
            Some(first) => Place::Chain(Chain::linked(first)),
            None => Place::Fixed {
                start: self.root_start,
                sectors: self.root_sectors,
            },
        }
    }
}

/// Blocchi liberi, dal settore che li indica.
pub(crate) fn free_clusters(data: &[u8; SECTOR]) -> Option<u32> {
    let is_valid = data[..4] == *b"RRaA" && data[484..488] == *b"rrAa";
    let bytes = data[488..].first_chunk().filter(|_| is_valid)?;
    Some(u32::from_le_bytes(*bytes))
}

/// Byte del primo settore con lo stato del volume: il bit più basso dice che non è stato chiuso.
pub(crate) fn state_byte(width: Width) -> usize {
    match width {
        Width::Bits12 | Width::Bits16 => 37,
        Width::Bits28 => 65,
        Width::Bits32 => exfat::STATE_BYTE,
    }
}
