/// Posizione di un gruppo di registri.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Location {
    /// Regione PCI, da 0 a 5.
    pub region: u8,
    pub offset: u32,
    pub length: u32,
}

/// Posizione di tutti i registri, descritta nella configurazione PCI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub common: Location,
    pub notify: Location,
    /// Distanza tra i registri di avviso delle code.
    pub notify_step: u32,
    /// Registri propri del tipo di dispositivo, se ne ha.
    pub device: Option<Location>,
}

impl Layout {
    /// Cerca i registri. `read` restituisce 32 bit della configurazione PCI.
    pub fn find<E>(mut read: impl FnMut(u16) -> Result<u32, E>) -> Result<Option<Self>, E> {
        const VENDOR_SPECIFIC: u8 = 0x09;
        const FIRST: u16 = 0x40;
        const COMMON: u8 = 1;
        const NOTIFY: u8 = 2;
        const DEVICE: u8 = 4;

        let (mut common, mut notify, mut device) = (None, None, None);
        let mut next = read(0x34)? as u8;
        // Un elenco che si richiude su sé stesso non deve bloccare il driver.
        for _ in 0..48 {
            let offset = u16::from(next & !3);
            if offset < FIRST {
                break;
            }
            let header = read(offset)?;
            next = (header >> 8) as u8;
            if header as u8 != VENDOR_SPECIFIC || offset > 0xf0 - 4 {
                continue;
            }
            let location = Location {
                region: read(offset + 4)? as u8,
                offset: read(offset + 8)?,
                length: read(offset + 12)?,
            };
            if location.region > 5 {
                continue;
            }
            // Vale la prima descrizione di ogni tipo: è quella preferita dal dispositivo.
            match (header >> 24) as u8 {
                COMMON => common = common.or(Some(location)),
                NOTIFY if notify.is_none() => notify = Some((location, read(offset + 16)?)),
                DEVICE => device = device.or(Some(location)),
                _ => {}
            }
        }
        Ok(common
            .zip(notify)
            .map(|(common, (notify, notify_step))| Self {
                common,
                notify,
                notify_step,
                device,
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(entries: &[(u16, u32)]) -> Option<Layout> {
        let read = |offset| {
            let entry = entries.iter().find(|(known, _)| *known == offset);
            Ok::<_, ()>(entry.map_or(0, |(_, value)| *value))
        };
        Layout::find(read).unwrap()
    }

    #[test]
    fn registers_are_found() {
        let entries = [
            (0x34, 0x40),
            // Altra funzionalità, da ignorare.
            (0x40, 0x5011),
            (0x50, 0x0110_6009),
            (0x54, 4),
            (0x58, 0),
            (0x5c, 0x1000),
            (0x60, 0x0214_8009),
            (0x64, 4),
            (0x68, 0x3000),
            (0x6c, 0x1000),
            (0x70, 4),
            // Seconda descrizione dei registri comuni, meno adatta.
            (0x80, 0x0110_0009),
            (0x84, 2),
        ];
        let layout = find(&entries).unwrap();
        assert_eq!((layout.common.region, layout.common.length), (4, 0x1000));
        assert_eq!((layout.notify.offset, layout.notify_step), (0x3000, 4));
        assert_eq!(layout.device, None);
        assert_eq!(find(&entries[..6]), None);
    }

    #[test]
    fn malformed_lists_end() {
        assert_eq!(find(&[]), None);
        assert_eq!(find(&[(0x34, 0x40), (0x40, 0x0110_4009)]), None);
        // Regione inesistente e descrizione oltre la fine della configurazione.
        let entries = [
            (0x34, 0x40),
            (0x40, 0x0110_fc09),
            (0x44, 6),
            (0xfc, 0x0210_0009),
        ];
        assert_eq!(find(&entries), None);
    }
}
