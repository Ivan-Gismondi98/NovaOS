use crate::Errno;

/// Modifica e confronto richiesti da `FUTEX_WAKE_OP`: un solo numero li descrive entrambi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WakeRule {
    change: u32,
    comparison: u32,
    operand: u32,
    threshold: i32,
}

impl WakeRule {
    pub fn decode(code: u32) -> Result<Self, Errno> {
        /// L'operando è la posizione di un bit.
        const SHIFTED: u32 = 8;
        // Dodici bit con segno.
        let signed = |value: u32| (value << 20).cast_signed() >> 20;
        let change = code >> 28;
        let operand = signed(code >> 12);
        let rule = Self {
            change: change & !SHIFTED,
            comparison: code >> 24 & 0xf,
            operand: if change & SHIFTED == 0 {
                operand.cast_unsigned()
            } else {
                1 << (operand & 31)
            },
            threshold: signed(code),
        };
        let is_known = rule.change < 5 && rule.comparison < 6;
        is_known.then_some(rule).ok_or(Errno::NoCall)
    }

    /// Il valore che sostituisce `old`.
    #[must_use]
    pub fn apply(self, old: u32) -> u32 {
        match self.change {
            0 => self.operand,
            1 => old.wrapping_add(self.operand),
            2 => old | self.operand,
            3 => old & !self.operand,
            _ => old ^ self.operand,
        }
    }

    /// Vero se vanno svegliati anche i thread in attesa sul valore modificato, che era `old`.
    #[must_use]
    pub fn is_met(self, old: u32) -> bool {
        let old = old.cast_signed();
        match self.comparison {
            0 => old == self.threshold,
            1 => old != self.threshold,
            2 => old < self.threshold,
            3 => old <= self.threshold,
            4 => old > self.threshold,
            _ => old >= self.threshold,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(change: u32, operand: i32, comparison: u32, threshold: i32) -> WakeRule {
        let bits = |value: i32| value.cast_unsigned() & 0xfff;
        let code = change << 28 | comparison << 24 | bits(operand) << 12 | bits(threshold);
        WakeRule::decode(code).unwrap()
    }

    #[test]
    fn values_change_and_compare_like_on_linux() {
        for (change, operand, expected) in [
            (0, 7, 7),
            (1, -1, 11),
            (2, 3, 15),
            (3, 4, 8),
            (4, 5, 9),
            // Il bit 4.
            (10, 4, 28),
        ] {
            assert_eq!(rule(change, operand, 0, 0).apply(12), expected, "{change}");
        }
        let orders = [-1_i32, 0, 1].map(|difference| {
            [0, 1, 2, 3, 4, 5]
                .map(|kind| rule(0, 0, kind, -5).is_met((-5 + difference).cast_unsigned()))
        });
        assert_eq!(
            orders,
            [
                [false, true, true, true, false, false],
                [true, false, false, true, false, true],
                [false, true, false, false, true, true],
            ]
        );
    }

    #[test]
    fn unknown_rules_are_refused() {
        for code in [5 << 28, 0xd << 28, 6 << 24, 15 << 24] {
            assert_eq!(WakeRule::decode(code), Err(Errno::NoCall), "{code:#x}");
        }
    }
}
