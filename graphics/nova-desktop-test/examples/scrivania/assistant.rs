//! Ciò che NOVA Assistant chiede, come farebbe il gestore delle applicazioni.

use std::rc::Rc;

use nova_app_protocol::{FilesPage, Opening};
use nova_assistant::{Command, Computer, Known};
use nova_intelligence_protocol::{Client, Reply, Request};

use crate::services::Services;
use crate::session::{FILES, SETTINGS};
use crate::shell::Wanted;

pub(crate) struct Helper {
    pub(crate) services: Services,
    pub(crate) wanted: Wanted,
}

impl Computer for Helper {
    fn applications(&mut self) -> Vec<Known> {
        let known = |name: &str, title: &str| Known {
            name: name.into(),
            title: title.into(),
            description: String::new(),
        };
        vec![
            known(SETTINGS, rusty_settings::TITLE),
            known(FILES, rusty_files::TITLE),
        ]
    }

    fn perform(&mut self, command: &Command) -> Result<(), String> {
        let search;
        let (name, page) = match command {
            Command::Open(known) => (&*known.name, None),
            Command::Settings(page) => (SETTINGS, Some(page.name())),
            Command::Find(text) => {
                search = FilesPage::Search(text).to_string();
                (FILES, Some(&*search))
            }
            Command::Tidy(order, folder) => {
                search = FilesPage::Tidy(*order, folder).to_string();
                (FILES, Some(&*search))
            }
        };
        let opening = Opening { name, page };
        Rc::clone(&self.wanted)
            .borrow_mut()
            .push(opening.to_string());
        Ok(())
    }

    fn intelligence(&mut self, request: &Request) -> Option<Reply> {
        self.services.ask_model(2, Client::Assistant, request)
    }
}
