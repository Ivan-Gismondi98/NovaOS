//! Stato di Secure Boot, letto dalle variabili del firmware e lasciato al kernel in una tabella di configurazione.
//!
//! Dopo l'avvio per leggerle servirebbe eseguire codice del firmware nel kernel, che su alcuni computer non funziona. Le
//! regole sono in `nova-boot-protocol`.

use nova_boot_protocol::secure_boot::{LENGTH, TABLE, Variable, encode, judge};
use uefi::boot::{self, MemoryType};
use uefi::runtime::{self, VariableAttributes, VariableVendor};
use uefi::{CStr16, Guid, Status, cstr16, println};

static KIND: Guid = Guid::from_bytes(TABLE);

/// Se non ci riesce lo stato resta sconosciuto, e l'avvio prosegue.
pub(crate) fn report() {
    let (mut one, mut other) = ([0; 1], [0; 1]);
    let secure_boot = read(cstr16!("SecureBoot"), &mut one);
    let setup_mode = read(cstr16!("SetupMode"), &mut other);
    if let Err(error) = install(encode(judge(secure_boot, setup_mode))) {
        println!("NOVA OS: stato di Secure Boot non lasciato al sistema ({error})");
    }
}

fn read<'a>(name: &CStr16, buffer: &'a mut [u8]) -> Variable<'a> {
    match runtime::get_variable(name, &VariableVendor::GLOBAL_VARIABLE, buffer) {
        Ok((data, attributes)) => Variable::Found {
            data,
            is_stored: attributes.contains(VariableAttributes::NON_VOLATILE),
        },
        Err(error) if error.status() == Status::NOT_FOUND => Variable::Missing,
        Err(_) => Variable::Unreadable,
    }
}

fn install(data: [u8; LENGTH]) -> uefi::Result {
    let place = boot::allocate_pool(MemoryType::RUNTIME_SERVICES_DATA, LENGTH)?;
    // SAFETY: la memoria appena ottenuta contiene `LENGTH` byte, e nessun altro la usa.
    unsafe { place.cast::<[u8; LENGTH]>().write_unaligned(data) };
    // SAFETY: la memoria è del tipo richiesto, e da qui in poi nessuno la modifica né la libera.
    unsafe { boot::install_configuration_table(&KIND, place.as_ptr().cast()) }
}
