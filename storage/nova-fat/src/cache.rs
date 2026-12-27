//! Settori conservati in memoria, a gruppi di otto.

use alloc::boxed::Box;
use alloc::vec::Vec;

use nova_vfs::{Disk, Error, SECTOR};

pub(crate) type Sector = [u8; SECTOR];

/// Settori di un gruppo.
const GROUP: u64 = 8;

struct Slot {
    /// Numero del gruppo che contiene.
    group: Option<u64>,
    /// Un bit per ogni settore da scrivere.
    changed: u8,
    data: Box<[Sector; GROUP as usize]>,
}

pub(crate) struct Cache {
    slots: Vec<Slot>,
    /// Ogni modifica si ripete per tutte le copie, a questa distanza.
    copies: u64,
    distance: u64,
}

impl Cache {
    pub(crate) fn new(slots: usize, copies: u64, distance: u64) -> Self {
        let slot = |_| Slot {
            group: None,
            changed: 0,
            data: Box::new([[0; SECTOR]; GROUP as usize]),
        };
        Self {
            slots: (0..slots).map(slot).collect(),
            copies,
            distance,
        }
    }

    fn slot(&mut self, disk: &mut impl Disk, sector: u64) -> Result<&mut Slot, Error> {
        let group = sector / GROUP;
        let index = (group % self.slots.len() as u64) as usize;
        if self.slots[index].group != Some(group) {
            self.write_slot(disk, index)?;
            let slot = &mut self.slots[index];
            slot.group = None;
            let first = group * GROUP;
            let count = disk.sectors().saturating_sub(first).min(GROUP) as usize;
            if sector - first >= count as u64 {
                return Err(Error::Damaged);
            }
            disk.read(first, slot.data[..count].as_flattened_mut())
                .map_err(|_| Error::Device)?;
            slot.group = Some(group);
        }
        Ok(&mut self.slots[index])
    }

    pub(crate) fn read(&mut self, disk: &mut impl Disk, sector: u64) -> Result<&Sector, Error> {
        let slot = self.slot(disk, sector)?;
        Ok(&slot.data[(sector % GROUP) as usize])
    }

    pub(crate) fn change(
        &mut self,
        disk: &mut impl Disk,
        sector: u64,
        start: usize,
        data: &[u8],
    ) -> Result<(), Error> {
        let slot = self.slot(disk, sector)?;
        let index = (sector % GROUP) as usize;
        slot.data[index][start..start + data.len()].copy_from_slice(data);
        slot.changed |= 1 << index;
        Ok(())
    }

    pub(crate) fn write_back(&mut self, disk: &mut impl Disk) -> Result<(), Error> {
        (0..self.slots.len()).try_for_each(|index| self.write_slot(disk, index))
    }

    fn write_slot(&mut self, disk: &mut impl Disk, index: usize) -> Result<(), Error> {
        let slot = &mut self.slots[index];
        let Some(group) = slot.group else {
            return Ok(());
        };
        while slot.changed != 0 {
            // I settori vicini si scrivono insieme.
            let start = slot.changed.trailing_zeros();
            let count = (slot.changed >> start).trailing_ones();
            let range = start as usize..(start + count) as usize;
            for copy in 0..self.copies {
                let sector = group * GROUP + u64::from(start) + copy * self.distance;
                disk.write(sector, slot.data[range.clone()].as_flattened())
                    .map_err(|_| Error::Device)?;
            }
            for sector in range {
                slot.changed &= !(1 << sector);
            }
        }
        Ok(())
    }

    /// Dimentica dei settori, che stanno per cambiare sul disco senza passare da qui.
    pub(crate) fn forget(&mut self, sector: u64, count: u64) {
        let groups = sector / GROUP..(sector + count).div_ceil(GROUP);
        for slot in &mut self.slots {
            if slot.group.is_some_and(|group| groups.contains(&group)) {
                slot.group = None;
            }
        }
    }
}
