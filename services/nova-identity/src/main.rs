//! Servizio di identità: unico programma che conosce utenti, gruppi e password.
//!
//! Chi usa un canale ha solo i diritti del suo ruolo, descritti in `nova_identity_protocol`. Le
//! password non escono da qui e non finiscono in nessun registro.

#![no_std]
#![no_main]

extern crate alloc;

mod files;
mod identity;
mod preferences;
mod secrets;

use core::arch::naked_asm;

use identity::{Client, Identity, Problem};
use nova_identity_protocol::{PROTOCOL, Refusal, Reply as Answer, Request as Question};
use nova_rt::MAX_HANDLES;
use nova_rt::heap::Heap;
use nova_service::{MAX_MESSAGE, Manager, Reply, Request, Resources, Service};
use zeroize::Zeroize;

#[global_allocator]
static HEAP: Heap = Heap::new();

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
}

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_service::run::<Identity>(manager)
}

impl Service for Identity {
    const PROTOCOL: u32 = PROTOCOL;
    const HAS_RESOURCES: bool = true;
    type Client = Client;
    type Error = Problem;

    fn start(_: &mut Manager, [folder, ..]: Resources) -> Result<Self, Problem> {
        Self::open(folder.ok_or(Problem::Folder)?)
    }

    fn connect(&mut self, name: &str) -> Option<Client> {
        match name {
            "" => Some(Client::System),
            "pacchetti" | "aggiornamenti" => Some(Client::Packages),
            "permessi" => Some(Client::Permissions),
            "orologio" => Some(Client::Clock),
            "vpn" => Some(Client::Vpn),
            _ => None,
        }
    }

    fn handle(
        &mut self,
        manager: &mut Manager,
        client: &mut Client,
        request: Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply<Client>, Problem> {
        let mut handles = [const { None }; MAX_HANDLES];
        let (mut answer, mut share) =
            match Question::decode(request.kind, &buffer[..request.length]) {
                Some(Question::OpenLog) => match self.open_log(manager, client) {
                    Ok(log) => {
                        handles[0] = Some(log.0);
                        (Answer::Shared, None)
                    }
                    Err(refusal) => (Answer::Refused(refusal), None),
                },
                Some(question) => self.answer(manager, client, question)?,
                None => (Answer::Refused(Refusal::Request), None),
            };
        // Può contenere una password.
        buffer[..request.length].zeroize();
        let (kind, length) = loop {
            match answer.encode(buffer) {
                Some(encoded) => break encoded,
                // Non può accadere: ogni nome rispetta i limiti.
                None => (answer, share) = (Answer::Refused(Refusal::Request), None),
            }
        };
        Ok(Reply {
            kind,
            length,
            share,
            handles,
        })
    }
}
