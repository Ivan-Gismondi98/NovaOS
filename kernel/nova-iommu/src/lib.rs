//! Strutture delle unità che limitano la memoria raggiungibile dai dispositivi (IOMMU): Intel VT-d, AMD-Vi e Arm SMMUv3.
//!
//! Qui stanno formati e tabelle, senza accesso all'hardware: registri e memoria sono del kernel. Ogni
//! dispositivo ha un dominio, cioè tabelle proprie. Ciò che non vi compare è vietato.

#![no_std]
#![forbid(unsafe_code)]

pub mod amd;
mod domain;
pub mod intel;
pub mod smmu;

pub use domain::{Domain, Format, Full, Tables};

const ADDRESS: u64 = 0x000f_ffff_ffff_f000;

/// Identifica un dispositivo nei messaggi sul bus: bus, dispositivo e funzione.
#[must_use]
pub fn source(bus: u8, device: u8, function: u8) -> u16 {
    u16::from(bus) << 8 | u16::from(device & 31) << 3 | u16::from(function & 7)
}

/// Accesso rifiutato dall'unità.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fault {
    pub source: u16,
    pub address: u64,
    /// Codice del motivo, definito dal produttore.
    pub reason: u8,
}
