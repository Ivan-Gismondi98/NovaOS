//! Servizio dei segreti: conserva credenziali e chiavi degli utenti.
//!
//! Non conosce le password. Il servizio di identità, dopo averne controllata una, gli invia la chiave
//! che ne deriva; alla fine dell'ultima sessione dell'utente tutto ciò che era aperto viene azzerato.

#![no_std]
#![no_main]

extern crate alloc;

mod files;
mod secrets;

use core::arch::naked_asm;

use nova_rt::heap::Heap;
use nova_secrets_protocol::{MAX_LENGTH, PROTOCOL, Refusal, Reply as Answer, Request as Question};
use nova_service::{MAX_MESSAGE, Manager, Reply, Request, Resources, Service};
use secrets::{Client, Problem, Secrets};
use zeroize::{Zeroize, Zeroizing};

#[global_allocator]
static HEAP: Heap = Heap::new();

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
}

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_service::run::<Secrets>(manager)
}

impl Service for Secrets {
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
            "identita" => Some(Client::Identity),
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
        let mut data = Zeroizing::new([0; MAX_LENGTH]);
        let question = Question::decode(request.kind, &buffer[..request.length]);
        let (kind, length, share) = {
            let result = match question {
                Some(question) => self.answer(manager, client, question)?,
                None => Err(Refusal::Request),
            };
            let (answer, share) = result.unwrap_or_else(|refusal| (Answer::Refused(refusal), None));
            // Ogni segreto conservato rispetta i limiti, quindi la risposta trova sempre posto.
            let (kind, length) = answer.encode(&mut data).unwrap_or_default();
            (kind, length, share)
        };
        buffer.zeroize();
        buffer[..length].copy_from_slice(&data[..length]);
        Ok(Reply {
            kind,
            length,
            share,
            handles: Default::default(),
        })
    }

    fn update(&mut self, _: &mut Manager) -> Result<(), Problem> {
        self.close_unused();
        Ok(())
    }
}
