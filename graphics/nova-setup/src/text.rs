//! Ciò che un piano significa per chi lo legge.

use nova_boot_slots::STATE_PARTITION;
use nova_install_plan::{EFI_SYSTEM, Plan, Refusal, Role, SYSTEM_BOOT, Step};
use nova_partition::{Guid, LINUX_DATA, Partition, SECTOR};
use nova_ui::size;

use crate::setup::{Drive, Failure};

/// Tipi di partizione più comuni, da altri sistemi.
const OTHERS: [(Guid, &str); 6] = [
    (
        Guid::new(0xebd0_a0a2_b9e5_4433_87c0_68b6_b726_99c7),
        "dati di Windows, o in un formato comune",
    ),
    (
        Guid::new(0xe3c9_e316_0b5c_4db8_817d_f92d_f002_15ae),
        "riservata a Windows",
    ),
    (
        Guid::new(0xde94_bba4_06d1_4d40_a16a_bfd5_0179_d6ac),
        "ripristino di Windows",
    ),
    (
        Guid::new(0x0657_fd6d_a4ab_43c4_84e5_0933_c84b_4f4f),
        "memoria di scambio di Linux",
    ),
    (
        Guid::new(0x7c34_57ef_0000_11aa_aa11_0030_6543_ecac),
        "dati di macOS",
    ),
    (
        Guid::new(0x4846_5300_0000_11aa_aa11_0030_6543_ecac),
        "dati di macOS",
    ),
];

pub(crate) fn sectors(count: u64) -> String {
    size(count.saturating_mul(SECTOR as u64))
}

fn kind(partition: &Partition) -> &'static str {
    let other = OTHERS.iter().find(|(kind, _)| *kind == partition.kind);
    match partition.kind {
        EFI_SYSTEM => "avvio del computer",
        LINUX_DATA => "dati di Linux o di NOVA OS",
        STATE_PARTITION | SYSTEM_BOOT => "avvio di NOVA OS",
        _ => other.map_or("contenuto non riconosciuto", |(_, name)| name),
    }
}

/// Che cosa accade a ogni parte del disco.
#[derive(Debug, Default)]
pub(crate) struct Summary {
    pub(crate) erased: Vec<String>,
    pub(crate) kept: Vec<String>,
    pub(crate) created: Vec<String>,
}

pub(crate) fn summarize(plan: &Plan) -> Summary {
    let mut summary = Summary::default();
    let line = |number: usize, partition: &Partition| {
        let (kind, size) = (kind(partition), sectors(partition.sectors));
        format!("Partizione {number}: {kind}, {size}")
    };
    let (mut system, mut data) = (0, 0);
    for step in plan.steps() {
        match step {
            Step::Erase { number, partition } => summary.erased.push(line(number, &partition)),
            Step::EraseUnknown => summary
                .erased
                .push("Contenuto che NOVA OS non sa riconoscere, su tutto il disco".into()),
            Step::Keep { number, partition } => summary.kept.push(line(number, &partition)),
            Step::Create {
                role: Role::Data,
                partition,
            } => data += partition.sectors,
            Step::Create { partition, .. } => system += partition.sectors,
        }
    }
    summary.created = vec![
        format!("NOVA OS, in due versioni: {}", sectors(system)),
        format!("Documenti e applicazioni: {}", sectors(data)),
    ];
    summary
}

pub(crate) fn describe(drive: &Drive) -> String {
    let content = match &drive.whole {
        _ if drive.has_nova => "contiene già NOVA OS",
        Ok(plan) => match plan
            .steps()
            .iter()
            .filter(|step| step.is_destructive())
            .count()
        {
            0 => "vuoto",
            1 => "contiene dei dati",
            _ => "contiene più partizioni",
        },
        Err(Refusal::Space { needed, .. }) => {
            return format!("troppo piccolo: servono {}", sectors(*needed));
        }
        Err(_) => "non utilizzabile",
    };
    content.into()
}

/// Perché non si può installare accanto a ciò che c'è.
pub(crate) fn explain(refusal: Refusal) -> String {
    match refusal {
        Refusal::Space { needed, available } => format!(
            "Servono {} liberi e di seguito: ce ne sono {}",
            sectors(needed),
            sectors(available)
        ),
        Refusal::Table => "Sul disco non ci sono partizioni leggibili".into(),
        Refusal::Partitions => "Il disco ha già troppe partizioni".into(),
        Refusal::Firmware => {
            "Questo computer non ha il firmware UEFI: NOVA OS ha bisogno di tutto il disco".into()
        }
        Refusal::Identifiers => "In questo momento non è possibile".into(),
    }
}

pub(crate) fn failed(failure: Failure) -> (&'static str, &'static str) {
    match failure {
        Failure::Medium => (
            "Il supporto non è utilizzabile",
            "Non contiene NOVA OS, oppure è danneggiato. Nessun disco è cambiato. Crea di nuovo il supporto e riavvia il computer.",
        ),
        Failure::Changed => (
            "Il disco è cambiato",
            "Il suo contenuto non è più quello che hai visto nel riepilogo, quindi non ho scritto nulla. Controlla di nuovo i dischi.",
        ),
        Failure::Refused => (
            "Non posso installare su questo disco",
            "Il disco non è cambiato. Puoi sceglierne un altro.",
        ),
        Failure::Interrupted => (
            "L'installazione non è finita",
            "Il disco o il supporto non funziona come dovrebbe. NOVA OS da qui non si avvia: puoi riprovare, anche con un altro disco.",
        ),
    }
}
