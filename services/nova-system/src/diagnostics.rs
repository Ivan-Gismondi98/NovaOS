//! Resoconto sullo stato del computer, riscritto a ogni avvio.

use alloc::string::{String, ToString};

use nova_audit_log::date::Date;
use nova_diagnostics::{FILE, FOLDER, REPORTED_FAILURE, Report};
use nova_program::files::{Access, Folder};

use crate::slots::Slots;
use crate::{Base, Problem, Services};

const TRANSFER: usize = 16 << 10;

/// Salva il resoconto. Se non ci riesce il sistema funziona comunque.
pub(crate) fn save(base: &Base, services: &mut Services, memory: u64) {
    let slots = base.slots.as_ref();
    let report = Report {
        version: slots.map(|slots| (slots.system().version, slots.is_trial())),
        started: Date(nova_rt::date()).to_string(),
        processor: processor(),
        memory,
        devices: base.devices.report(),
        services: core::mem::take(&mut services.report),
    };
    if let Err(problem) = write(base, &report) {
        log!("Diagnostica non salvata: {problem:?}");
    }
}

fn write(base: &Base, report: &Report) -> Result<(), Problem> {
    let channel = base.volumes.open(Access::ALL, FOLDER)?;
    let content = report.to_string();
    let mut folder = Folder::new(channel, TRANSFER)?;
    folder.replace(FILE.as_bytes(), b"nuovo", content.as_bytes())?;
    Ok(())
}

/// Vero se una nuova versione del sistema è fallita e nessun avvio lo ha ancora segnalato. Da ora risulta
/// segnalato. Se non si può ricordare la risposta è falso, altrimenti si ripeterebbe a ogni avvio.
pub(crate) fn take_update_failure(base: &Base) -> bool {
    let failure = base.slots.as_ref().and_then(Slots::failure);
    failure.is_some_and(|failure| match remember(base, failure) {
        Ok(is_new) => is_new,
        Err(problem) => {
            log!("Aggiornamento fallito non segnalato: {problem:?}");
            false
        }
    })
}

/// Vero se `failure` non è quello già scritto.
fn remember(base: &Base, failure: u64) -> Result<bool, Problem> {
    let path = REPORTED_FAILURE.as_bytes();
    let content = failure.to_string();
    let mut folder = Folder::new(base.volumes.open(Access::ALL, FOLDER)?, TRANSFER)?;
    let mut known = [0; 20];
    // Un file più lungo di un numero è danneggiato, e si riscrive.
    if let Ok(Some(length)) = folder.read_whole(path, &mut known)
        && known[..length] == *content.as_bytes()
    {
        return Ok(false);
    }
    folder.replace(path, b"nuovo", content.as_bytes())?;
    Ok(true)
}

/// Nome commerciale del processore. Su ARM64 un programma non può leggerlo.
#[cfg(not(target_arch = "x86_64"))]
fn processor() -> String {
    "sconosciuto".into()
}

/// Nome commerciale del processore.
#[cfg(target_arch = "x86_64")]
fn processor() -> String {
    use core::arch::x86_64::__cpuid;

    const FIRST: u32 = 0x8000_0002;
    const LAST: u32 = 0x8000_0004;
    if __cpuid(0x8000_0000).eax < LAST {
        return "sconosciuto".into();
    }
    let mut name = [0; 48];
    let words = (FIRST..=LAST).flat_map(|leaf| {
        let part = __cpuid(leaf);
        [part.eax, part.ebx, part.ecx, part.edx]
    });
    for (target, word) in name.as_chunks_mut().0.iter_mut().zip(words) {
        *target = word.to_le_bytes();
    }
    String::from_utf8_lossy(&name).into_owned()
}
