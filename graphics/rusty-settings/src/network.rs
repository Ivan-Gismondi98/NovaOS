//! Pagina della rete: indirizzi, fiducia nella rete in uso e applicazioni bloccate.

use std::time::{Duration, Instant};

use nova_net_protocol::Status;
use nova_permissions::firewall::{Direction, Firewall, Place, Router, Rule, Subject, Transport};
use nova_permissions::{Profile, Resource};
use nova_ui::core::{Action, ButtonStyle, Length, Node, TextRole, WidgetId};
use nova_ui::theme::{ResolvedTheme, base};

use crate::account::Refusal;
use crate::pages::{arrange, caption, fact, group, heading};
use crate::{Page, Settings};

const PLACE: WidgetId = WidgetId::new("fiducia-rete");
const BLOCK: WidgetId = WidgetId::new("blocca-rete");
const REMOVE: WidgetId = WidgetId::new("togli-blocco");
const PLACES: [(Place, &str); 2] = [(Place::Public, "Pubblica"), (Place::Private, "Privata")];
/// Ogni quanto si rileggono gli indirizzi mentre la pagina è aperta.
const REFRESH: Duration = Duration::from_secs(2);

/// Ciò che si sa della rete.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Connection {
    /// Assente se manca la scheda, o se il suo servizio non risponde.
    pub status: Option<Status>,
    /// Assente se il servizio dei permessi non risponde.
    pub firewall: Option<Firewall>,
}

/// Modifica del firewall, che spetta a un amministratore.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FirewallChange {
    SetPlace(Router, Place),
    /// Vale anche dopo il prossimo avvio.
    Add(Rule),
    Remove(Rule),
}

#[derive(Debug, Default)]
pub(crate) struct Network {
    connection: Connection,
    read_at: Option<Instant>,
}

impl Connection {
    fn router(&self) -> Option<Router> {
        self.status?.router_card.map(Router)
    }
}

/// Impedisce a un'applicazione di collegarsi, in qualsiasi rete.
fn block(name: &str) -> Rule {
    Rule {
        application: Some(Subject {
            // Le applicazioni installate hanno sempre questo.
            profile: Profile::Standard,
            name: name.into(),
        }),
        direction: Direction::Outgoing,
        place: None,
        transport: None,
        remote: None,
        ports: None,
    }
}

/// Che cosa blocca una regola, con parole comuni.
fn describe(rule: &Rule, is_permanent: bool) -> String {
    let mut text = String::from(match rule.direction {
        Direction::Outgoing => "Non può collegarsi",
        Direction::Incoming => "Non può essere raggiunta",
    });
    text += match rule.place {
        Some(Place::Public) => " nelle reti pubbliche",
        Some(Place::Private) => " nelle reti private",
        None => "",
    };
    if let Some(remote) = rule.remote {
        text += &format!(", indirizzi {remote}");
    }
    text += &match rule.ports {
        Some((first, last)) if first == last => format!(", porta {first}"),
        Some((first, last)) => format!(", porte da {first} a {last}"),
        None => String::new(),
    };
    text += match rule.transport {
        Some(Transport::Tcp) => ", solo TCP",
        Some(Transport::Udp) => ", solo UDP",
        None => "",
    };
    text += if is_permanent {
        "."
    } else {
        ". Fino al prossimo avvio."
    };
    text
}

fn link(status: Option<&Status>) -> Vec<Node> {
    let Some(status) = status else {
        return vec![caption(
            "Non c'è una scheda di rete utilizzabile, o il suo servizio non risponde.",
        )];
    };
    let has_address = status.address.is_some() || status.addresses_v6[0].is_some();
    let state = match (status.is_connected, has_address) {
        (false, _) => "Cavo scollegato",
        (true, false) => "In attesa di un indirizzo",
        (true, true) => "Collegata",
    };
    let mut nodes = vec![fact("Stato", state)];
    if let Some((address, prefix)) = status.address {
        nodes.push(fact("Indirizzo", &format!("{address}/{prefix}")));
    }
    let addresses = status.addresses_v6.iter().flatten();
    nodes.extend(addresses.map(|address| fact("Indirizzo IPv6", &address.to_string())));
    if let Some(router) = status.router {
        nodes.push(fact("Router", &router.to_string()));
    }
    let servers = status.name_servers.iter().flatten();
    nodes.extend(servers.map(|server| fact("Server dei nomi", &server.to_string())));
    nodes
}

impl Settings {
    pub(crate) fn open_network(&mut self) {
        self.read_network();
        // Serve a sapere se è un amministratore, e toglie le password scritte altrove.
        self.open_account();
    }

    fn read_network(&mut self) -> bool {
        let connection = self.services.network();
        let is_new = connection != self.network.connection;
        self.network.connection = connection;
        self.network.read_at = Some(Instant::now());
        is_new
    }

    /// Applicazioni che chiedono la rete.
    fn connected_applications(&self) -> impl Iterator<Item = (u32, &crate::Entry)> {
        let uses_network = |entry: &crate::Entry| {
            let mut permissions = entry.permissions.iter();
            permissions.any(|permission| permission.resource == Resource::Network)
        };
        let entries = (0..).zip(&self.applications);
        entries.filter(move |(_, entry)| uses_network(entry))
    }

    /// Regole che non hanno già un interruttore.
    fn other_rules(&self) -> Vec<(&Rule, bool)> {
        let firewall = self.network.connection.firewall.iter();
        let rules = firewall.flat_map(Firewall::rules);
        let mut names = Vec::new();
        names.extend(
            self.connected_applications()
                .map(|(_, entry)| block(&entry.name)),
        );
        rules
            .map(|(rule, is_permanent)| (rule, *is_permanent))
            .filter(|(rule, is_permanent)| !is_permanent || !names.contains(rule))
            .collect()
    }

    pub(crate) fn show_network(&self, theme: &ResolvedTheme, width: f32) -> Vec<Node> {
        let connection = &self.network.connection;
        let mut nodes = vec![group(link(connection.status.as_ref()))];
        let Some(firewall) = &connection.firewall else {
            nodes.push(caption(
                "Il servizio che protegge la rete non risponde. Esci e accedi di nuovo per ricollegarlo.",
            ));
            return nodes;
        };
        nodes.extend(self.show_unlock(theme, "cambiare queste scelte"));
        let is_locked = !self.account.is_unlocked;
        let router = connection.router();
        let current = firewall.place(router);
        let places = (0..).zip(PLACES).map(|(index, (place, name))| {
            Node::radio(PLACE.item(index), name, place == current)
                .disabled(is_locked || router.is_none())
        });
        nodes.push(group([
            heading("Questa rete"),
            arrange(places.collect(), theme, width),
            caption(if router.is_none() {
                "Finché non si riconosce il router, la rete resta pubblica."
            } else if current == Place::Public {
                "Gli altri computer non possono raggiungere le tue applicazioni. Scegli Privata solo a casa o dove \
                 conosci chi è collegato."
            } else {
                "Gli altri computer possono raggiungere le applicazioni a cui lo hai permesso."
            }),
        ]));
        let mut blocks = vec![
            heading("Applicazioni bloccate"),
            caption("Una bloccata non usa la rete, qualunque utente la apra."),
        ];
        let rules = firewall.rules();
        blocks.extend(self.connected_applications().map(|(index, entry)| {
            let is_blocked = rules.contains(&(block(&entry.name), true));
            let label = format!("Blocca {}", entry.title);
            Node::switch(BLOCK.item(index), label, is_blocked).disabled(is_locked)
        }));
        if self.connected_applications().next().is_none() {
            blocks.push(caption("Nessuna applicazione installata chiede la rete."));
        }
        nodes.push(group(blocks));
        let others = self.other_rules();
        if !others.is_empty() {
            let mut list = vec![heading("Altri blocchi")];
            for (index, (rule, is_permanent)) in (0..).zip(others) {
                let name = self.rule_name(rule);
                list.push(
                    Node::row([
                        Node::column([
                            Node::paragraph(name.as_str(), TextRole::Body),
                            Node::paragraph(describe(rule, is_permanent), TextRole::Caption)
                                .secondary(),
                        ])
                        .width(Length::Fill),
                        Node::button(REMOVE.item(index), "Togli", ButtonStyle::Secondary)
                            .disabled(is_locked),
                    ])
                    .gap(base::SPACE_3),
                );
            }
            nodes.push(group(list));
        }
        nodes
    }

    fn rule_name(&self, rule: &Rule) -> String {
        let Some(subject) = &rule.application else {
            return "Tutto il computer".into();
        };
        let mut entries = self.applications.iter();
        let entry = entries.find(|entry| entry.name == subject.name);
        entry.map_or_else(|| subject.name.clone(), |entry| entry.title.clone())
    }

    /// Falso se l'azione non riguarda questa pagina.
    pub(crate) fn act_on_network(&mut self, action: &Action) -> bool {
        if self.page != Page::Network {
            return false;
        }
        match *action {
            Action::Activate(id) => {
                let Some(change) = self.firewall_change(id) else {
                    return false;
                };
                self.change_firewall(&change);
            }
            _ => return false,
        }
        true
    }

    fn firewall_change(&self, id: WidgetId) -> Option<FirewallChange> {
        let connection = &self.network.connection;
        for (index, (place, _)) in (0..).zip(PLACES) {
            if id == PLACE.item(index) {
                return Some(FirewallChange::SetPlace(connection.router()?, place));
            }
        }
        let mut entries = self.connected_applications();
        if let Some((_, entry)) = entries.find(|(index, _)| id == BLOCK.item(*index)) {
            let rule = block(&entry.name);
            let mut rules = connection.firewall.iter().flat_map(Firewall::rules);
            let is_blocked = rules.any(|known| *known == (rule.clone(), true));
            return Some(if is_blocked {
                FirewallChange::Remove(rule)
            } else {
                FirewallChange::Add(rule)
            });
        }
        let mut others = (0..).zip(self.other_rules());
        let (_, (rule, _)) = others.find(|(index, _)| id == REMOVE.item(*index))?;
        Some(FirewallChange::Remove(rule.clone()))
    }

    fn change_firewall(&mut self, change: &FirewallChange) {
        self.problem = None;
        match self.services.change_firewall(change) {
            Ok(()) => {}
            Err(Refusal::Expired) => self.lock_again(),
            Err(Refusal::Limit) => {
                self.problem = Some("Le reti e i blocchi salvati sono già al massimo.".into());
            }
            Err(_) => self.problem = Some("La modifica non è riuscita. Riprova.".into()),
        }
        // Lo stato vero è quello del servizio.
        self.read_network();
    }

    /// Quanto manca alla prossima lettura, se la pagina è aperta.
    pub(crate) fn network_pause(&self) -> Option<Duration> {
        let read_at = self.network.read_at?;
        (self.page == Page::Network).then(|| REFRESH.saturating_sub(read_at.elapsed()))
    }

    pub(crate) fn work_on_network(&mut self) -> bool {
        self.network_pause().is_some_and(|pause| pause.is_zero()) && self.read_network()
    }
}
