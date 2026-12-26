//! Resoconto sullo stato del computer, riscritto a ogni avvio.

use alloc::string::{String, ToString};
use core::arch::x86_64::__cpuid;

use nova_audit_log::date::Date;
use nova_diagnostics::{FILE, FOLDER, Report};
use nova_program::files::{Access, Folder};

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
        devices: base.devices.report.clone(),
        services: core::mem::take(&mut services.report),
    };
    if let Err(problem) = write(base, &report) {
        let _ = nova_rt::log_format(format_args!("Diagnostica non salvata: {problem:?}"));
    }
}

fn write(base: &Base, report: &Report) -> Result<(), Problem> {
    let channel = base.volumes.open(Access::ALL, FOLDER)?;
    let content = report.to_string();
    let mut folder = Folder::new(channel, TRANSFER)?;
    folder.replace(FILE.as_bytes(), b"nuovo", content.as_bytes())?;
    Ok(())
}

/// Nome commerciale del processore.
fn processor() -> String {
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
