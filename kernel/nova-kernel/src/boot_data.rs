//! Riepilogo dei dati di avvio e lettura della memoria fisica.

use core::fmt::Debug;
use core::slice;

use nova_boot_protocol::{BootInfo, PhysRange, RegionKind, Rsdp};

pub(crate) fn print_summary(info: &BootInfo<'_>) {
    let memory = info.memory();
    println!(
        "Memoria: {} aree, {} KiB liberi",
        memory.iter().count(),
        memory.total(RegionKind::Usable) / 1024
    );
    println!(
        "Kernel: {} KiB, indirizzo fisico {:#x}",
        info.kernel().physical.length() / 1024,
        info.kernel().physical.start()
    );

    match info.date() {
        Some(date) => println!("Data di avvio: {} s dal 1970", date.as_secs()),
        None => println!("Data di avvio: ignota"),
    }

    // `tools/nova-dev` cerca queste righe.
    println!(
        "Secure Boot: {}",
        match info.secure_boot() {
            Some(true) => "attivo",
            Some(false) => "spento",
            None => "sconosciuto",
        }
    );

    match info.framebuffer() {
        Ok(Some(screen)) => println!("Framebuffer: {}x{}", screen.width, screen.height),
        Ok(None) => println!("Framebuffer: assente"),
        Err(error) => ignored("Framebuffer", error),
    }

    match info.rsdp() {
        Ok(Some(range)) => match Rsdp::parse(read(info, range)) {
            Ok(rsdp) => println!("ACPI: revisione {}", rsdp.revision),
            Err(error) => ignored("ACPI", error),
        },
        Ok(None) => println!("ACPI: assente"),
        Err(error) => ignored("ACPI", error),
    }

    match info.modules() {
        Ok(modules) => {
            let mut count = 0;
            for module in modules {
                println!("Modulo: {}, {} byte", module.name, module.range.length());
                count += 1;
            }
            println!("Moduli: {count}");
        }
        Err(error) => ignored("Moduli", error),
    }
}

/// Un dato facoltativo non valido non impedisce l'avvio.
fn ignored(name: &str, error: impl Debug) {
    println!("{name}: dati non validi, ignorati ({error:?})");
}

/// Memoria fisica letta tramite la mappa diretta. L'intervallo deve provenire da `info`: moduli e
/// tabelle del firmware stanno in aree mappate, che nessuno modifica.
pub(crate) fn read(info: &BootInfo<'_>, range: PhysRange) -> &'static [u8] {
    match try_read(info, range) {
        Some(bytes) => bytes,
        None => panic!("intervallo fisico non leggibile"),
    }
}

/// Come [`read`], per intervalli indicati dal firmware e non ancora controllati.
pub(crate) fn try_read(info: &BootInfo<'_>, range: PhysRange) -> Option<&'static [u8]> {
    let readable = info.memory().iter().any(|region| {
        matches!(
            region.kind,
            RegionKind::AcpiReclaimable
                | RegionKind::AcpiNvs
                | RegionKind::Firmware
                | RegionKind::KernelAndModules
        ) && region.range.contains(range)
    });
    if !readable {
        return None;
    }
    let address = (info.direct_map_offset() + range.start()) as usize;
    // SAFETY: l'intervallo sta in un'area che il loader e poi il kernel hanno mappato, come appena controllato, e la
    // validazione ha escluso il superamento dello spazio degli indirizzi. Il kernel non scrive in
    // quelle aree e le conserva finché è in esecuzione.
    Some(unsafe { slice::from_raw_parts(address as *const u8, range.length() as usize) })
}
