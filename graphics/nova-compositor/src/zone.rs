use alloc::vec::Vec;

/// Zone di un [`Damage`], al massimo: ognuna richiede un messaggio al driver.
pub const MAX_ZONES: usize = 8;

/// Rettangolo in pixel. Destra e fondo sono esclusi.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Zone {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Zone {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub const fn width(self) -> i32 {
        self.right - self.left
    }

    pub const fn height(self) -> i32 {
        self.bottom - self.top
    }

    pub fn grown(self, amount: i32) -> Self {
        Self::new(
            self.left - amount,
            self.top - amount,
            self.right + amount,
            self.bottom + amount,
        )
    }

    pub fn moved(self, x: i32, y: i32) -> Self {
        Self::new(self.left + x, self.top + y, self.right + x, self.bottom + y)
    }

    /// `None` se è vuota.
    pub fn intersection(self, other: Self) -> Option<Self> {
        let common = Self::new(
            self.left.max(other.left),
            self.top.max(other.top),
            self.right.min(other.right),
            self.bottom.min(other.bottom),
        );
        (common.left < common.right && common.top < common.bottom).then_some(common)
    }

    pub(crate) fn union(self, other: Self) -> Self {
        Self::new(
            self.left.min(other.left),
            self.top.min(other.top),
            self.right.max(other.right),
            self.bottom.max(other.bottom),
        )
    }

    fn area(self) -> i64 {
        i64::from(self.width()) * i64::from(self.height())
    }
}

/// Zone dello schermo da ridisegnare: non si sovrappongono, così ogni pixel si disegna una volta.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Damage {
    zones: Vec<Zone>,
}

impl Damage {
    pub fn zones(&self) -> &[Zone] {
        &self.zones
    }

    pub fn is_empty(&self) -> bool {
        self.zones.is_empty()
    }

    /// Aggiunge la parte di `zone` che cade in `limit`.
    pub fn add(&mut self, zone: Zone, limit: Zone) {
        let Some(mut zone) = zone.intersection(limit) else {
            return;
        };
        loop {
            while let Some(index) = self
                .zones
                .iter()
                .position(|other| zone.intersection(*other).is_some())
            {
                zone = zone.union(self.zones.swap_remove(index));
            }
            if self.zones.len() < MAX_ZONES {
                break;
            }
            // Si unisce a quella che cresce di meno.
            let growth = |other: &Zone| zone.union(*other).area() - other.area();
            let nearest = (0..self.zones.len()).min_by_key(|index| growth(&self.zones[*index]));
            if let Some(nearest) = nearest {
                zone = zone.union(self.zones.swap_remove(nearest));
            }
        }
        self.zones.push(zone);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: Zone = Zone::new(0, 0, 1000, 1000);

    #[test]
    fn zones_never_overlap_and_cover_everything_added() {
        let mut state = 7_u32;
        let mut next = |limit: i32| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8).cast_signed() % limit
        };
        for _ in 0..200 {
            let mut damage = Damage::default();
            let mut added = Vec::new();
            for _ in 0..30 {
                let (left, top) = (next(1200) - 100, next(1200) - 100);
                let zone = Zone::new(left, top, left + next(150), top + next(150));
                damage.add(zone, LIMIT);
                added.extend(zone.intersection(LIMIT));
            }
            let zones = damage.zones();
            assert!(zones.len() <= MAX_ZONES);
            for (index, zone) in zones.iter().enumerate() {
                assert_eq!(zone.intersection(LIMIT), Some(*zone));
                let mut others = zones[index + 1..].iter();
                assert!(others.all(|other| zone.intersection(*other).is_none()));
            }
            for zone in added {
                assert!(
                    zones
                        .iter()
                        .any(|other| other.intersection(zone) == Some(zone))
                );
            }
        }
    }
}
