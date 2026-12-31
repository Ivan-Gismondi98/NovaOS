//! Interrupt inviati dai dispositivi come messaggi, e unità che ne limitano gli accessi alla memoria, su ARM64: tabella
//! IORT.
//!
//! Il controller riconosce ogni dispositivo da un numero, che può essere diverso da quello con cui compare sul bus PCI. La
//! tabella è un elenco di nodi: da quello del bus, attraverso le unità che limitano gli accessi alla memoria, si
//! arriva a quello del controller. A ogni passo il numero può cambiare.

use crate::{AcpiError, HEADER_SIZE, Table, read_u32, read_u64};

/// Destinazione dei messaggi di un dispositivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MessageRoute {
    /// Identificativo del controller, vedere [`crate::MessageUnit`].
    pub unit: u32,
    /// Numero del dispositivo per quel controller.
    pub device: u32,
}

/// Unità SMMUv3 da cui passano gli accessi di un dispositivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IsolationRoute {
    /// Indirizzo fisico dei registri.
    pub registers: u64,
    /// Numero del dispositivo per quell'unità.
    pub device: u32,
}

/// Tabella IORT.
#[derive(Clone, Copy, Debug)]
pub struct MessageRoutes<'a>(&'a [u8]);

mod kind {
    pub(super) const UNITS: u8 = 0;
    pub(super) const PCI: u8 = 2;
    /// Unità precedenti a SMMUv3, che il kernel non usa.
    pub(super) const OLD_ISOLATION: u8 = 3;
    pub(super) const ISOLATION: u8 = 4;
    pub(super) const RESERVED_MEMORY: u8 = 6;
}

const NODE_HEADER: usize = 16;

impl<'a> MessageRoutes<'a> {
    pub fn parse(table: &Table<'a>) -> Result<Self, AcpiError> {
        if &table.signature() != b"IORT" {
            return Err(AcpiError::Signature);
        }
        let routes = Self(table.0);
        let mut offset = read_u32(routes.0, HEADER_SIZE + 4)? as usize;
        if offset < HEADER_SIZE {
            return Err(AcpiError::Length);
        }
        for _ in 0..routes.count()? {
            offset += routes.node(offset)?.len();
        }
        Ok(routes)
    }

    fn count(&self) -> Result<u32, AcpiError> {
        read_u32(self.0, HEADER_SIZE)
    }

    fn node(&self, offset: usize) -> Result<&'a [u8], AcpiError> {
        let rest = self.0.get(offset..).ok_or(AcpiError::Length)?;
        let header = rest.first_chunk::<3>().ok_or(AcpiError::Length)?;
        let length = usize::from(u16::from_le_bytes([header[1], header[2]]));
        if length < NODE_HEADER {
            return Err(AcpiError::Length);
        }
        rest.get(..length).ok_or(AcpiError::Length)
    }

    fn nodes(&self) -> impl Iterator<Item = &'a [u8]> {
        let routes = *self;
        let mut offset = read_u32(self.0, HEADER_SIZE + 4).unwrap_or(0) as usize;
        (0..self.count().unwrap_or(0)).map_while(move |_| {
            let node = routes.node(offset).ok()?;
            offset += node.len();
            Some(node)
        })
    }

    /// Nodi dei bus PCI del primo gruppo.
    fn buses(&self) -> impl Iterator<Item = &'a [u8]> {
        const GROUP: usize = 28;
        self.nodes()
            .filter(|node| node[0] == kind::PCI && read_u32(node, GROUP) == Ok(0))
    }

    /// Controller e numero del dispositivo PCI `source` del primo gruppo di bus. `None` se la tabella non lo indica.
    #[must_use]
    pub fn route_of(&self, source: u16) -> Option<MessageRoute> {
        self.buses()
            .find_map(|node| self.follow(node, source.into()))
    }

    /// Unità che controlla il dispositivo PCI `source` del primo gruppo di bus. `None` se i suoi accessi non passano da
    /// un'unità utilizzabile.
    #[must_use]
    pub fn isolation_of(&self, source: u16) -> Option<IsolationRoute> {
        /// Posizione del modello.
        const MODEL: usize = 40;
        /// Unità che segue la specifica senza eccezioni.
        const GENERIC: u32 = 0;
        self.buses().find_map(|node| {
            let (next, device) = translate(node, source.into())?;
            let unit = self.node(next as usize).ok()?;
            let registers = read_u64(unit, NODE_HEADER).ok()?;
            // Gli altri modelli hanno difetti da aggirare uno per uno.
            let is_usable = unit[0] == kind::ISOLATION
                && read_u32(unit, MODEL) == Ok(GENERIC)
                && registers != 0
                && registers.is_multiple_of(0x1_0000);
            is_usable.then_some(IsolationRoute { registers, device })
        })
    }

    /// Vero se il firmware chiede che alcuni dispositivi raggiungano sempre certe aree di memoria.
    #[must_use]
    pub fn has_reserved_memory(&self) -> bool {
        self.nodes().any(|node| node[0] == kind::RESERVED_MEMORY)
    }

    /// Segue i nodi da quello di un bus.
    fn follow(&self, mut node: &'a [u8], mut device: u32) -> Option<MessageRoute> {
        /// Un bus, un'unità di isolamento, un controller: di più indica un ciclo.
        const MAX_STEPS: usize = 4;
        for _ in 0..MAX_STEPS {
            let (next, number) = translate(node, device)?;
            device = number;
            node = self.node(next as usize).ok()?;
            match node[0] {
                kind::UNITS if read_u32(node, NODE_HEADER).ok()? > 0 => {
                    let unit = read_u32(node, NODE_HEADER + 4).ok()?;
                    return Some(MessageRoute { unit, device });
                }
                kind::OLD_ISOLATION | kind::ISOLATION => {}
                _ => return None,
            }
        }
        None
    }
}

/// Nodo successivo e numero del dispositivo per quel nodo.
fn translate(node: &[u8], device: u32) -> Option<(u32, u32)> {
    const LENGTH: usize = 20;
    /// L'intervallo contiene un solo numero, che vale per il nodo stesso e non per i suoi dispositivi.
    const IS_SINGLE: u32 = 1;
    let count = read_u32(node, 8).ok()? as usize;
    let start = read_u32(node, 12).ok()? as usize;
    let (ranges, _) = node.get(start..)?.as_chunks::<LENGTH>();
    for range in ranges.iter().take(count) {
        let [first, last, output, next, flags] =
            [0, 4, 8, 12, 16].map(|offset| read_u32(range, offset).unwrap_or(0));
        let position = device.checked_sub(first);
        if flags & IS_SINGLE == 0
            && let Some(position) = position.filter(|position| *position <= last)
        {
            return Some((next, output.checked_add(position)?));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::vec::Vec;

    use super::*;
    use crate::tests::table;

    /// Un nodo con gli intervalli indicati: primo numero, ultimo contato da zero, risultato, nodo seguente, opzioni.
    fn node(kind: u8, data: &[u32], ranges: &[[u32; 5]]) -> Vec<u8> {
        let start = NODE_HEADER + 4 * data.len();
        let length = (start + 20 * ranges.len()) as u16;
        let mut node = Vec::from([kind]);
        node.extend(length.to_le_bytes());
        node.extend([0; 5]);
        node.extend((ranges.len() as u32).to_le_bytes());
        node.extend((start as u32).to_le_bytes());
        for value in data.iter().chain(ranges.iter().flatten()) {
            node.extend(value.to_le_bytes());
        }
        node
    }

    fn iort(nodes: &[Vec<u8>]) -> Vec<u8> {
        let mut body = Vec::new();
        for value in [nodes.len() as u32, 48, 0] {
            body.extend(value.to_le_bytes());
        }
        body.extend(nodes.iter().flatten());
        table(b"IORT", &body)
    }

    fn route(nodes: &[Vec<u8>], source: u16) -> Option<(u32, u32)> {
        let bytes = iort(nodes);
        let routes = MessageRoutes::parse(&Table::parse(&bytes).unwrap()).unwrap();
        let route = routes.route_of(source)?;
        Some((route.unit, route.device))
    }

    const UNITS: u32 = 48;
    const ISOLATION: u32 = UNITS + 24;

    #[test]
    fn a_device_is_followed_to_its_unit() {
        let units = node(kind::UNITS, &[1, 7], &[]);
        assert_eq!(units.len(), 24);
        let direct = node(kind::PCI, &[0; 5], &[[0, 0xffff, 0x100, UNITS, 0]]);
        assert_eq!(
            route(&[units.clone(), direct.clone()], 0x18),
            Some((7, 0x118))
        );

        let isolation = node(4, &[0; 3], &[[0, 0, 9, UNITS, 1], [0, 0xff, 32, UNITS, 0]]);
        let through = node(
            kind::PCI,
            &[0; 5],
            &[[0, 7, 0, 0, 0], [8, 0xff, 0, ISOLATION, 0]],
        );
        let nodes = [units.clone(), isolation, through];
        assert_eq!(route(&nodes, 10), Some((7, 34)));
        // Nodo non valido, numero fuori da ogni intervallo.
        assert_eq!(route(&nodes, 3), None);
        assert_eq!(route(&nodes, 0x200), None);
        // Un altro gruppo di bus.
        let other = node(kind::PCI, &[0, 0, 0, 1, 0], &[[0, 0xffff, 0, UNITS, 0]]);
        assert_eq!(route(&[units, other], 1), None);
    }

    #[test]
    fn a_device_is_followed_to_the_unit_that_limits_it() {
        let find = |nodes: &[Vec<u8>], source| {
            let bytes = iort(nodes);
            let routes = MessageRoutes::parse(&Table::parse(&bytes).unwrap()).unwrap();
            let route = routes.isolation_of(source);
            let route = route.map(|route| (route.registers, route.device));
            (route, routes.has_reserved_memory())
        };
        let units = node(kind::UNITS, &[1, 7], &[]);
        let bus = node(
            kind::PCI,
            &[0; 5],
            &[[0, 0xff, 0x100, ISOLATION, 0], [0x100, 0xff, 0, UNITS, 0]],
        );
        let isolation = |kind, registers, model| {
            let data = [registers, 1, 0, 0, 0, 0, model];
            node(kind, &data, &[[0, 0xffff, 0, UNITS, 0]])
        };
        let nodes = [units.clone(), isolation(4, 0x905_0000, 0), bus.clone()];
        assert_eq!(find(&nodes, 0x18), (Some((0x1_0905_0000, 0x118)), false));
        assert_eq!(route(&nodes, 0x18), Some((7, 0x118)));
        // Questo raggiunge la memoria senza passare dall'unità.
        assert_eq!(find(&nodes, 0x118), (None, false));

        // Unità precedente, registri non allineati, modello con difetti noti.
        for unit in [
            isolation(3, 0x905_0000, 0),
            isolation(4, 0x905_1000, 0),
            isolation(4, 0x905_0000, 2),
        ] {
            assert_eq!(find(&[units.clone(), unit, bus.clone()], 0x18).0, None);
        }
        assert!(find(&[units, node(6, &[0; 3], &[])], 0).1);
    }

    #[test]
    fn cycles_and_overflows_are_refused() {
        let cycle = node(4, &[0; 3], &[[0, 0xffff, 0, UNITS, 0]]);
        let bus = node(kind::PCI, &[0; 5], &[[0, 0xffff, 0, UNITS, 0]]);
        assert_eq!(route(&[cycle, bus], 1), None);
        let units = node(kind::UNITS, &[1, 7], &[]);
        let large = node(kind::PCI, &[0; 5], &[[0, 0xffff, u32::MAX, UNITS, 0]]);
        assert_eq!(route(&[units, large], 1), None);
    }

    #[test]
    fn altered_tables_never_panic() {
        let good = iort(&[
            node(kind::UNITS, &[1, 7], &[]),
            node(kind::PCI, &[0; 5], &[[0, 0xffff, 0, UNITS, 0]]),
        ]);
        for index in HEADER_SIZE..good.len() {
            for value in [0, 1, 0x7f, 0xff] {
                let mut bytes = good.clone();
                let change = value - i16::from(bytes[index]);
                bytes[index] = value as u8;
                bytes[9] = bytes[9].wrapping_sub(change as u8);
                if let Ok(routes) = MessageRoutes::parse(&Table::parse(&bytes).unwrap()) {
                    for source in [0, 1, 0xffff] {
                        let _ = (routes.route_of(source), routes.isolation_of(source));
                        let _ = routes.has_reserved_memory();
                    }
                }
            }
        }
    }
}
