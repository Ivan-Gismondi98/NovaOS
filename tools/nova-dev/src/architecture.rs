//! Processori per cui si compila NOVA OS.

use std::path::{Path, PathBuf};

use nova_app_manifest::Processor;
use nova_elf::Machine;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Architecture {
    X86_64,
    Arm64,
}

impl Architecture {
    /// Target del compilatore per kernel, driver e servizi, che non usano la libreria standard.
    pub(crate) const fn system_target(self) -> &'static str {
        match self {
            Self::X86_64 => "x86_64-unknown-none",
            // Senza virgola mobile, come quello di x86-64: il kernel non deve usare i registri vettoriali.
            Self::Arm64 => "aarch64-unknown-none-softfloat",
        }
    }

    /// Target dei programmi che usano la libreria standard, descritto in `userland`.
    pub(crate) const fn application_target(self) -> &'static str {
        match self {
            Self::X86_64 => "x86_64-unknown-nova",
            Self::Arm64 => "aarch64-unknown-nova",
        }
    }

    /// Cartella con kernel, driver e servizi compilati, da quella del repository.
    pub(crate) fn system_programs(self, root: &Path) -> PathBuf {
        root.join("target").join(self.system_target()).join("debug")
    }

    /// Target del compilatore per ciò che avvia il firmware.
    pub(crate) const fn uefi_target(self) -> &'static str {
        match self {
            Self::X86_64 => "x86_64-unknown-uefi",
            Self::Arm64 => "aarch64-unknown-uefi",
        }
    }

    /// Percorso che il firmware cerca su un supporto senza voci di avvio registrate.
    pub(crate) const fn boot_file(self) -> &'static str {
        match self {
            Self::X86_64 => "::/EFI/BOOT/BOOTX64.EFI",
            Self::Arm64 => "::/EFI/BOOT/BOOTAA64.EFI",
        }
    }

    /// Come lo chiamano i pacchetti.
    pub(crate) const fn processor(self) -> Processor {
        match self {
            Self::X86_64 => Processor::X86_64,
            Self::Arm64 => Processor::Arm64,
        }
    }

    pub(crate) const fn machine(self) -> Machine {
        match self {
            Self::X86_64 => Machine::X86_64,
            Self::Arm64 => Machine::Arm64,
        }
    }
}
