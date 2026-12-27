//! Avvio del programma iniziale, a cui il kernel consegna tutto ciò che ha trovato.
//!
//! Da qui in poi il kernel non decide più che cosa avviare: lo fa quel programma, che riceve i
//! dispositivi, i programmi caricati insieme al kernel e un limite di memoria per tutto il sistema.

use alloc::sync::Arc;

use nova_boot_protocol::BootInfo;
use nova_memory::Budget;
use nova_scheduler::Class;
use nova_supervision::system::{
    BOOT_PARTITION, DEVICE, MACHINE, MAX_OPTIONS, MODULE, OPTIONS, PROGRAM, PROTOCOL, START,
};

use crate::channel::{Endpoint, Message, SendError};
use crate::object::{Account, Capability, Object, Program};
use crate::process::{self, Launch, Process};
use crate::wait::wait_for;
use crate::{boot_data, device, memory};

/// Pagine dello stack del programma iniziale.
const STACK_PAGES: u32 = 64;

/// Avvia il programma iniziale, se il loader lo ha caricato.
pub(crate) fn start(info: &BootInfo<'_>) -> Option<Arc<Process>> {
    let mut modules = info.modules().ok()?;
    let module = modules.find(|module| module.name == MODULE)?;
    let program = match nova_elf::Program::parse(boot_data::read(info, module.range)) {
        Ok(program) => program,
        Err(error) => panic!("programma iniziale non valido: {error:?}"),
    };
    // Il resto rimane al kernel, che ne ha bisogno per servire i programmi.
    let pages = memory::free_frames() / 4 * 3;
    let Some([near, far]) = Account::new().charge().and_then(Endpoint::pair) else {
        panic!("canale del programma iniziale non creato");
    };
    let Some(charge) = Account::new().charge() else {
        panic!("programma iniziale senza posto");
    };
    let launch = Launch {
        arguments: [0; 2],
        capability: Some(capability(Object::Endpoint(far))),
        class: Class::Interactive,
        is_supervisor: true,
        limits: None,
        charge,
    };
    let image = match process::load(&program, STACK_PAGES, false, Budget::new(pages)) {
        Ok(image) => image,
        Err(error) => panic!("programma iniziale non caricato: {error:?}"),
    };
    let process = match process::launch(image, launch) {
        Ok(process) => process,
        Err(error) => panic!("programma iniziale non avviato: {error:?}"),
    };

    let options = info.command_line().unwrap_or_default();
    let options = Some(options).filter(|text| text.len() <= MAX_OPTIONS);
    // Se il programma si interrompe prima di ricevere tutto, chi ne attende la fine lo scopre.
    let _ = (|| {
        send(&near, OPTIONS, options.unwrap_or_default().as_bytes(), None)?;
        if let Some(partition) = info.boot_partition() {
            send(&near, BOOT_PARTITION, &partition, None)?;
        }
        let modules = info.modules().into_iter().flatten();
        for module in modules.filter(|module| module.name != MODULE) {
            let program = Program::from_boot(boot_data::read(info, module.range));
            let name = module.name.as_bytes();
            send(&near, PROGRAM, name, Some(Object::Program(program)))?;
        }
        for device in device::all() {
            send(&near, DEVICE, &[], Some(Object::Device(device)))?;
        }
        send(&near, MACHINE, &[], Some(Object::Machine))?;
        send(&near, START, &(pages as u64).to_le_bytes(), None)
    })();
    Some(process)
}

fn capability(object: Object) -> Capability {
    let rights = object.initial_rights();
    Capability::new(object, rights)
}

/// Invia un messaggio, attendendo se la coda è piena.
fn send(
    channel: &Endpoint,
    kind: u32,
    data: &[u8],
    object: Option<Object>,
) -> Result<(), SendError> {
    let room = wait_for(&[channel.waiters()], None, || match channel.has_room() {
        Ok(true) => Some(Ok(())),
        Ok(false) => None,
        Err(error) => Some(Err(error)),
    });
    // Senza scadenza l'attesa finisce solo con una risposta.
    room.unwrap_or(Err(SendError::Closed))?;
    let Some(mut message) = Message::new(0, PROTOCOL, kind, data.len()) else {
        panic!("memoria dei messaggi esaurita");
    };
    message.data_mut().copy_from_slice(data);
    message.capabilities.extend(object.map(capability));
    channel.send(message).map_err(|(error, _)| error)
}
