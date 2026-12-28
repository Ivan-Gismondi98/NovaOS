//! Servizio dei pacchetti: unico programma che può modificare le applicazioni installate.
//!
//! Chi usa un canale ha solo i diritti del suo ruolo, descritti in `nova_package_protocol`. Ogni modifica
//! richiede l'autorizzazione di un amministratore, che il servizio controlla con quello di identità.

#![no_std]
#![no_main]

extern crate alloc;

mod files;
mod packages;

use core::arch::naked_asm;

use nova_package_protocol::{PROTOCOL, Refusal, Reply as Answer, Request as Question};
use nova_rt::heap::Heap;
use nova_service::{MAX_MESSAGE, Manager, Reply, Request, Resources, Service};
use packages::{Client, PackageService, Problem};

#[global_allocator]
static HEAP: Heap = Heap::new();

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
}

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_service::run::<PackageService>(manager)
}

impl Service for PackageService {
    const PROTOCOL: u32 = PROTOCOL;
    const HAS_RESOURCES: bool = true;
    type Client = Client;
    type Error = Problem;

    fn start(_: &mut Manager, [folder, updates, ..]: Resources) -> Result<Self, Problem> {
        Self::open(
            folder.ok_or(Problem::Folder)?,
            updates.ok_or(Problem::Folder)?,
        )
    }

    fn connect(&mut self, name: &str) -> Option<Client> {
        name.is_empty().then_some(Client::System)
    }

    fn handle(
        &mut self,
        manager: &mut Manager,
        client: &mut Client,
        mut request: Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply<Client>, Problem> {
        self.release_abandoned()?;
        let question = Question::decode(request.kind, &buffer[..request.length]);
        let answer = match question {
            Some(question) => self.answer(manager, client, question, request.handles[0].take())?,
            None => Err(Refusal::Request),
        };
        let mut reply = Reply::new(0);
        let answer = answer.unwrap_or_else(Answer::Refused);
        if let Answer::Shared = answer {
            reply.share = self.new_client.take();
        } else if let Answer::Memory = answer {
            reply.handles[0] = self.new_memory.take();
        }
        // Un nome installato rispetta i limiti, quindi la risposta trova sempre posto.
        (reply.kind, reply.length) = answer.encode(buffer).unwrap_or_default();
        Ok(reply)
    }

    fn disconnect(&mut self, client: Client) {
        self.leave(&client);
    }

    fn update(&mut self, _: &mut Manager) -> Result<(), Problem> {
        self.release_abandoned()
    }
}
