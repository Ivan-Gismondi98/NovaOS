//! Differenze tra i processori per cui Linux esiste e su cui NOVA OS esegue i suoi programmi.

/// Processore per cui è compilato un programma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Machine {
    X86_64,
    Arm64,
}

/// Numero senza una chiamata.
const NONE: u16 = u16::MAX;
/// Da qui i numeri nuovi sono gli stessi per tutti.
const FIRST_COMMON: u64 = 424;
/// Dopo l'ultimo di quelli noti.
const END_COMMON: u64 = 512;
/// Segna un numero che questo processore non assegna ad alcuna chiamata.
const UNKNOWN: u64 = 1 << 32;

/// Numeri di x86-64 delle chiamate di ARM64, a partire dalla prima. Vengono dalle intestazioni di Linux 6.8, e una prova
/// controlla i nomi.
#[rustfmt::skip]
const ARM64: [u16; 295] = [
    206, 207, 209, 210, 208, 188, 189, 190, 191, 192,
    193, 194, 195, 196, 197, 198, 199, 79, 212, 290,
    291, 233, 281, 32, 292, 72, 294, 254, 255, 16,
    251, 252, 73, 259, 258, 263, 266, 265, 264, 166,
    165, 155, 180, 137, 138, 76, 77, 285, 269, 80,
    81, 161, 91, 268, 260, 93, 257, 3, 153, 293,
    179, 217, 8, 0, 1, 19, 20, 17, 18, 295,
    296, 40, 270, 271, 289, 278, 275, 276, 267, 262,
    5, 162, 74, 75, 277, 283, 286, 287, 280, 163,
    125, 126, 135, 60, 231, 247, 218, 272, 202, 273,
    274, 35, 36, 38, 246, 175, 176, 222, 224, 225,
    223, 226, 227, 228, 229, 230, 103, 101, 142, 144,
    145, 143, 203, 204, 24, 146, 147, 148, 219, 62,
    200, 234, 131, 130, 13, 14, 127, 128, 129, 15,
    141, 140, 169, 114, 106, 113, 105, 117, 118, 119,
    120, 122, 123, 100, 109, 121, 124, 112, 115, 116,
    63, 170, 171, 97, 160, 98, 95, 157, 309, 96,
    164, 159, 39, 110, 102, 107, 104, 108, 186, 99,
    240, 241, 242, 243, 244, 245, 68, 71, 70, 69,
    64, 66, 220, 65, 29, 31, 30, 67, 41, 53,
    49, 50, 43, 42, 51, 52, 44, 45, 54, 55,
    48, 46, 47, 187, 12, 11, 25, 248, 249, 250,
    56, 59, 9, 221, 167, 168, 10, 26, 149, 150,
    151, 152, 27, 28, 216, 237, 239, 238, 256, 279,
    297, 298, 288, 299, NONE, NONE, NONE, NONE, NONE, NONE,
    NONE, NONE, NONE, NONE, NONE, NONE, NONE, NONE, NONE, NONE,
    61, 302, 300, 301, 303, 304, 305, 306, 308, 307,
    310, 311, 312, 313, 314, 315, 316, 317, 318, 319,
    321, 322, 323, 324, 325, 326, 327, 328, 329, 330,
    331, 332, 333, 334, 320,
];

impl Machine {
    /// Quello per cui è compilato questo codice.
    pub const OWN: Self = if cfg!(target_arch = "aarch64") {
        Self::Arm64
    } else {
        Self::X86_64
    };

    /// Nome, come lo comunica `uname`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::X86_64 => "x86_64",
            Self::Arm64 => "aarch64",
        }
    }

    /// Numero nei file ELF.
    #[must_use]
    pub const fn elf(self) -> u16 {
        match self {
            Self::X86_64 => 62,
            Self::Arm64 => 183,
        }
    }

    /// Numero con cui Linux lo indica ai filtri delle chiamate.
    #[must_use]
    pub const fn audit(self) -> u32 {
        match self {
            Self::X86_64 => 0xc000_003e,
            Self::Arm64 => 0xc000_00b7,
        }
    }

    /// Dal numero di una chiamata per questo processore a quello di [`crate::number`], che è di x86-64. Uno sconosciuto
    /// resta tale.
    #[must_use]
    pub fn common_number(self, number: u64) -> u64 {
        if self == Self::X86_64 {
            return number;
        }
        // Linux guarda solo la prima metà del registro.
        let number = number & 0xffff_ffff;
        let old = usize::try_from(number)
            .ok()
            .and_then(|number| ARM64.get(number));
        match old {
            Some(&common) if common != NONE => common.into(),
            None if (FIRST_COMMON..END_COMMON).contains(&number) => number,
            _ => number | UNKNOWN,
        }
    }

    /// Contrario di [`Self::common_number`].
    #[must_use]
    pub fn own_number(self, common: u64) -> u64 {
        if self == Self::X86_64 || common >= FIRST_COMMON {
            return common & !UNKNOWN;
        }
        let position = ARM64.iter().position(|number| u64::from(*number) == common);
        position.map_or(common, |position| position as u64)
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;
    use crate::{name, number};

    #[test]
    fn numbers_of_arm64_lead_to_the_same_calls() {
        // Dall'elenco di Linux per ARM64.
        let known = [
            (0, "io_setup"),
            (5, "setxattr"),
            (17, "getcwd"),
            (24, "dup3"),
            (29, "ioctl"),
            (56, "openat"),
            (63, "read"),
            (72, "pselect6"),
            (79, "newfstatat"),
            (93, "exit"),
            (98, "futex"),
            (113, "clock_gettime"),
            (139, "rt_sigreturn"),
            (160, "uname"),
            (178, "gettid"),
            (203, "connect"),
            (214, "brk"),
            (220, "clone"),
            (222, "mmap"),
            (243, "recvmmsg"),
            (260, "wait4"),
            (278, "getrandom"),
            (291, "statx"),
            (294, "kexec_file_load"),
            (435, "clone3"),
        ];
        for (own, expected) in known {
            let common = Machine::Arm64.common_number(own);
            assert_eq!(name(common), Some(expected));
            assert_eq!(Machine::Arm64.own_number(common), own);
        }
        assert_eq!(Machine::Arm64.common_number(57), number::CLOSE);
        assert_eq!(Machine::X86_64.common_number(57), 57);
    }

    #[test]
    fn no_two_numbers_share_a_call() {
        let mut found: Vec<_> = ARM64.iter().filter(|number| **number != NONE).collect();
        assert_eq!(found.len(), 279);
        found.sort();
        found.dedup();
        assert_eq!(found.len(), 279);
    }

    #[test]
    fn unknown_numbers_never_become_calls() {
        for own in [244, 259, 295, 423, 512, 0xffff_ffff] {
            let common = Machine::Arm64.common_number(own);
            assert_eq!((name(common), common & 0xffff_ffff), (None, own));
            assert_eq!(Machine::Arm64.own_number(common), own);
        }
    }
}
