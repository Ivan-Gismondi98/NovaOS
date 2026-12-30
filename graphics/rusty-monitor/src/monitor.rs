//! Stato della finestra.

use std::cmp::Reverse;
use std::collections::VecDeque;
use std::time::Duration;

use nova_advisor::{About, Advice, Resources};
use nova_ui::core::{Action, Layer, WidgetId};
use nova_ui::theme::ResolvedTheme;
use nova_ui::{Application, fold};

use crate::chart::SAMPLES;
use crate::reading::{Computer, Owner, Reading, Row, Summary};
use crate::view::{ADVICE, CANCEL, CONFIRM, LIST, ORDER, ROW, SHOW, STOP};

pub const TITLE: &str = "RustyMonitor";
/// Dimensioni iniziali e minime della finestra, in punti.
pub const SIZE: (u32, u32) = (760, 600);
pub const MINIMUM: (u32, u32) = (480, 400);

/// Tra una misura e l'altra.
const INTERVAL: Duration = Duration::from_secs(2);
/// Identificativo di questo programma, che si chiude come ogni finestra.
const OWN_NAME: &str = "rustymonitor";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Order {
    Name,
    Processor,
    Memory,
}

impl Order {
    pub(crate) const ALL: [(Self, &'static str); 3] = [
        (Self::Name, "Nome"),
        (Self::Processor, "Processore"),
        (Self::Memory, "Memoria"),
    ];
}

pub struct Monitor {
    computer: Box<dyn Computer>,
    last: Reading,
    pub(crate) summary: Summary,
    /// Dalla misura più vecchia.
    pub(crate) processor: VecDeque<f32>,
    pub(crate) memory: VecDeque<f32>,
    history: Resources,
    pub(crate) advice: Vec<Advice>,
    /// I consigli si vedono al posto dell'elenco.
    pub(crate) is_advising: bool,
    pub(crate) order: Order,
    pub(crate) selected: Option<Owner>,
    /// Applicazione che l'utente potrebbe voler fermare.
    pub(crate) question: Option<(u32, String)>,
    pub(crate) message: Option<String>,
    pub(crate) scroll: f32,
}

impl Monitor {
    #[must_use]
    pub fn new(mut computer: Box<dyn Computer>) -> Self {
        let last = computer.read();
        let mut monitor = Self {
            computer,
            summary: Summary::new(None, &last),
            last,
            processor: VecDeque::new(),
            memory: VecDeque::new(),
            history: Resources::default(),
            advice: Vec::new(),
            is_advising: false,
            order: Order::Name,
            selected: None,
            question: None,
            message: None,
            scroll: 0.0,
        };
        monitor.remember();
        monitor.sort();
        monitor
    }

    /// Quanto manca alla prossima misura.
    fn rest(&self) -> Duration {
        INTERVAL.saturating_sub(self.computer.time().saturating_sub(self.last.time))
    }

    fn read(&mut self) {
        let now = self.computer.read();
        self.summary = Summary::new(Some(&self.last), &now);
        self.last = now;
        self.remember();
        self.sort();
        if self.selected_row().is_none() {
            self.selected = None;
        }
        // Se nel frattempo è finita non c'è più nulla da chiedere.
        let programs = &self.last.programs;
        self.question
            .take_if(|(id, _)| programs.iter().all(|program| program.id != *id));
    }

    fn remember(&mut self) {
        self.history.add(self.summary.sample(self.last.time));
        self.advice = self.history.advice();
        let memory = self.summary.memory;
        let memory = memory.map(|(used, total)| used as f32 / total.max(1) as f32);
        for (list, value) in [
            (&mut self.processor, self.summary.processor),
            (&mut self.memory, memory),
        ] {
            list.extend(value);
            if list.len() > SAMPLES {
                list.pop_front();
            }
        }
    }

    fn sort(&mut self) {
        let rows = &mut self.summary.rows;
        rows.sort_by_cached_key(|row| fold(&row.title));
        match self.order {
            Order::Name => {}
            Order::Processor => {
                let share = |row: &Row| row.processor.unwrap_or_default();
                rows.sort_by(|first, second| share(second).total_cmp(&share(first)));
            }
            Order::Memory => rows.sort_by_key(|row| Reverse(row.memory)),
        }
    }

    pub(crate) fn selected_row(&self) -> Option<&Row> {
        let mut rows = self.summary.rows.iter();
        rows.find(|row| Some(row.owner) == self.selected)
    }

    /// L'applicazione scelta, se da qui si può fermare.
    pub(crate) fn stoppable(&self) -> Option<(u32, &str)> {
        let row = self.selected_row()?;
        match row.owner {
            Owner::Application(id) if row.name != OWN_NAME => Some((id, &row.title)),
            _ => None,
        }
    }

    fn stop(&mut self) {
        let Some((id, title)) = self.question.take() else {
            return;
        };
        self.message = Some(match self.computer.stop(id) {
            Ok(()) => format!("«{title}» è stata fermata."),
            Err(reason) => reason,
        });
    }

    /// Torna all'elenco, con l'applicazione di cui parla un consiglio.
    fn show_subject(&mut self, index: usize) {
        if let Some(About::Application(id)) = self.advice.get(index).map(|advice| advice.about) {
            self.selected = Some(Owner::Application(id));
            self.message = None;
            self.is_advising = false;
            self.scroll = 0.0;
        }
    }

    fn activate(&mut self, id: WidgetId) {
        if let Some(index) = (0..self.advice.len()).find(|index| id == SHOW.item(*index as u32)) {
            return self.show_subject(index);
        }
        let count = self.summary.rows.len();
        if let Some(row) = (0..count).find(|index| id == ROW.item(*index as u32)) {
            self.selected = Some(self.summary.rows[row].owner);
            self.message = None;
        } else if let Some((_, (order, _))) = (0..)
            .zip(Order::ALL)
            .find(|(index, _)| id == ORDER.item(*index))
        {
            self.order = order;
            self.sort();
        } else {
            match id {
                ADVICE => {
                    self.is_advising = !self.is_advising;
                    self.scroll = 0.0;
                }
                STOP => {
                    let chosen = self.stoppable();
                    self.question = chosen.map(|(id, title)| (id, title.to_owned()));
                }
                CONFIRM => self.stop(),
                CANCEL => self.question = None,
                _ => {}
            }
        }
    }
}

impl Application for Monitor {
    fn layers(&self, theme: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        self.show(theme, width, height)
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Activate(id) => self.activate(id),
            Action::Scroll(LIST, offset) => self.scroll = offset,
            Action::Dismiss(_) => self.question = None,
            _ => {}
        }
    }

    fn pause(&self) -> Option<Duration> {
        Some(self.rest())
    }

    fn work(&mut self) -> bool {
        // Anche un'immagine appena mostrata risveglia la finestra: misurare allora non finirebbe mai.
        if !self.rest().is_zero() {
            return false;
        }
        self.read();
        true
    }
}
