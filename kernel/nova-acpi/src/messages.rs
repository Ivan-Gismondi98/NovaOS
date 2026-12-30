//! Interrupt inviati dai dispositivi come messaggi, su ARM64: tabella IORT.
//!
//! Il controller riconosce ogni dispositivo da un numero, che può essere diverso da quello con cui compare sul bus PCI. La
//! tabella è un elenco di nodi: da quello del bus, attraverso le unità che limitano gli accessi alla memoria, si
//! arriva a quello del controller. A ogni passo il numero può cambiare.

use crate::{AcpiError, HEADER_SIZE, Table, read_u32};

/// Destinazione dei messaggi di un dispositivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MessageRoute {
    /// Identificativo del controller, vedere [`crate::MessageUnit`].
    pub unit: u32,
    /// Numero del dispositivo per quel controller.
    pub device: u32,
}

/// Tabella IORT.
#[derive(Clone, Copy, Debug)]
pub struct MessageRoutes<'a>(&'a [u8]);

mod kind {
    pub(super) const UNITS: u8 = 0;
    pub(super) const PCI: u8 = 2;
    pub(super) const ISOLATION: [u8; 2] = [3, 4];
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

    /// Controller e numero del dispositivo PCI `source` del primo gruppo di bus. `None` se la tabella non lo indica.
    #[must_use]
    pub fn route_of(&self, source: u16) -> Option<MessageRoute> {
        const GROUP: usize = 28;
        let mut offset = read_u32(self.0, HEADER_SIZE + 4).ok()? as usize;
        for _ in 0..self.count().ok()? {
            let node = self.node(offset).ok()?;
            offset += node.len();
            if node[0] == kind::PCI
                && read_u32(node, GROUP) == Ok(0)
                && let Some(route) = self.follow(node, source.into())
            {
                return Some(route);
            }
        }
        None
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
                found if kind::ISOLATION.contains(&found) => {}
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
                        let _ = routes.route_of(source);
                    }
                }
            }
        }
    }
}
