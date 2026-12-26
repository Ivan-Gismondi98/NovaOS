//! Servizio delle preferenze: l'unico programma che scrive i file con le scelte degli utenti.
//!
//! Una sessione vede e cambia solo le preferenze del suo utente. A ogni cambiamento il servizio segnala un avviso
//! a chi avvia il sistema, che porta il nuovo aspetto al servizio grafico.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod files;
mod settings;

use nova_preferences::MAX_TEXT;
use nova_preferences::protocol::{PROTOCOL, Refusal, Reply as Answer, Request as Question};
use nova_service::{MAX_MESSAGE, Manager, Reply, Request, Resources, Service};
use settings::Attachment;

pub use settings::{Client, Problem, Settings};

impl Service for Settings {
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
        let result = match Question::decode(request.kind, &buffer[..request.length]) {
            Some(question) => self.answer(manager, *client, question)?,
            None => Err(Refusal::Request),
        };
        let (answer, attachment) = match &result {
            Ok((text, attachment)) => {
                let answer = match (text, attachment) {
                    (Some(text), _) => Answer::Text(text),
                    (None, Attachment::Nothing) => Answer::Done,
                    (None, _) => Answer::Shared,
                };
                (answer, attachment)
            }
            Err(refusal) => (Answer::Refused(*refusal), &Attachment::Nothing),
        };
        let mut data = [0; MAX_TEXT];
        // Il testo delle preferenze rispetta sempre il limite.
        let (kind, data) = answer.encode(&mut data).unwrap_or_default();
        buffer[..data.len()].copy_from_slice(data);
        let mut reply = Reply {
            length: data.len(),
            ..Reply::new(kind)
        };
        match attachment {
            Attachment::Nothing => {}
            Attachment::Client(client) => reply.share = Some(*client),
            Attachment::Event => reply.handles[0] = Some(self.watch()?),
        }
        Ok(reply)
    }
}
