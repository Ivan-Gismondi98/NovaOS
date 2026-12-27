//! Primo settore del disco: dimensioni e posizione delle parti.

use nova_vfs::{Error, SECTOR};

/// Numero del primo blocco.
pub(crate) const FIRST: u32 = 2;

/// Bit di ogni valore della tabella dei blocchi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Width {
    Bits12 = 12,
    Bits16 = 16,
    Bits32 = 32,
}

impl Width {
    /// Primo byte del valore di un blocco, e quanti leggerne.
    pub(crate) fn position(self, cluster: u32) -> (u64, usize) {
        let cluster = u64::from(cluster);
        match self {
            Self::Bits12 => (cluster + cluster / 2, 2),
            Self::Bits16 => (cluster * 2, 2),
            Self::Bits32 => (cluster * 4, 4),
        }
    }

    /// Primo dei valori che indicano l'ultimo blocco di una catena.
    pub(crate) fn end(self) -> u32 {
        match self {
            Self::Bits12 => 0xff8,
            Self::Bits16 => 0xfff8,
            Self::Bits32 => 0x0fff_fff8,
        }
    }
}

/// Posizioni e dimensioni in settori da [`SECTOR`] byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Layout {
    pub(crate) width: Width,
    /// Copia in uso della tabella dei blocchi.
    pub(crate) table: u64,
    /// Cartella principale di FAT12 e FAT16, che precede i dati. Con FAT32 è vuota.
    pub(crate) root_start: u64,
    pub(crate) root_sectors: u64,
    /// Primo blocco della cartella principale, con FAT32.
    pub(crate) root: Option<u32>,
    data: u64,
    /// Fine dei dati.
    pub(crate) end: u64,
    pub(crate) cluster_sectors: u64,
    pub(crate) clusters: u32,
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
        // Formati diversi che cominciano allo stesso modo.
        if matches!(&data[3..11], b"EXFAT   " | b"NTFS    ") {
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
            _ if is_large => Width::Bits32,
            ..0xff5 => Width::Bits12,
            _ => Width::Bits16,
        };
        // Contano solo i blocchi che hanno un posto nella tabella.
        let places = table_length * (SECTOR * 8) as u64 / width as u64;
        let clusters = clusters
            .min(places.saturating_sub(FIRST.into()))
            .min((width.end() - 8).into()) as u32;
        let layout = Self {
            width,
            table,
            root_start,
            root_sectors,
            root: is_large.then(|| long(44)),
            data: start,
            end: start + u64::from(clusters) * cluster_sectors,
            cluster_sectors,
            clusters,
            summary: None,
        };
        let Some(root) = layout.root else {
            return if root_sectors == 0 {
                Err(Error::Damaged)
            } else {
                Ok(layout)
            };
        };
        layout.check(root)?;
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
            table: table + u64::from(current) * table_length,
            summary: (1..reserved)
                .contains(&summary)
                .then(|| u64::from(summary) * scale),
            ..layout
        })
    }

    /// Controlla il numero di un blocco.
    pub(crate) fn check(&self, cluster: u32) -> Result<u32, Error> {
        let is_valid = (FIRST..FIRST + self.clusters).contains(&cluster);
        is_valid.then_some(cluster).ok_or(Error::Damaged)
    }

    /// Primo settore di un blocco controllato.
    pub(crate) fn sector(&self, cluster: u32) -> u64 {
        self.data + u64::from(cluster - FIRST) * self.cluster_sectors
    }
}

/// Blocchi liberi, dal settore che li indica.
pub(crate) fn free_clusters(data: &[u8; SECTOR]) -> Option<u32> {
    let is_valid = data[..4] == *b"RRaA" && data[484..488] == *b"rrAa";
    let bytes = data[488..].first_chunk().filter(|_| is_valid)?;
    Some(u32::from_le_bytes(*bytes))
}
