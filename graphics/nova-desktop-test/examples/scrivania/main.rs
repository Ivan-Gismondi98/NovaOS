//! Usa su Linux la stessa scrivania, con le stesse regole delle finestre, e scrive le azioni e le immagini attese da uno
//! scenario: `scrivania -- <cartella> <scenario>`, per esempio `launcher` o `accesso`.

mod assistant;
mod browser;
mod cards;
#[path = "../../../nova-compositor/examples/comune/mod.rs"]
mod comune;
mod copies;
mod disks;
mod files;
mod linux;
mod login;
mod monitor;
mod security;
mod services;
mod session;
mod setup;
mod shell;
mod shot;
mod store;
mod terminal;
mod vault;

use std::fs;
use std::path::{Path, PathBuf};

use cards::Model;
use comune::Outcome;
use nova_desktop::{End, Part};
use nova_desktop_test::{DRAFT, FAULT, FAULTS};
use nova_display_protocol::Shortcut;
use nova_net_simulator::sites::{ANCIENT, CHECKED, FAKE, HOME as HOUSE, REVOKED};
use nova_net_simulator::tls::REFUSED;
use nova_preferences::Applications;
use nova_ui::core::Role;
use nova_window_manager::Fill;
use session::{
    APPLICATIONS, ASSISTANT, BROWSER, CLAUDE_CODE, CRAFTS, DISKS, FILES, GUEST, MONITOR, PHOTOS,
    SECURITY, SHOT, STORE, Session, TERMINAL, TOOLS, Target, VAULT, WINDOWS,
};

const TAB: (u16, &str) = (0x2b, "tab");
const ENTER: (u16, &str) = (0x28, "ret");
const COPY: (u16, &str) = (0x06, "c");
const PASTE: (u16, &str) = (0x19, "v");
const UP: (u16, &str) = (0x52, "up");
const DOWN: (u16, &str) = (0x51, "down");
const ESCAPE: (u16, &str) = (0x29, "esc");
const DELETE: (u16, &str) = (0x4c, "delete");
const HOME: (u16, &str) = (0x4a, "home");
const C: (u16, &str) = (0x06, "c");
const V: (u16, &str) = (0x19, "v");
const RIGHT: (u16, &str) = (0x4f, "right");
const LEFT: (u16, &str) = (0x50, "left");
const END: (u16, &str) = (0x4d, "end");
const F2: (u16, &str) = (0x3b, "f2");
const BACKSPACE: (u16, &str) = (0x2a, "backspace");
const Z: (u16, &str) = (0x1d, "z");

const F5: (u16, &str) = (0x3e, "f5");
const A: (u16, &str) = (0x04, "a");
const H: (u16, &str) = (0x0b, "h");
const L: (u16, &str) = (0x0f, "l");
const T: (u16, &str) = (0x17, "t");
const W: (u16, &str) = (0x1a, "w");
/// Sulla tastiera italiana.
const F: (u16, &str) = (0x09, "f");
const PLUS: (u16, &str) = (0x30, "bracket_right");
const ZERO: (u16, &str) = (0x27, "0");
const ONE: (u16, &str) = (0x1e, "1");

const COSMIC: &str = "aspetto = scuro\ntema-scuro = cosmic";
/// I pulsanti delle finestre stanno a destra del titolo.
const RIGHT_BUTTONS: &str = "aspetto = scuro\ntema-scuro = cosmic\npulsanti-finestre = destra";
/// Accesa, invece di lasciar decidere al computer: le immagini attese non dipendono dalla sua velocità.
const GLASS: &str = "aspetto = scuro\ntema-scuro = cosmic\ntrasparenza = accesa";
/// Come in `tools/nova-dev`, `volume.rs`.
const STILL: &str = "movimento = ridotto";
const DEEP_BLUE: &str = "aspetto = scuro\ntema-scuro = deep-blue\ntesto = 150%";

/// Il dock di lato, come non lo suggerisce il tema.
const SIDE: &str = "aspetto = scuro\ntema-scuro = deep-blue\ndock = lato\ntesto = 150%";

/// Mouse, tastiera e tocco, poi le interruzioni.
fn mario(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Bar, "Finestre")?;
    session.look("nessuna-finestra")?;
    session.key(ESCAPE)?;
    session.point_to(Part::Dock, "Appunti")?;
    session.look("dock-ingrandito")?;
    session.point_at(640, 400)?;
    session.look("dock-a-riposo")?;
    session.click(Part::Dock, "Appunti")?;
    session.look("appunti")?;
    session.touch(Part::Dock, "Ricette")?;
    session.look("ricette")?;

    session.call(Shortcut::Bar, "b")?;
    session.look("barra-con-la-tastiera")?;
    session.key(ENTER)?;
    session.look("finestre-con-la-tastiera")?;
    session.key(DOWN)?;
    session.key(ENTER)?;
    session.look("davanti")?;
    session.call(Shortcut::Dock, "t")?;
    // Prima che il dock abbia la tastiera, i tasti vanno ancora alla finestra.
    session.look("dock-raggiunto")?;
    session.key(DOWN)?;
    session.look("dock-con-la-tastiera")?;
    session.key(ESCAPE)?;
    // La tastiera torna alla finestra solo quando il dock la lascia.
    session.look("dock-lasciato")?;
    session.maximize()?;
    session.look("ingrandita")?;

    // Un clic nel campo, poi il titolo che interrompe la scrivania.
    session.click_at(300, 130)?;
    session.look("campo")?;
    session.write(FAULT)?;
    session.stop_shell()?;
    let delay = 250 << (FAULTS - 1);
    session.line(&format!("attendi riparte tra {delay} ms"));
    session.write("i")?;
    session.look("senza-scrivania")?;
    session.restart_shell()?;
    session.look("ripartita")?;
    session.click(Part::Dock, "Ricette")?;
    session.look("ancora-ricette")?;

    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Il dock laterale di Cosmic, e l'uscita con la sola tastiera.
fn anna(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "Ricette")?;
    session.look("aperta")?;
    session.maximize()?;
    session.look("ingrandita")?;
    session.call(Shortcut::Bar, "b")?;
    for _ in 0..5 {
        session.key(TAB)?;
    }
    session.key(ENTER)?;
    session.look("utente")?;
    // Dopo le Impostazioni, la modifica del dock, il blocco dello schermo e, se c'è, la sospensione.
    for _ in 0..3 + usize::from(session::has_suspension()) {
        session.key(TAB)?;
    }
    session.key(ENTER)
}

/// Testo grande in Deep Blue.
fn luca(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "Appunti")?;
    session.look("aperta")?;
    session.click(Part::Bar, "Finestre")?;
    session.look("finestre")?;
    // Premere fuori chiude il menu.
    session.click_at(1000, 600)?;
    session.look("menu-chiuso")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// La ricerca sopra a una finestra: un'impostazione, un comando, un'applicazione scelta con le frecce, poi l'uscita con
/// la sua conferma.
fn mario_finder(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "Appunti")?;
    // Fermo sul dock mostrerebbe le anteprime.
    session.point_at(100, 600)?;
    session.look("appunti")?;
    session.call(Shortcut::Search, "spc")?;
    session.look("ricerca")?;
    session.write("fuso")?;
    session.look("impostazione")?;
    session.key(ENTER)?;
    session.look("fuso-orario")?;
    session.click(Part::Bar, "Cerca")?;
    session.look("dalla-barra")?;
    session.write("disturb")?;
    session.look("comando")?;
    session.key(ENTER)?;
    session.look("non-disturbare")?;
    session.call(Shortcut::Search, "f")?;
    session.look("da-capo")?;
    session.write("ri")?;
    session.look("gruppi")?;
    session.key(DOWN)?;
    session.look("seconda")?;
    session.key(UP)?;
    session.look("di-nuovo-la-prima")?;
    session.key(ENTER)?;
    session.look("ricette")?;
    session.call(Shortcut::Search, "spc")?;
    session.look("ancora")?;
    session.write("esci")?;
    session.look("uscita")?;
    session.key(ENTER)?;
    session.look("conferma")?;
    session.click(Part::Menu, "Esci")
}

/// Senza risultati, chiusa con Esc e con la stessa scorciatoia. Il launcher ha la sua. Poi con il tocco.
fn anna_finder(session: &mut Session) -> Outcome {
    // Il puntatore resta dove lo ha lasciato mario, sopra a ciò che si toccherà.
    session.point_at(640, 600)?;
    session.look("vuota")?;
    session.call(Shortcut::Search, "spc")?;
    session.look("ricerca")?;
    session.write("zz")?;
    session.look("nessuna")?;
    session.key(ESCAPE)?;
    session.look("chiusa")?;
    session.call(Shortcut::Search, "spc")?;
    session.look("riaperta")?;
    session.call(Shortcut::Search, "spc")?;
    session.look("chiusa-di-nuovo")?;
    session.call(Shortcut::Launcher, "shift spc")?;
    session.look("launcher")?;
    session.key(ESCAPE)?;
    session.look("launcher-chiuso")?;
    session.touch(Part::Bar, "Cerca")?;
    session.look("toccata")?;
    session.write("uscita")?;
    session.look("uscita")?;
    session.touch(Part::Menu, "Esci")?;
    session.look("conferma")?;
    session.touch(Part::Menu, "Esci")
}

/// Con il testo grande i risultati scorrono, e le frecce portano in vista quello scelto. Due volte Invio non spegne.
fn luca_finder(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.press_shortcut("ctrl+alt+tasto:r", "ctrl alt r")?;
    session.look("ricerca")?;
    session.write("s")?;
    session.look("molti")?;
    session.key(UP)?;
    session.look("ultimo")?;
    session.key(ESCAPE)?;
    session.look("chiusa")?;
    session.call(Shortcut::Search, "spc")?;
    session.look("da-capo")?;
    session.write("spegni")?;
    session.look("spegni")?;
    session.key(ENTER)?;
    session.look("conferma")?;
    session.key(ENTER)?;
    session.look("annullato")?;
    session.call(Shortcut::Search, "spc")?;
    session.look("ancora")?;
    session.write("spegni")?;
    session.look("spegni-di-nuovo")?;
    session.key(ENTER)?;
    session.look("conferma-di-nuovo")?;
    session.click(Part::Menu, "Spegni")
}

/// Un file mostrato nella sua cartella, un'immagine aperta, e la ricerca che continua in RustyFiles.
fn mario_documents(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.call(Shortcut::Search, "spc")?;
    session.look("ricerca")?;
    session.write("orari")?;
    session.look("trovato")?;
    session.key(UP)?;
    session.look("scelto")?;
    session.key(ENTER)?;
    session.look("mostrato")?;
    session.click(Part::Bar, "Cerca")?;
    session.look("dalla-barra")?;
    session.write("fior")?;
    session.look("immagine")?;
    session.key(ENTER)?;
    session.look("fiordo")?;
    session.call(Shortcut::Search, "spc")?;
    session.look("ancora")?;
    session.write("a")?;
    session.look("molti")?;
    session.key(UP)?;
    session.look("mostra-tutti")?;
    session.key(ENTER)?;
    session.look("in-rustyfiles")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Con il tocco. Un'applicazione viene prima di una cartella con lo stesso nome, e ogni cartella ha la propria scheda.
fn anna_documents(session: &mut Session) -> Outcome {
    // Il puntatore resta dove lo ha lasciato mario, sopra a ciò che si aprirà.
    session.point_at(150, 700)?;
    session.look("vuota")?;
    session.touch(Part::Bar, "Cerca")?;
    session.look("ricerca")?;
    session.write("lis")?;
    session.look("cartella")?;
    session.touch(Part::Menu, "Lisbona")?;
    session.look("lisbona")?;
    session.call(Shortcut::Search, "spc")?;
    session.look("ancora")?;
    session.write("ricette")?;
    session.look("due-ricette")?;
    session.key(DOWN)?;
    session.look("cartella-scelta")?;
    session.key(ENTER)?;
    session.look("ricette")?;
    session.call(Shortcut::Search, "spc")?;
    session.look("da-capo")?;
    session.write("zz")?;
    session.look("nessuno")?;
    session.key(ESCAPE)?;
    session.look("chiusa")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Con il testo grande i documenti stanno in fondo a un elenco che scorre.
fn luca_documents(session: &mut Session) -> Outcome {
    // Il puntatore resta dove lo ha lasciato anna, sopra a ciò che si aprirà.
    session.point_at(150, 700)?;
    session.look("vuota")?;
    session.call(Shortcut::Search, "spc")?;
    session.look("ricerca")?;
    session.write("s")?;
    session.look("molti")?;
    session.key(UP)?;
    session.look("ultimo")?;
    session.key(UP)?;
    session.look("documento")?;
    session.write("pese")?;
    session.look("spese")?;
    session.key(ENTER)?;
    session.look("mostrato")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Applicazioni aggiunte al dock, ricerca, e un riavvio rimandato da chi non ha salvato.
fn mario_launcher(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Bar, "Applicazioni")?;
    session.look("launcher")?;
    session.click(Part::Menu, "Aggiungi Ricette al dock")?;
    session.look("preferita")?;
    session.click(Part::Menu, "Cerca")?;
    session.write("app")?;
    session.look("ricerca")?;
    session.key(ENTER)?;
    session.look("trovata")?;
    // Il campo del titolo.
    session.click_at(640, 352)?;
    session.look("campo")?;
    session.write(DRAFT)?;
    session.look("bozza")?;

    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Riavvia")?;
    session.wait_applications()?;
    session.look("ancora-aperta")?;
    session.click(Part::Menu, "Annulla")?;
    session.look("annullato")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente-di-nuovo")?;
    session.click(Part::Menu, "Riavvia")?;
    session.wait_applications()?;
    session.look("ancora-aperta-di-nuovo")?;
    session.click(Part::Menu, "Riavvia comunque")?;
    session.line("attendi Riavvio del computer");
    session.line("puntatore-al-centro");
    Ok(())
}

/// Dopo il riavvio il dock è come prima, e l'applicazione si chiude da sola all'uscita.
fn mario_again(session: &mut Session) -> Outcome {
    session.look("dopo-il-riavvio")?;
    session.click(Part::Dock, "Ricette")?;
    session.look("dal-dock")?;
    session.click(Part::Bar, "Applicazioni")?;
    session.look("recenti")?;
    session.click(Part::Menu, "Esci")
}

/// Il launcher con la sola tastiera e con il testo grande, poi lo spegnimento.
fn anna_launcher(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.call(Shortcut::Launcher, "shift spc")?;
    session.look("launcher")?;
    session.write("zz")?;
    session.look("nessuna")?;
    session.key(ESCAPE)?;
    session.look("chiuso")?;
    session.touch(Part::Bar, "Applicazioni")?;
    session.look("toccato")?;
    // Una singola impostazione, prima con le Impostazioni chiuse e poi aperte.
    session.write("fuso")?;
    session.look("impostazione")?;
    session.key(ENTER)?;
    session.look("fuso-orario")?;
    session.click(Part::Bar, "Applicazioni")?;
    session.look("launcher-di-nuovo")?;
    session.write("colore")?;
    session.look("altra-impostazione")?;
    session.click(Part::Menu, "Colore")?;
    session.look("aspetto")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Ogni pagina con il mouse: l'aspetto cambia subito, anche per la scrivania.
fn mario_settings(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Impostazioni")?;
    session.look("aspetto")?;
    // La scelta automatica si basa su una misura.
    session.line("attendi Trasparenza:");
    session.click_in(Role::Radio, "Scura")?;
    session.look("scura")?;
    session.click_in(Role::Radio, "NOVA Deep Blue")?;
    session.look("deep-blue")?;
    session.click_in(Role::Radio, "Verde")?;
    session.look("verde")?;

    session.click_in(Role::NavigationItem, "Scrivania")?;
    session.look("scrivania")?;
    session.click_in(Role::Radio, "A sinistra")?;
    session.look("dock-a-sinistra")?;
    session.rest_on("Impostazioni")?;
    session.look("dock-a-sinistra-anteprima")?;

    session.click_in(Role::NavigationItem, "Applicazioni e permessi")?;
    // Le anteprime si chiudono da sole.
    session.await_change()?;
    session.look("permessi")?;
    session.click_in(Role::Switch, "Usare la rete")?;
    session.look("rete-concessa")?;
    session.click_in(Role::Switch, "Ascoltare dal microfono")?;
    session.click_in(Role::Switch, "Ascoltare dal microfono")?;
    session.look("microfono-negato")?;

    // Il kernel scrive nel registro il profilo che riceve.
    session.click_in(Role::NavigationItem, "Schermi ed energia")?;
    session.look("schermi")?;
    for (name, image) in [
        ("Giochi", "giochi"),
        ("Creatività", "creativita"),
        ("Sviluppo", "sviluppo"),
    ] {
        session.click_in(Role::Radio, name)?;
        session.look(image)?;
    }
    session.click_in(Role::Radio, "Efficienza")?;
    session.look("efficienza")?;

    // Gestire gli altri utenti richiede di nuovo la password.
    session.click_in(Role::NavigationItem, "Account")?;
    // Può essere più in basso di ciò che si vede, come il pulsante che segue.
    session.reach(Role::TextField, "La tua password")?;
    session.look("altri-utenti")?;
    session.write(services::MARIO)?;
    session.key(ENTER)?;
    session.look("elenco-utenti")?;
    session.reach(Role::Button, "Crea un utente…")?;
    session.key(ENTER)?;
    session.look("nuovo-utente")?;
    session.click_in(Role::TextField, "Nome")?;
    session.write("sara")?;
    session.key(TAB)?;
    session.write("bosco di pini")?;
    session.key(TAB)?;
    session.write("bosco di pini")?;
    session.click_in(Role::Switch, "Amministratore")?;
    session.look("sara")?;
    session.click_in(Role::Button, "Crea")?;
    session.look("sara-creata")?;
    session.click_in(Role::ListItem, "luca")?;
    session.look("luca")?;
    session.reach(Role::Button, "Elimina…")?;
    session.key(ENTER)?;
    session.look("eliminare-luca")?;
    session.click_in(Role::Button, "Elimina")?;
    session.look("luca-eliminato")?;

    session.click_in(Role::TextField, "Cerca")?;
    session.write("vers")?;
    session.look("ricerca")?;
    session.key(ENTER)?;
    session.look("informazioni")?;

    // Da un'applicazione alla scrivania: il testo passa solo perché l'utente lo incolla.
    session.click_in(Role::TextField, "Cerca")?;
    session.write("ricette")?;
    session.shift(HOME)?;
    session.look("selezione")?;
    session.control(C)?;
    session.call(Shortcut::Launcher, "shift spc")?;
    session.look("launcher")?;
    session.control(V)?;
    session.look("incollato")?;
    session.key(ESCAPE)?;
    session.look("di-nuovo-informazioni")?;
    session.click(Part::Bar, session.name)?;
    session.look("uscita")?;
    session.click(Part::Menu, "Esci")
}

/// Un amministratore protegge il computer: vale per tutti, quindi riscrive la password.
fn mario_network(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("aspetto")?;
    session.click_in(Role::NavigationItem, "Rete")?;
    session.look("rete")?;
    session.click_in(Role::TextField, "La tua password")?;
    session.look("password")?;
    session.write(services::MARIO)?;
    session.key(ENTER)?;
    session.look("modificabile")?;
    session.click_in(Role::Radio, "Privata")?;
    session.look("privata")?;
    session.click_in(Role::Switch, "Blocca Ricette")?;
    session.look("bloccata")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Sceglie un disco per le copie, conserva la chiave di recupero e ripristina i documenti.
fn mario_copies(session: &mut Session) -> Outcome {
    session.plug_copies(false);
    session.look("vuota")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("aspetto")?;
    session.click_in(Role::NavigationItem, COPIES_PAGE)?;
    session.look("disco")?;
    session.click_in(Role::Button, "Usa questo disco")?;
    session.look("chiave")?;
    session.click_in(Role::Button, "L'ho scritta")?;
    session.look("prima-copia")?;
    session.click_in(Role::Button, "Copia adesso")?;
    session.look("seconda-copia")?;
    session.click_in(Role::Button, "Ripristina")?;
    session.look("ripristinata")?;
    // Di una copia serve spesso un solo file.
    session.click_in(Role::Button, "Sfoglia")?;
    session.look("copia-aperta")?;
    session.click_in(Role::ListItem, "Viaggi")?;
    session.look("cartella-della-copia")?;
    session.click_in(Role::ListItem, "spese.csv")?;
    session.look("file-scelto")?;
    session.click_in(Role::Button, "Ripristina spese.csv")?;
    session.look("file-ripristinato")?;
    session.click_in(Role::Button, "Cartella superiore")?;
    session.look("di-nuovo-i-documenti")?;
    session.click_in(Role::Button, "Tutte le copie")?;
    session.look("tutte-le-copie")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Le copie di mario non si aprono senza la loro chiave, che anna non ha.
fn anna_copies(session: &mut Session) -> Outcome {
    session.plug_copies(true);
    session.look("vuota")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("aspetto")?;
    // Con il testo grande l'elenco delle pagine scorre.
    session.point_in(Role::NavigationItem, "Tastiera")?;
    session.wheel(10)?;
    session.look("elenco-in-fondo")?;
    session.click_in(Role::NavigationItem, COPIES_PAGE)?;
    session.look("disco")?;
    session.click_in(Role::Button, "Riapri le copie")?;
    session.look("riapri")?;
    session.click_in(Role::TextField, "Chiave di recupero di queste copie")?;
    session.look("campo")?;
    session.write("chiave sbagliata")?;
    session.key(ENTER)?;
    session.look("rifiutata")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Un'applicazione chiede due permessi al primo avvio, e la volta dopo non chiede più nulla.
fn mario_permissions(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "Ricette")?;
    session.look("domanda")?;
    // Chi preme altrove non ha risposto: l'applicazione non si avvia.
    session.click_at(1000, 600)?;
    session.look("rimandata")?;
    session.click(Part::Dock, "Ricette")?;
    session.look("domanda-di-nuovo")?;
    session.read_question();
    session.click(Part::Menu, "Consenti sempre")?;
    session.look("seconda")?;
    session.read_question();
    session.click(Part::Menu, "Consenti fino all'uscita")?;
    session.look("aperta")?;
    session.close_window()?;
    session.look("chiusa")?;
    session.click(Part::Dock, "Ricette")?;
    session.look("senza-domande")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Le scelte di un altro utente non valgono: anna rifiuta con Invio e con il tocco, e l'applicazione si apre.
fn anna_permissions(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.touch(Part::Dock, "Ricette")?;
    session.look("domanda")?;
    session.read_question();
    session.key(ENTER)?;
    session.look("seconda")?;
    session.read_question();
    session.touch(Part::Menu, "Non consentire")?;
    session.look("aperta")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Un'applicazione si ferma da qui, dopo una conferma.
fn mario_monitor(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "Appunti")?;
    session.look("appunti")?;
    session.click(Part::Dock, "RustyMonitor")?;
    session.look("misure")?;
    session.click_in(Role::Button, "Consigli")?;
    session.look("consigli")?;
    session.click_in(Role::Button, "Torna all'elenco")?;
    session.look("elenco")?;
    session.click_in(Role::ListItem, "Appunti")?;
    session.look("scelta")?;
    session.click_in(Role::Button, "Ferma…")?;
    session.look("domanda")?;
    // Invio sceglie di non fermarla.
    session.key(ENTER)?;
    session.look("annullata")?;
    session.click_in(Role::Button, "Ferma…")?;
    session.look("domanda-di-nuovo")?;
    session.click_in(Role::Button, "Ferma")?;
    session.look("fermata")?;
    session.click_in(Role::ListItem, "Sistema")?;
    session.look("sistema")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Un comando che non finisce mai occupa un processore: RustyMonitor lo nota, e l'utente ferma il terminale.
fn mario_advice(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "RustyTerminal")?;
    session.look("documenti")?;
    session.read_question();
    session.click(Part::Menu, "Consenti sempre")?;
    session.look("modifiche")?;
    session.read_question();
    session.click(Part::Menu, "Consenti sempre")?;
    session.look("aperta")?;
    session.write("while true; do true; done")?;
    session.key(ENTER)?;
    session.look("ciclo")?;
    session.click(Part::Dock, "RustyMonitor")?;
    session.look("misure")?;
    session.stay_busy(session::TERMINAL, 90)?;
    session.look("uno")?;
    session.click_in(Role::Button, "Consigli: 1")?;
    session.look("consiglio")?;
    session.click_in(Role::Button, "Mostra l'applicazione")?;
    session.look("scelta")?;
    session.click_in(Role::Button, "Ferma…")?;
    session.look("domanda")?;
    session.click_in(Role::Button, "Ferma")?;
    session.look("fermata")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Con il tocco.
fn anna_monitor(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.touch(Part::Dock, "RustyMonitor")?;
    session.look("misure")?;
    session.touch_in(Role::ListItem, "Scrivania")?;
    session.look("scrivania")?;
    session.close_window()?;
    session.look("chiusa")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Da RustyFiles: copia dei file, una perdita confermata e le altre conservate.
fn mario_repairs(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "RustyFiles")?;
    session.look("file")?;
    session.click_in(Role::NavigationItem, "Controlla un disco…")?;
    session.look("dischi")?;
    session.click_in(Role::ListItem, "FOTO")?;
    session.look("scelto")?;
    session.click_in(Role::Button, "Controlla")?;
    session.look("esito")?;
    session.click_in(Role::Button, "Rivedi le parti…")?;
    session.look("prima-copia")?;
    session.click_in(Role::Button, "Copia i file…")?;
    session.look("dove")?;
    session.click_in(Role::Button, "Copia")?;
    session.expect_work();
    session.look("copiati")?;
    session.click_in(Role::Button, "Rivedi le parti…")?;
    session.look("prima")?;
    session.click_in(Role::Radio, "Elimina la parte persa")?;
    session.look("scelta")?;
    session.click_in(Role::Button, "Continua")?;
    session.look("seconda")?;
    // Senza scegliere, non si elimina.
    session.click_in(Role::Button, "Continua")?;
    session.look("terza")?;
    session.key(ENTER)?;
    session.look("terza-ancora")?;
    session.click_in(Role::Button, "Continua")?;
    session.look("rapporto")?;
    session.click_in(Role::Button, "Lascia il disco")?;
    session.look("lasciato")?;

    // Il secondo volume è integro, e ha spazio libero dopo di sé.
    session.click_in(Role::ListItem, "COPIE")?;
    session.look("scelto-copie")?;
    session.click_in(Role::Button, "Controlla")?;
    session.look("integro")?;
    session.click_in(Role::Button, "Allunga…")?;
    session.look("quanto")?;
    session.slide_in("Lunghezza nuova", 0.5)?;
    session.look("meno")?;
    session.click_in(Role::Button, "Allunga")?;
    session.look("allungato")?;
    session.click_in(Role::Button, "Lascia il disco")?;
    session.look("lasciato-copie")?;

    // Nello spazio che resta mario crea un volume, lo elimina e lo crea di nuovo.
    session.click_in(Role::Radio, "Dividi in volumi")?;
    session.look("volumi")?;
    for name in ["creato", "di-nuovo"] {
        session.click_in(Role::ListItem, "Spazio libero")?;
        session.look(&format!("{name}-spazio"))?;
        session.click_in(Role::Button, "Crea un volume…")?;
        session.look(&format!("{name}-domanda"))?;
        if name == "di-nuovo" {
            // Questa volta con un nome.
            session.click_in(Role::TextField, "Nome")?;
            session.look("nome")?;
            session.write("viaggi 26")?;
            session.look("nome-scritto")?;
        }
        session.click_in(Role::Button, "Crea")?;
        session.expect_work();
        session.look(name)?;
        if name == "di-nuovo" {
            break;
        }
        session.click_in(Role::Button, "Elimina…")?;
        session.look("eliminare")?;
        session.click_in(Role::Radio, "Elimina il volume e ciò che contiene")?;
        session.look("eliminare-scelto")?;
        session.click_in(Role::Button, "Continua")?;
        session.look("eliminato")?;
    }
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Con la sola tastiera, testo al 200% e lettore dello schermo: le parti rimaste, poi la correzione.
fn anna_repairs(session: &mut Session) -> Outcome {
    session.line("attendi Lettore dello schermo pronto");
    session.look("vuota")?;
    session.call(Shortcut::Launcher, "shift spc")?;
    session.look("launcher")?;
    session.write("rustyd")?;
    session.key(ENTER)?;
    session.look("dischi")?;
    session.reach(Role::ListItem, "FOTO")?;
    session.key(ENTER)?;
    session.reach(Role::Button, "Controlla")?;
    session.key(ENTER)?;
    session.look("esito")?;
    session.reach(Role::Button, "Rivedi le parti…")?;
    session.key(ENTER)?;
    session.look("prima-copia")?;
    session.reach(Role::Button, "Continua senza copia")?;
    session.key(ENTER)?;
    for name in ["prima", "seconda"] {
        session.look(name)?;
        session.reach(Role::Radio, "Elimina la parte persa")?;
        session.key(ENTER)?;
        session.reach(Role::Button, "Continua")?;
        session.look(&format!("{name}-scelta"))?;
        session.key(ENTER)?;
    }
    session.look("eliminate")?;
    session.reach(Role::Button, "Correggi")?;
    session.key(ENTER)?;
    session.look("riparato")?;
    session.key(ESCAPE)?;
    session.look("lasciato")?;
    session.close_window()?;
    session.look("chiusa")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Le protezioni, poi il registro delle operazioni con la password.
fn mario_security(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "RustySecurity")?;
    session.look("protezioni")?;
    session.click_in(Role::Radio, "Registro")?;
    session.look("registro")?;
    session.click_in(Role::TextField, "La tua password")?;
    session.look("campo")?;
    session.write("sbagliata")?;
    session.key(ENTER)?;
    session.look("errata")?;
    session.write(services::MARIO)?;
    session.key(ENTER)?;
    session.look("aperto")?;
    session.click_in(Role::Radio, "Da controllare")?;
    session.look("da-controllare")?;
    session.click_in(Role::ListItem, "Servizio interrotto")?;
    session.look("scelta")?;
    session.click_in(Role::Radio, "Accessi e utenti")?;
    session.look("accessi")?;
    session.wheel(90)?;
    session.look("in-fondo")?;
    session.click_in(Role::Button, "Mostra altre")?;
    session.look("altre")?;
    session.wheel(-180)?;
    session.look("in-cima")?;
    session.click_in(Role::TextField, "Cerca nel registro, poi Invio")?;
    session.look("cerca")?;
    session.write("accesso anna")?;
    session.key(ENTER)?;
    session.look("trovate")?;
    session.click_in(Role::Radio, "Consigli")?;
    session.look("consigli")?;
    session.click_in(Role::Button, "Mostra nel registro")?;
    session.look("dal-consiglio")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Con Secure Boot attivo RustySecurity lo dice.
fn mario_protected(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "RustySecurity")?;
    session.look("protezioni")?;
    session.wheel(40)?;
    session.look("in-fondo")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Non è un'amministratrice: il registro non si apre. Con la tastiera e il lettore dello schermo.
fn anna_security(session: &mut Session) -> Outcome {
    session.line("attendi Lettore dello schermo pronto");
    session.look("vuota")?;
    session.call(Shortcut::Launcher, "shift spc")?;
    session.look("launcher")?;
    session.write("rustyse")?;
    session.key(ENTER)?;
    session.look("protezioni")?;
    session.reach(Role::Radio, "Registro")?;
    session.key(ENTER)?;
    session.look("vietato")?;
    session.close_window()?;
    session.look("chiusa")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

const PROTECTIONS: [Turn; 2] = [
    ("mario", "", mario_security, End::LogOut),
    ("anna", READER, anna_security, End::ShutDown),
];

const PROTECTED: [Turn; 1] = [("mario", "", mario_protected, End::ShutDown)];

const REPAIRS: [Turn; 2] = [
    ("mario", "", mario_repairs, End::LogOut),
    ("anna", READER, anna_repairs, End::ShutDown),
];

/// Dai documenti alla finestra delle immagini, con il mouse.
fn mario_pictures(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "RustyFiles")?;
    session.look("documenti")?;
    session.click_in(Role::ListItem, "Immagini")?;
    session.look("cartella")?;
    session.click_in(Role::ListItem, "Immagini")?;
    session.look("immagini")?;
    session.click_in(Role::ListItem, "Fiordo.jpg")?;
    session.look("anteprima")?;
    session.click_in(Role::Button, "Apri")?;
    session.look("fiordo")?;
    for step in 1..=3 {
        session.click_in(Role::Button, "Ingrandisci")?;
        session.look(&format!("ingrandita-{step}"))?;
    }
    session.drag_picture((-160, 90), "Immagine Fiordo.jpg", "spostata")?;
    session.look("lasciata")?;
    session.wheel(1)?;
    session.look("rotellina")?;
    session.click_in(Role::Button, "Immagine successiva")?;
    session.look("notte")?;
    session.click_in(Role::Button, "Ruota")?;
    session.look("ruotata")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Dal launcher, con la sola tastiera e il testo grande: l'ultima immagine, poi le altre.
fn anna_pictures(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.call(Shortcut::Launcher, "shift spc")?;
    session.look("launcher")?;
    session.write("rustyph")?;
    session.look("cercata")?;
    session.key(ENTER)?;
    session.look("fiordo")?;
    session.reach(Role::Button, "Ingrandisci")?;
    session.key(ENTER)?;
    session.look("ingrandita")?;
    session.key(RIGHT)?;
    session.look("a-destra")?;
    session.enlarge_picture("Immagine Fiordo.jpg", "con-due-dita")?;
    session.reach(Role::Button, "Adatta")?;
    session.key(ENTER)?;
    session.look("adattata")?;
    session.key(LEFT)?;
    session.look("piccola")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

const PICTURES: [Turn; 2] = [
    ("mario", "", mario_pictures, End::LogOut),
    ("anna", DEEP_BLUE, anna_pictures, End::ShutDown),
];

/// Aggiunge un archivio, installa un'applicazione con ciò che le serve, la apre, e ne aggiorna un'altra.
fn mario_store(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "RustyStore")?;
    session.look("domanda")?;
    session.read_question();
    session.click(Part::Menu, "Consenti sempre")?;
    session.look("senza-archivi")?;
    session.click_in(Role::Button, "Archivi")?;
    session.look("archivi")?;
    session.click_in(Role::TextField, "Indirizzo")?;
    session.look("indirizzo")?;
    session.write(store::WRONG)?;
    session.reach(Role::TextField, "Chiave")?;
    session.look("chiave")?;
    let key = session.archive_key()?;
    session.write(&key)?;
    session.look("scritta")?;
    session.key(ENTER)?;
    session.refresh()?;
    session.look("certificato-errato")?;
    session.click_in(Role::TextField, "Indirizzo")?;
    // Mouse e tastiera sono dispositivi diversi: il clic deve arrivare prima.
    session.look("indirizzo-errato")?;
    session.control((0x04, "a"))?;
    session.write(store::ADDRESS)?;
    session.look("senza-cifratura")?;
    session.key(ENTER)?;
    session.refresh()?;
    session.look("aggiunto")?;
    session.click_in(Role::Button, "Indietro")?;
    session.look("applicazioni")?;
    session.carry_out("Disegno", Target::Place(1200, 400), "non-installata")?;
    session.click_in(Role::ListItem, "Disegno")?;
    session.look("disegno")?;
    session.reach(Role::TextField, "La tua password")?;
    session.look("password")?;
    session.write("sbagliata")?;
    session.key(ENTER)?;
    session.refresh()?;
    session.look("password-errata")?;
    session.reach(Role::TextField, "La tua password")?;
    session.write(services::MARIO)?;
    session.key(ENTER)?;
    session.refresh()?;
    session.line("con-calma");
    session.look("installata")?;

    // D'ora in poi installa senza riscriverla.
    session.call(Shortcut::Settings, "i")?;
    session.look("impostazioni")?;
    session.click_in(Role::NavigationItem, "Account")?;
    session.look("account")?;
    let asks = "Chiedi la password per installare da RustyStore";
    session.click_in(Role::Switch, asks)?;
    session.look("senza-password")?;
    session.write(services::MARIO)?;
    session.key(ENTER)?;
    session.look("scelta-cambiata")?;
    session.click(Part::Dock, "RustyStore")?;
    session.look("di-nuovo-archivio")?;
    session.click_in(Role::Button, "Vedi gli aggiornamenti")?;
    session.look("aggiornamenti")?;
    session.click_in(Role::Button, "Aggiorna tutto")?;
    session.refresh()?;
    session.line("con-calma");
    session.look("aggiornata")?;

    session.applications_changed();
    session.click(Part::Bar, "Applicazioni")?;
    session.look("launcher")?;
    session.click(Part::Menu, "Disegno")?;
    session.look("aperta")?;
    // Ora che è installata può entrare nel dock.
    session.click(Part::Dock, "RustyStore")?;
    session.look("di-nuovo-elenco")?;
    session.carry_out("Disegno", Target::Dock("RustyStore"), "sul-dock")?;
    session.look("fissata")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Gli archivi di mario non sono quelli di anna, che non è amministratore.
fn anna_store(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "RustyStore")?;
    session.look("domanda")?;
    session.read_question();
    session.click(Part::Menu, "Non consentire")?;
    session.look("senza-archivi")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Crea l'archivio delle password, vi conserva una voce, ne copia la password, chiude e riapre.
fn mario_vault(session: &mut Session) -> Outcome {
    const PASSWORD: &str = "cavallo batteria graffetta";
    session.look("vuota")?;
    session.click(Part::Dock, "RustyVault")?;
    session.look("nuovo")?;
    session.write(PASSWORD)?;
    session.reach(Role::TextField, "Ripetila")?;
    session.look("prima-scritta")?;
    session.write(PASSWORD)?;
    session.look("due-scritte")?;
    session.key(ENTER)?;
    session.expect_work();
    session.look("chiave")?;
    session.click_in(Role::Button, "L'ho scritta")?;
    session.look("senza-voci")?;
    session.click_in(Role::Button, "Nuova")?;
    session.look("voce-nuova")?;
    session.write("posta")?;
    session.reach(Role::TextField, "Nome utente")?;
    session.look("nome-utente")?;
    session.write("mario")?;
    session.reach(Role::TextField, "Password")?;
    session.look("password")?;
    session.write("zattera verde fiume")?;
    session.look("scritta")?;
    session.key(ENTER)?;
    session.look("conservata")?;
    session.click_in(Role::Button, "Copia la password")?;
    session.look("copiata")?;
    session.click_in(Role::Button, "Indietro")?;
    session.look("elenco")?;
    session.click_in(Role::Button, "Salva una copia…")?;
    session.look("dove")?;
    session.click_in(Role::Button, "Salva")?;
    session.look("salvata")?;
    session.click_in(Role::TextField, "Cerca")?;
    session.look("cerca")?;
    // Incollata nel campo di ricerca si vede: è proprio quella.
    session.control(V)?;
    session.look("incollata")?;
    session.click_in(Role::Button, "Chiudi l'archivio")?;
    session.look("chiuso")?;
    session.write("sbagliata")?;
    session.look("sbagliata")?;
    session.key(ENTER)?;
    session.expect_work();
    session.look("rifiutata")?;
    session.click_in(Role::Button, "L'ho dimenticata")?;
    session.look("recupero")?;
    session.click_in(Role::Button, "Indietro")?;
    session.look("di-nuovo-chiuso")?;
    session.write(PASSWORD)?;
    session.look("giusta")?;
    session.key(ENTER)?;
    session.expect_work();
    session.look("riaperto")?;
    session.click_in(Role::ListItem, "posta")?;
    session.look("voce")?;
    session.click_in(Role::Button, "Mostra")?;
    session.look("mostrata")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Conserva una password in RustyVault e la usa in una pagina di NOVA Browser: solo in quella del suo sito, e solo dove
/// clicca lui.
fn mario_password(session: &mut Session) -> Outcome {
    const PASSWORD: &str = "cavallo batteria graffetta";
    const CHOOSE: &str = "Usa una password di RustyVault";
    session.look("vuota")?;
    session.click(Part::Dock, "RustyVault")?;
    session.look("archivio-nuovo")?;
    session.write(PASSWORD)?;
    session.reach(Role::TextField, "Ripetila")?;
    session.look("prima-scritta")?;
    session.write(PASSWORD)?;
    session.look("due-scritte")?;
    session.key(ENTER)?;
    session.expect_work();
    session.look("chiave")?;
    session.click_in(Role::Button, "L'ho scritta")?;
    session.look("senza-voci")?;
    session.click_in(Role::Button, "Nuova")?;
    session.look("voce-nuova")?;
    session.write("negozio")?;
    session.reach(Role::TextField, "Sito, come https://esempio.it")?;
    session.look("sito")?;
    session.write("negozio.prova")?;
    session.reach(Role::TextField, "Nome utente")?;
    session.look("nome-utente")?;
    session.write("mario")?;
    session.reach(Role::TextField, "Password")?;
    session.look("password")?;
    session.write("zattera verde fiume")?;
    session.look("scritta")?;
    session.key(ENTER)?;
    session.look("conservata")?;
    session.close_window()?;
    session.look("archivio-chiuso")?;
    session.click(Part::Dock, "NOVA Browser")?;
    session.look("domanda")?;
    session.read_question();
    session.click(Part::Menu, "Consenti sempre")?;
    session.browse("Pronto.")?;
    session.look("inizio")?;
    // Nell'emulazione sono più lenti dell'attesa massima: aprire subito una pagina li farebbe perdere.
    session.line("attendi-con-calma Programmi del motore conservati");
    open_site(session, "negozio.prova/entra", "Entra - ", "modulo")?;
    session.click_in(Role::Button, CHOOSE)?;
    session.look("password-principale")?;
    session.write(PASSWORD)?;
    session.look("principale-scritta")?;
    session.key(ENTER)?;
    session.expect_work();
    session.look("voci")?;
    session.click_in(Role::Button, "Usa «mario»")?;
    session.look("scelta")?;
    session.click_page((120, 88))?;
    session.browse("Entra - ")?;
    session.look("campo-nome")?;
    session.click_in(Role::Button, "Metti il nome")?;
    session.browse("Entra - ")?;
    session.look("nome")?;
    session.click_page((300, 88))?;
    session.browse("Entra - ")?;
    session.look("campo-password")?;
    session.click_in(Role::Button, "Metti la password")?;
    session.browse("Entra - ")?;
    session.look("compilato")?;
    session.key(ENTER)?;
    session.browse("Ciao mario - ")?;
    session.look("accesso")?;
    // La stessa password non si propone a un altro sito.
    open_site(session, "banca.prova", "Banca - ", "banca")?;
    session.click_in(Role::Button, CHOOSE)?;
    session.look("di-nuovo-principale")?;
    session.write(PASSWORD)?;
    session.look("di-nuovo-scritta")?;
    session.key(ENTER)?;
    session.expect_work();
    session.look("nessuna-voce")?;
    session.click_in(Role::Button, "Chiudi")?;
    session.look("rinuncia")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Sul computer nuovo l'archivio non c'è: mario lo riprende da una copia, dopo che una alterata e una password sbagliata
/// sono state rifiutate, e lo ritrova quando riapre il programma.
fn mario_vault_copy(session: &mut Session) -> Outcome {
    const PASSWORD: &str = "cavallo batteria graffetta";
    const COPY: &str = "Ho già una copia…";
    session.look("vuota")?;
    session.click(Part::Dock, "RustyVault")?;
    session.look("nuovo")?;
    // Chi rinuncia torna dov'era.
    session.click_in(Role::Button, COPY)?;
    session.look("quale")?;
    session.click_in(Role::Button, "Annulla")?;
    session.look("rinuncia")?;
    session.click_in(Role::Button, COPY)?;
    session.look("quale-di-nuovo")?;
    session.click_in(Role::ListItem, files::DAMAGED_COPY)?;
    session.look("scelta-rovinata")?;
    session.click_in(Role::Button, "Scegli")?;
    session.look("copia-rovinata")?;
    session.write(PASSWORD)?;
    session.look("password-rovinata")?;
    session.key(ENTER)?;
    // Ricavare la chiave dalla password è lento di proposito.
    session.expect_work();
    session.look("alterata")?;
    session.click_in(Role::Button, "Indietro")?;
    // La copia rifiutata non è diventata l'archivio.
    session.look("ancora-nuovo")?;
    session.click_in(Role::Button, COPY)?;
    session.look("quale-buona")?;
    session.click_in(Role::ListItem, files::GOOD_COPY)?;
    session.look("scelta-buona")?;
    session.click_in(Role::Button, "Scegli")?;
    session.look("copia-buona")?;
    session.write("sbagliata")?;
    session.look("sbagliata")?;
    session.key(ENTER)?;
    session.expect_work();
    session.look("rifiutata")?;
    session.click_in(Role::Button, "Indietro")?;
    session.look("nemmeno-questa")?;
    session.click_in(Role::Button, COPY)?;
    session.look("quale-ultima")?;
    session.click_in(Role::ListItem, files::GOOD_COPY)?;
    session.look("scelta-ultima")?;
    session.click_in(Role::Button, "Scegli")?;
    session.look("copia-ultima")?;
    session.write(PASSWORD)?;
    session.look("giusta")?;
    session.key(ENTER)?;
    session.expect_work();
    session.look("ripresa")?;
    session.close_window()?;
    session.look("finestra-chiusa")?;
    // Il programma riparte da capo: l'archivio ora è sul computer, e chiede la password.
    session.click(Part::Dock, "RustyVault")?;
    session.look("chiuso")?;
    session.write(PASSWORD)?;
    session.look("scritta")?;
    session.key(ENTER)?;
    session.expect_work();
    session.look("riaperto")?;
    session.click_in(Role::ListItem, "posta")?;
    session.look("voce")?;
    session.click_in(Role::Button, "Mostra")?;
    session.look("mostrata")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Anna non vede le password di mario: per lei l'archivio non c'è ancora.
fn anna_vault(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "RustyVault")?;
    session.look("nuovo")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Ogni punto dello schermo sono un pixel e mezzo.
const LARGER: &str = "aspetto = scuro\ntema-scuro = cosmic\ningrandimento = 150%";

const BROWSING: [Turn; 2] = [
    ("mario", "", mario_browser, End::LogOut),
    ("anna", LARGER, anna_browser, End::ShutDown),
];
const SITES: [Turn; 2] = [
    // Non quello iniziale, che il browser usa quando non legge le preferenze.
    (
        "mario",
        "fuso-orario = America/New_York",
        mario_visits,
        End::LogOut,
    ),
    ("anna", LARGER, anna_visits, End::ShutDown),
];
const FILMS: [Turn; 1] = [("mario", "", mario_watches, End::ShutDown)];
const BROKEN_PAGES: [Turn; 2] = [
    ("mario", "", mario_faults, End::LogOut),
    ("anna", DEEP_BLUE, anna_faults, End::ShutDown),
];
const REMEMBERED: [Turn; 2] = [
    ("mario", "", mario_history, End::LogOut),
    ("anna", DEEP_BLUE, anna_history, End::ShutDown),
];
const HIDDEN: [Turn; 2] = [
    ("mario", "", mario_hidden, End::LogOut),
    ("anna", DEEP_BLUE, anna_hidden, End::ShutDown),
];
const REAL_SITES: [Turn; 1] = [("mario", "", mario_real_sites, End::ShutDown)];
const KEPT_PASSWORDS: [Turn; 1] = [("mario", "", mario_password, End::ShutDown)];
const SMALL_MEMORY: [Turn; 1] = [("mario", "", mario_memory, End::ShutDown)];

/// Scrive nella barra dell'indirizzo.
fn visit(session: &mut Session, address: &str) -> Outcome {
    session.control(L)?;
    session.write(address)?;
    session.key(ENTER)
}

/// Le pagine del pacchetto non ne hanno bisogno.
fn refuse_network(session: &mut Session) -> Outcome {
    session.look("permesso")?;
    session.read_question();
    session.click(Part::Menu, "Non consentire")
}

/// Le pagine di NOVA Browser con il motore vero, mouse e tastiera. I punti sono quelli di `browser/nova-browser/pagine`.
fn mario_browser(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "NOVA Browser")?;
    session.look("permesso")?;
    session.read_question();
    // Senza il permesso le pagine del pacchetto si aprono, e nessun sito.
    session.click(Part::Menu, "Non consentire")?;
    session.look("preparazione")?;
    session.browse("Pronto.")?;
    session.look("inizio")?;
    session.click_in(Role::ListItem, "Testo e colori")?;
    session.browse("Testo e colori - ")?;
    session.look("testo")?;
    session.control(PLUS)?;
    session.browse("110%")?;
    session.control(PLUS)?;
    session.browse("125%")?;
    session.look("ingrandita")?;
    session.control(ZERO)?;
    session.browse("Testo e colori - ")?;
    session.look("come-prima")?;
    session.control(F)?;
    session.write("finestra")?;
    session.browse("1 di 2")?;
    session.key(ENTER)?;
    session.browse("2 di 2")?;
    session.look("parola-cercata")?;
    session.key(ESCAPE)?;
    session.look("ricerca-chiusa")?;
    session.click_page((65, 129))?;
    session.browse("Moduli - ")?;
    session.look("collegamento")?;
    session.click_page((300, 265))?;
    session.write("anna")?;
    session.browse("Moduli - ")?;
    session.look("nome")?;
    session.control(A)?;
    session.browse("Moduli - ")?;
    session.look("selezionato")?;
    session.control(COPY)?;
    session.browse("Moduli - ")?;
    session.key(END)?;
    session.browse("Moduli - ")?;
    // La pagina consegna il testo copiato prima di muovere il cursore.
    session.look("copiato")?;
    session.control(PASTE)?;
    session.browse("Moduli - ")?;
    session.look("incollato")?;
    session.click_page((300, 357))?;
    session.browse("Milano")?;
    session.look("menu")?;
    session.click_in(Role::Radio, "Milano")?;
    session.browse("Moduli - ")?;
    session.look("scelta")?;
    session.click_page((240, 419))?;
    session.browse("Come ti chiami?")?;
    session.look("domanda")?;
    session.key(ENTER)?;
    session.browse("Ti chiami annaanna?")?;
    session.look("conferma")?;
    session.click_in(Role::Button, "OK")?;
    session.browse("Moduli - ")?;
    session.look("risposta")?;
    session.click_page((110, 419))?;
    session.browse("?nome=annaanna&citta=Milano")?;
    session.look("inviato")?;
    session.click_in(Role::Button, "Indietro")?;
    session.browse("Moduli - ")?;
    session.look("modulo")?;
    session.alt(LEFT)?;
    session.browse("Testo e colori - ")?;
    session.point_page((500, 500))?;
    session.look("indietro")?;
    session.alt(RIGHT)?;
    session.browse("Moduli - ")?;
    session.look("avanti")?;
    session.key(F5)?;
    session.browse("Ricarica")?;
    session.look("ricaricata")?;
    mario_sites(session)?;
    session.tile(Fill::LeftHalf)?;
    session.browse("Testo e colori - ")?;
    session.look("affiancata")?;
    session.point_page((300, 300))?;
    session.wheel(3)?;
    session.browse("Testo e colori - ")?;
    session.look("rotella")?;
    session.slide_page((300, 300), 60)?;
    session.browse("Testo e colori - ")?;
    session.look("dito")?;
    session.tile(Fill::LeftHalf)?;
    session.maximize()?;
    session.browse("Testo e colori - ")?;
    session.look("schermo-intero")?;
    session.close_window()?;
    session.look("chiusa")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Nessun sito si apre, e nulla di ciò che si scrive esce dal computer.
fn mario_sites(session: &mut Session) -> Outcome {
    visit(session, "esempio.it")?;
    session.browse("non può usare Internet")?;
    session.look("sito")?;
    session.click_in(Role::Button, "Torna indietro")?;
    session.browse("Moduli - ")?;
    visit(session, "che tempo fa")?;
    session.browse("non può usare Internet")?;
    session.look("parole")?;
    visit(session, "nova:prova/testo.html")?;
    session.browse("Testo e colori - ")?;
    session.look("scritta")?;
    session.click_page((545, 558))?;
    session.browse("non può usare Internet")?;
    session.look("collegamento-esterno")?;
    session.click_in(Role::Button, "Torna indietro")?;
    session.browse("Testo e colori - ")?;
    session.look("tornata")
}

/// Le dita, un altro tema e uno schermo con punti più grandi.
fn anna_browser(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.touch(Part::Dock, "NOVA Browser")?;
    refuse_network(session)?;
    session.browse("Pronto.")?;
    session.look("inizio")?;
    session.click_in(Role::ListItem, "Moduli")?;
    session.browse("Moduli - ")?;
    session.look("moduli")?;
    session.touch_page((65, 129))?;
    session.browse("Testo e colori - ")?;
    session.look("testo")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Visita un indirizzo, e aspetta un testo della finestra o del suo titolo.
fn open_site(session: &mut Session, address: &str, text: &str, name: &str) -> Outcome {
    visit(session, address)?;
    session.browse(text)?;
    session.look(name)
}

/// Siti di altri, su Internet. Sono pagine che cambiano di rado e uguali per tutti: ogni immagine si confronta con quella
/// ottenuta su Linux pochi minuti prima.
fn mario_real_sites(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "NOVA Browser")?;
    session.look("domanda")?;
    session.read_question();
    session.click(Part::Menu, "Consenti sempre")?;
    session.browse("Pronto.")?;
    session.look("inizio")?;
    session.line("attendi-con-calma Programmi del motore conservati");
    for (address, title, name) in [
        ("hackage.haskell.org", "Introduction", "hackage"),
        (
            "nodejs.org/api/synopsis.html",
            "Usage and example",
            "nodejs",
        ),
        ("rubygems.org/pages/about", "About", "rubygems"),
        ("archive.apache.org/dist/", "Apache Archive", "apache"),
    ] {
        session.control(L)?;
        session.write(address)?;
        // Intanto parte il motore per il sito successivo: la tastiera simulata, piena, perderebbe Invio.
        session.look(&format!("{name}-scritto"))?;
        session.key(ENTER)?;
        session.browse_far(title)?;
        session.look(name)?;
    }
    // Si usa come ogni altra pagina: scorre, e i suoi collegamenti portano altrove.
    session.wheel(3)?;
    session.browse_far("Apache Archive")?;
    session.look("scorsa")?;
    session.control(L)?;
    session.write("hackage.haskell.org")?;
    session.look("di-nuovo-scritto")?;
    session.key(ENTER)?;
    session.browse_far("Introduction")?;
    // Il puntatore è fermo dov'era: il clic vale solo a pagina arrivata.
    session.look("di-nuovo")?;
    session.click_page((818, 24))?;
    session.browse_far("Upload")?;
    session.look("collegamento")?;
    session.click_in(Role::Button, "Indietro")?;
    session.browse_far("Introduction")?;
    session.look("tornata")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// I siti di `network/nova-net-simulator`, `sites.rs`: gli stessi provati da `browser/nova-browser`, `examples/siti.rs`.
fn mario_visits(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "NOVA Browser")?;
    session.look("domanda")?;
    session.read_question();
    session.click(Part::Menu, "Consenti sempre")?;
    session.browse("Pronto.")?;
    session.look("inizio")?;
    // Nell'emulazione sono più lenti dell'attesa massima: aprire subito una pagina li farebbe perdere.
    session.line("attendi-con-calma Programmi del motore conservati");
    for (address, title, name) in [
        ("negozio.prova", "Negozio - ", "negozio"),
        ("negozio.prova/sposta", "Arrivato - ", "spostato"),
        ("vecchio.prova", "Negozio - ", "vecchio"),
        ("http://negozio.prova", "Negozio in chiaro - ", "in-chiaro"),
        ("negozio.prova/entra", "Entra - ", "modulo"),
    ] {
        open_site(session, address, title, name)?;
    }
    session.click_page((120, 88))?;
    session.write("anna")?;
    session.browse("Entra - ")?;
    session.look("nome")?;
    session.key(ENTER)?;
    session.browse("Ciao anna - ")?;
    session.look("accesso")?;
    mario_tabs(session)?;
    mario_engines(session)?;
    mario_permits(session)?;
    // Che cosa un sito può fare con un altro.
    for (address, title, name) in [
        ("http://negozio.prova/qui", "Arrivato - ", "senza-cookie"),
        ("banca.prova", "Banca - ", "banca"),
        ("negozio.prova/curioso", "Rifiutato - ", "curioso"),
        ("negozio.prova/furbo", "Pagamento - ", "furbo"),
        ("negozio.prova/annunci", "Annunci mostrati - ", "annunci"),
        ("negozio.prova/router", "Raggiunti: 0 - ", "router"),
        ("negozio.prova/calcolo", "Calcolo riuscito - ", "calcolo"),
        (
            "negozio.prova/lingua",
            "Lingua it-IT 05/01/2026 12.345,6 true true - ",
            "lingua",
        ),
        (
            "negozio.prova/fuso",
            "Fuso America/New_York 300,240 06:00:00 - ",
            "fuso",
        ),
    ] {
        open_site(session, address, title, name)?;
    }
    // L'elenco dei certificati revocati si legge davvero: il primo non c'è, il secondo sì.
    open_site(session, CHECKED, "Sito - ", "garantito")?;
    for (address, text, name) in [
        // Lontano da `perso`, che finisce nello stesso indirizzo: sembrerebbe già arrivato.
        ("inventato.prova", "non esiste", "inesistente"),
        (REVOKED, "ha revocato il suo certificato", "revocato"),
        (HOUSE, "nella tua rete", "casa"),
        ("http://192.168.1.1", "nella tua rete", "indirizzo-di-casa"),
        ("negozio.prova/perso", "non esiste", "perso"),
        (ANCIENT, "cifrature vecchie", "cifratura-vecchia"),
    ] {
        open_site(session, address, text, name)?;
    }
    for name in REFUSED {
        open_site(session, name, "La connessione non è sicura", name)?;
    }
    mario_shield(session)?;
    mario_file(session)?;
    mario_troubles(session)?;
    mario_choices(session)?;
    session.click_in(Role::Button, "Aggiungi ai preferiti")?;
    session.browse("Togli dai preferiti")?;
    session.look("preferito")?;
    session.close_window()?;
    session.look("chiusa")?;
    // L'accesso è finito con la finestra; il cookie che dura, il permesso e i preferiti no: il sito lo riceve di nuovo.
    session.click(Part::Dock, "NOVA Browser")?;
    session.browse("Pronto.")?;
    session.look("riaperto")?;
    session.click_in(Role::ListItem, "Ciao anna")?;
    session.browse("Non sei entrato - ")?;
    session.look("dimenticato")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Un altro sito usa un altro motore. La pagina di prima è rimasta nel suo, e tornando indietro il sito non riceve nulla.
fn mario_engines(session: &mut Session) -> Outcome {
    open_site(
        session,
        "negozio.prova/seguito",
        "Nessuno ti segue - ",
        "primo-motore",
    )?;
    open_site(
        session,
        "banca.prova/conto",
        "Non sei entrato - ",
        "altro-motore",
    )?;
    session.click_in(Role::Button, "Indietro")?;
    session.browse("Nessuno ti segue - ")?;
    session.look("motore-di-prima")
}

/// Due video che partono con un clic e arrivano in fondo. Il primo lo consegna la pagina a tratti: finiti quelli attende, e
/// poi riprende in una qualità migliore. Il secondo è un file, e la pagina prova da sé formati, file rovinati e silenzio.
fn mario_watches(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "NOVA Browser")?;
    session.look("domanda")?;
    session.read_question();
    session.click(Part::Menu, "Consenti sempre")?;
    session.browse("Pronto.")?;
    session.look("inizio")?;
    session.line("attendi-con-calma Programmi del motore conservati");
    let address = "negozio.prova/pezzi";
    open_site(session, address, "Premi sul film - ", "film")?;
    session.click_page((200, 100))?;
    session.browse("Finito - ")?;
    session.look("film-finito")?;
    let address = "negozio.prova/breve";
    open_site(session, address, "Premi sul video - ", "video")?;
    session.click_page((200, 100))?;
    session.browse("Finito - ")?;
    session.look("finito")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Più schede con lo stesso accesso, aperte dall'utente o da un sito, con mouse e tastiera.
fn mario_tabs(session: &mut Session) -> Outcome {
    session.click_in(Role::Button, "Nuova scheda")?;
    session.browse("Scrivi in alto")?;
    session.look("scheda-nuova")?;
    open_site(session, "negozio.prova/schede", "Schede - ", "schede")?;
    session.click_page((100, 30))?;
    session.browse("Aperta - ")?;
    session.look("aperta-da-un-sito")?;
    session.click_page((100, 30))?;
    session.browse("Schede - ")?;
    session.look("chiusa-dal-sito")?;
    session.click_page((100, 90))?;
    session.browse("Aperta - ")?;
    session.look("aperta-da-un-collegamento")?;
    session.control(ONE)?;
    session.browse("Ciao anna - ")?;
    session.look("prima-scheda")?;
    session.control(T)?;
    session.browse("Scrivi in alto")?;
    open_site(
        session,
        "negozio.prova/conto",
        "Ciao anna - ",
        "stesso-accesso",
    )?;
    session.control(W)?;
    session.browse("Aperta - ")?;
    session.look("scheda-chiusa")?;
    session.control(TAB)?;
    session.browse("Ciao anna - ")?;
    session.click_in(Role::Button, "Chiudi «Aperta»")?;
    session.browse("Ciao anna - ")?;
    session.look("altra-chiusa")?;
    session.click_in(Role::NavigationItem, "Schede")?;
    session.browse("Schede - ")?;
    session.control(W)?;
    session.browse("Ciao anna - ")?;
    session.look("una-scheda")
}

/// Mario non vuole che il negozio apra altre schede.
fn mario_permits(session: &mut Session) -> Outcome {
    let name = "Aprire altre schede, anche dai collegamenti";
    open_site(
        session,
        "negozio.prova/schede",
        "Schede - ",
        "schede-ammesse",
    )?;
    session.click_in(Role::Button, "Permessi del sito")?;
    session.browse(name)?;
    session.look("permessi")?;
    session.click_in(Role::Switch, name)?;
    session.click_in(Role::Button, "Chiudi")?;
    session.click_page((100, 90))?;
    session.browse("non ammessi 1 scheda")?;
    session.look("scheda-non-ammessa")?;
    session.click_in(Role::Button, "Permessi del sito: non ammessi 1 scheda")?;
    session.browse(name)?;
    session.look("limiti")?;
    session.click_in(Role::Switch, name)?;
    session.click_in(Role::Button, "Chiudi")
}

/// Un sito che conta i visitatori di un altro non lo sa, finché mario non lo permette; un nome quasi uguale a uno conosciuto
/// si ferma prima di aprirlo.
fn mario_shield(session: &mut Session) -> Outcome {
    open_site(
        session,
        "http://negozio.prova/seguito",
        "Nessuno ti segue - ",
        "non-seguito",
    )?;
    session.click_in(Role::Button, "Web Shield: 2 richieste fermate")?;
    session.browse("Proteggi su negozio.prova")?;
    session.look("scudo")?;
    session.click_in(Role::Switch, "Proteggi su negozio.prova")?;
    session.browse("Ti hanno seguito - ")?;
    session.look("seguito")?;
    open_site(session, FAKE, "non è «negozio.prova»", "inganno")?;
    session.click_in(Role::Button, "Torna indietro")?;
    session.browse("Ti hanno seguito - ")?;
    session.look("inganno-evitato")
}

/// Un file dato da un sito: la pagina resta, e mario sceglie dove salvarlo. Un altro non lo vuole.
fn mario_file(session: &mut Session) -> Outcome {
    open_site(session, "negozio.prova/scarica", "Scarica - ", "scarica")?;
    session.click_page((100, 25))?;
    session.browse("vuole darti questo file")?;
    session.look("file-proposto")?;
    session.click_in(Role::Button, "Scarica")?;
    session.browse("Scegli dove salvarlo")?;
    session.look("dove")?;
    session.click_in(Role::ListItem, "Viaggi")?;
    session.look("cartella")?;
    session.click_in(Role::TextField, "Nome del file")?;
    session.write(" 2")?;
    session.look("nome-del-file")?;
    session.click_in(Role::Button, "Salva")?;
    session.browse("Salvato come")?;
    session.click_in(Role::Button, "Chiudi")?;
    session.look("file-salvato")?;
    session.click_page((100, 145))?;
    session.browse("lungo.zip")?;
    session.look("file-lungo")?;
    session.click_in(Role::Button, "Annulla")?;
    session.browse("Scarica - ")?;
    session.look("file-rifiutato")
}

/// Una notifica, e le impostazioni del browser: la ricerca scelta resta, i dati dei siti finché non li elimina.
fn mario_choices(session: &mut Session) -> Outcome {
    visit(session, "negozio.prova/notifiche")?;
    session.browse("Notifiche - ")?;
    session.look("prima-di-avvisare")?;
    session.click_page((100, 25))?;
    session.browse("le mostrerà")?;
    session.look("sito-che-avvisa")?;
    session.click_in(Role::Button, "Consenti")?;
    session.browse("Avvisato - ")?;
    session.look("notifica")?;
    session.wait_banner()?;
    session.click_in(Role::Button, "Impostazioni del browser")?;
    session.browse("Elimina cookie e dati di negozio.prova")?;
    session.look("impostazioni")?;
    session.click_in(Role::Radio, "Bing: di Microsoft")?;
    session.look("altra-ricerca")?;
    session.wheel(3)?;
    session.look("dati-dei-siti")?;
    session.click_in(Role::Button, "Elimina per tutti i siti")?;
    session.browse("Nessun sito ha salvato")?;
    session.look("dati-eliminati")?;
    open_site(
        session,
        "negozio.prova/conto",
        "Non sei entrato - ",
        "uscito",
    )?;
    // Entra di nuovo: il sito lascia un cookie che dura e uno, quello dell'accesso, che finisce con la finestra.
    open_site(session, "negozio.prova/entra", "Entra - ", "di-nuovo")?;
    session.click_page((120, 88))?;
    session.write("anna")?;
    session.key(ENTER)?;
    session.browse("Ciao anna - ")?;
    session.look("rientrato")
}

/// Siti che rispondono male, e la rete che manca.
fn mario_troubles(session: &mut Session) -> Outcome {
    // Solo i fogli di stile che il sito annuncia.
    open_site(session, "negozio.prova/severo", "Severo - ", "severo")?;
    // Il server non risponde alla prima richiesta, e il motore la ripete.
    open_site(
        session,
        "negozio.prova/distratto",
        "Distratto - ",
        "distratto",
    )?;
    open_site(session, "negozio.prova/tagliato", "Tagliato - ", "tagliato")?;
    visit(session, "negozio.prova/infinito")?;
    session.browse("Infinito - ")?;
    session.look("in-arrivo")?;
    session.click_in(Role::Button, "Interrompi")?;
    session.browse("Ricarica")?;
    session.look("infinito")?;
    visit(session, "negozio.prova/muto")?;
    session.browse("Interrompi")?;
    session.look("muto")?;
    session.click_in(Role::Button, "Interrompi")?;
    session.browse("Hai interrotto")?;
    session.look("interrotto")?;
    session.plug_browser(false);
    open_site(
        session,
        "negozio.prova/conto",
        "non è collegato",
        "senza-rete",
    )?;
    session.plug_browser(true);
    session.click_in(Role::Button, "Riprova")?;
    session.browse("Ciao anna - ")?;
    session.look("rete-tornata")
}

/// Un altro utente non trova ciò che i siti hanno salvato per mario.
fn anna_visits(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.touch(Part::Dock, "NOVA Browser")?;
    session.look("domanda")?;
    session.read_question();
    session.touch(Part::Menu, "Consenti fino all'uscita")?;
    session.browse("Pronto.")?;
    session.look("inizio")?;
    open_site(
        session,
        "negozio.prova/conto",
        "Non sei entrato - ",
        "conto",
    )?;
    open_site(session, "negozio.prova", "Negozio - ", "negozio")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Un motore che si comporta male, accanto a un'altra applicazione che non deve accorgersene.
fn mario_faults(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "Appunti")?;
    session.look("appunti")?;
    session.click(Part::Dock, "NOVA Browser")?;
    refuse_network(session)?;
    session.browse("Pronto.")?;
    session.look("pronto")?;
    visit(session, "nova:prova/immagine")?;
    session.browse("nova:prova/immagine")?;
    session.look("immagine")?;
    for fault in ["interruzione", "caso", "memoria", "immagine-enorme"] {
        visit(session, &format!("nova:prova/{fault}"))?;
        session.browse("La pagina si è chiusa")?;
        // Ogni volta lo stesso messaggio, una volta in più.
        session.line("attendi motore perso");
        session.look(fault)?;
        // Un altro motore riceve lo stesso indirizzo, e finisce nello stesso modo.
        session.click_in(Role::Button, "Riapri")?;
        session.browse("La pagina si è chiusa")?;
        // Ogni volta lo stesso messaggio, una volta in più.
        session.line("attendi motore perso");
        session.look(&format!("{fault}-di-nuovo"))?;
        visit(session, "nova:prova/immagine")?;
        session.browse("nova:prova/immagine")?;
        session.look(&format!("dopo-{fault}"))?;
    }
    session.close_window()?;
    session.look("chiusa")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Il motore smette di rispondere.
fn anna_faults(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "NOVA Browser")?;
    refuse_network(session)?;
    session.browse("Pronto.")?;
    session.look("pronto")?;
    visit(session, "nova:prova/silenzio")?;
    session.look("attesa")?;
    session.browse("La pagina si è chiusa")?;
    session.line("riposa 40");
    session.line("attendi motore perso");
    session.look("silenzio")?;
    session.click_in(Role::Button, "Torna indietro")?;
    session.look("inizio")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Le pagine visitate si ritrovano dopo la chiusura della finestra, finché non si eliminano.
fn mario_history(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "NOVA Browser")?;
    refuse_network(session)?;
    session.browse("Pronto.")?;
    session.look("pronto")?;
    session.click_in(Role::Button, "Cronologia")?;
    session.look("nessuna")?;
    for page in ["ricette", "notizie"] {
        visit(session, &format!("nova:prova/{page}"))?;
        session.browse(&format!("nova:prova/{page}"))?;
        session.look(page)?;
    }
    session.control(H)?;
    session.look("cronologia")?;
    session.write("ricette")?;
    session.look("cercata")?;
    session.let_browser_save()?;
    session.close_window()?;
    session.look("chiusa")?;
    session.click(Part::Dock, "NOVA Browser")?;
    session.browse("Pronto.")?;
    session.look("riaperto")?;
    session.control(H)?;
    session.look("ritrovata")?;
    // La più recente è la prima.
    session.click_in(Role::Button, "Elimina «Giornale di prova» dalla cronologia")?;
    session.look("senza-notizie")?;
    session.click_in(Role::Button, "Elimina ogni visita a prova.nova.invalid")?;
    session.look("senza-sito")?;
    visit(session, "nova:prova/ricette")?;
    session.browse("nova:prova/ricette")?;
    session.look("di-nuovo")?;
    session.close_window()?;
    session.look("richiusa")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Un altro utente non vede le pagine di mario.
fn anna_history(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "NOVA Browser")?;
    refuse_network(session)?;
    session.browse("Pronto.")?;
    session.look("pronto")?;
    session.control(H)?;
    session.look("nessuna")?;
    session.click_in(Role::Switch, "Ricorda le pagine che visito")?;
    session.look("spenta")?;
    visit(session, "nova:prova/ricette")?;
    session.browse("nova:prova/ricette")?;
    session.look("ricette")?;
    session.control(H)?;
    session.look("sempre-spenta")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Un motore che si collega a tre siti cifrati: il primo permette di nascondere il proprio nome, il secondo no, il terzo ha
/// smesso. La pagina dice che cosa hanno risposto; chi osserva il cavo lo controlla `tools/nova-dev`, `network.rs`.
fn mario_hidden(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "NOVA Browser")?;
    session.look("domanda")?;
    session.read_question();
    session.click(Part::Menu, "Consenti sempre")?;
    session.browse("Pronto.")?;
    session.look("pronto")?;
    for name in ["negozio.prova", "vecchio.prova", "banca.prova"] {
        visit(session, &format!("nova:prova/visita-{name}"))?;
        session.browse(&format!("{name} raggiunto"))?;
        session.look(name)?;
    }
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Al secondo accesso il motore riparte, e il nome resta nascosto.
fn anna_hidden(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "NOVA Browser")?;
    session.look("domanda")?;
    session.read_question();
    session.click(Part::Menu, "Consenti sempre")?;
    session.browse("Pronto.")?;
    session.look("pronto")?;
    visit(session, "nova:prova/visita-negozio.prova")?;
    session.browse("negozio.prova raggiunto")?;
    session.look("negozio")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Un computer con poca memoria.
fn mario_memory(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "Appunti")?;
    session.look("appunti")?;
    session.click(Part::Dock, "NOVA Browser")?;
    refuse_network(session)?;
    session.look("rifiutata")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Il programma vero si guarda solo in QEMU: qui se ne conosce l'effetto sulla scrivania, prima e dopo.
/// Il contenuto della finestra è quello del programma, che qui non c'è: si guarda solo che arrivi.
fn mario_claude_code(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "Claude Code")?;
    session.line("cambia aperta 3000");
    session.line("riposa 35");
    session.line("cambia fiducia 0");
    // «Yes, I trust this folder».
    session.line("tasti down");
    session.line("riposa 2");
    session.line("tasti ret");
    session.line("riposa 40");
    session.line("cambia pronto 0");
    for key in ["c", "i", "a", "o"] {
        session.line(&format!("tasti {key}"));
    }
    session.line("riposa 5");
    session.line("cambia scritto 0");
    session.line("tasti ret");
    session.line("riposa 15");
    session.line("cambia risposta 0");
    session.close_window()?;
    session.line("con-calma");
    session.look("chiusa")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

fn mario_wordcraft(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "WordCraft")?;
    session.line("cambia aperta 200000");
    // «Blank document».
    session.point_at(320, 260)?;
    session.line("premi");
    session.line("rilascia");
    session.line("cambia vuoto 100000");
    session.line("tasti shift n");
    for key in ["o", "v", "a"] {
        session.line(&format!("tasti {key}"));
    }
    session.line("cambia scritto 150");
    // Copia ciò che ha scritto e lo incolla di seguito.
    for keys in ["ctrl a", "ctrl c", "end", "ctrl v"] {
        session.line(&format!("tasti {keys}"));
        session.line("riposa 4");
    }
    session.line("cambia incollato 150");
    session.line("tasti ctrl s");
    choose_in_craft(session, "salva", 100_000)?;
    session.line("cambia salvato 0");
    session.close_window()?;
    session.line("con-calma");
    session.look("chiusa")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

fn mario_gridcraft(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "GridCraft")?;
    session.line("cambia aperta 200000");
    // Due numeri e la loro somma, scritta con la tastiera italiana: =a1+a2.
    let sum = ["shift 0", "a", "1", "bracket_right", "a", "2", "ret"];
    for keys in ["2", "ret", "3", "ret"].into_iter().chain(sum) {
        session.line(&format!("tasti {keys}"));
        session.line("riposa 2");
    }
    session.line("cambia scritto 300");
    session.line("tasti ctrl s");
    choose_in_craft(session, "salva", 100_000)?;
    session.line("cambia salvato 0");
    close_craft(session)
}

fn mario_deckcraft(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "DeckCraft")?;
    session.line("cambia aperta 200000");
    // «Blank Presentation».
    session.point_at(328, 285)?;
    session.line("premi");
    session.line("rilascia");
    session.line("cambia vuota 100000");
    session.line("riposa 10");
    session.line("cambia pronta 0");
    // Il titolo della prima diapositiva.
    session.point_at(700, 370)?;
    session.line("premi");
    session.line("rilascia");
    session.line("riposa 40");
    for key in ["shift n", "o", "v", "a"] {
        session.line(&format!("tasti {key}"));
        session.line("riposa 4");
    }
    session.line("cambia scritto 150");
    session.line("tasti ctrl s");
    choose_in_craft(session, "salva", 100_000)?;
    session.line("cambia salvato 0");
    close_craft(session)
}

fn mario_pdfcraft(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "PDFCraft")?;
    session.line("cambia aperta 200000");
    session.line("tasti ctrl o");
    session.line("cambia documenti 100000");
    // «lettera.pdf», dopo due cartelle e un altro file.
    session.point_at(560, 437)?;
    session.line("premi");
    session.line("rilascia");
    choose_in_craft(session, "scelta", 300)?;
    session.line("cambia letto 0");
    close_craft(session)
}

/// Aspetta che nella finestra di sistema per i file cambino almeno `points` punti, e ne preme il pulsante a destra.
fn choose_in_craft(session: &mut Session, name: &str, points: u32) -> Outcome {
    session.line(&format!("cambia {name} {points}"));
    session.line("riposa 3");
    session.point_at(1005, 669)?;
    session.line("premi");
    session.line("rilascia");
    session.line("riposa 10");
    Ok(())
}

/// Un'applicazione di ArtCraft di cui si prova solo l'apertura: l'unica nel dock.
fn mario_opens_craft(session: &mut Session) -> Outcome {
    let scenario = std::env::args().nth(2).ok_or("scenario")?;
    let craft = CRAFTS.iter().find(|craft| craft.0 == scenario);
    let (_, title) = craft.ok_or("applicazione sconosciuta")?;
    session.look("vuota")?;
    session.click(Part::Dock, title)?;
    session.line("cambia aperta 200000");
    if *title == "LightCraft" {
        // La prima immagine è nera: prima di riempirla prepara le fotografie di esempio.
        session.line("cambia piena 200000");
    }
    session.line("riposa 10");
    session.line("cambia ferma 0");
    if *title == "StencilCraft" {
        // Finché propone un documento nuovo non si lascia chiudere.
        session.line("tasti esc");
        session.line("cambia documento 200000");
        session.line("riposa 20");
        // La versione 0.1.1 non si chiude né con i pulsanti né con Alt+F4. Il computer si spegne lo stesso.
        session.click(Part::Bar, session.name)?;
        session.line("riposa 5");
        return session.click(Part::Menu, "Spegni");
    }
    close_craft(session)
}

fn mario_notepadrr(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "NotepadRR")?;
    session.line("cambia aperta 200000");
    session.line("riposa 10");
    session.line("cambia ferma 0");
    for key in ["shift n", "o", "v", "a"] {
        session.line(&format!("tasti {key}"));
        session.line("riposa 1");
    }
    session.line("cambia scritto 100");
    session.line("tasti ctrl s");
    choose_in_craft(session, "salva", 100_000)?;
    session.line("cambia salvato 0");
    close_craft(session)
}

fn mario_rscode(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "RSCode")?;
    session.line("cambia aperta 200000");
    session.line("riposa 60");
    session.line("cambia ferma 0");
    // «Open Folder…», poi i documenti stessi.
    session.point_at(340, 267)?;
    session.line("premi");
    session.line("rilascia");
    choose_in_craft(session, "cartella", 100_000)?;
    session.line("riposa 60");
    session.line("cambia documenti 0");
    session.line("tasti ctrl p");
    session.line("riposa 20");
    for key in ["l", "e", "t", "t", "e", "r", "a", "dot", "t", "x", "t"] {
        session.line(&format!("tasti {key}"));
        session.line("riposa 1");
    }
    session.line("riposa 20");
    session.line("cambia ricerca 0");
    session.line("tasti ret");
    session.line("riposa 40");
    session.line("cambia lettera 0");
    for key in ["shift n", "o", "v", "a", "spc"] {
        session.line(&format!("tasti {key}"));
        session.line("riposa 1");
    }
    session.line("riposa 10");
    session.line("cambia scritto 0");
    session.line("tasti ctrl s");
    session.line("riposa 20");
    session.line("cambia salvato 0");
    close_craft(session)
}

fn mario_codium(session: &mut Session) -> Outcome {
    open_codium(session)?;
    // La shell nel terminale interno elenca i documenti.
    trust_folder(session);
    session.line("riposa 90");
    session.line("cambia terminale 500000");
    type_keys(session, &["l", "s", "ret"]);
    session.line("riposa 45");
    session.line("cambia comando 1000");
    close_craft(session)
}

/// Registra la modifica con Git, poi installa un'estensione che scrive un file.
fn mario_code_work(session: &mut Session) -> Outcome {
    open_codium(session)?;
    trust_folder(session);
    session.line("riposa 60");
    session.line("tasti ctrl shift g");
    session.line("riposa 30");
    session.line("cambia versioni 5000");
    type_keys(session, &["s", "e", "c", "o", "n", "d", "a"]);
    session.line("riposa 10");
    session.line("cambia messaggio 100");
    session.line("tasti ctrl ret");
    session.line("riposa 60");
    session.line("cambia registrata 500");
    session.line("tasti ctrl shift p");
    session.line("riposa 20");
    type_keys(session, &["v", "s", "i", "x"]);
    session.line("riposa 30");
    session.line("cambia comando 5000");
    session.line("tasti ret");
    session.line("riposa 30");
    // L'unico file che si può scegliere.
    session.line("cambia scelta 100000");
    session.point_at(640, 400)?;
    session.line("premi");
    session.line("rilascia");
    session.line("cambia estensione 500");
    // La seconda finestra di sistema si apre un po' più in basso della prima.
    session.point_at(1034, 700)?;
    session.line("premi");
    session.line("rilascia");
    session.line("riposa 90");
    session.line("cambia installata 1000");
    close_craft(session)
}

fn type_keys(session: &mut Session, keys: &[&str]) {
    for key in keys {
        session.line(&format!("tasti {key}"));
        session.line("riposa 1");
    }
}

/// Apre il terminale interno: prima di eseguire programmi l'editor chiede se ci si fida della cartella.
fn trust_folder(session: &mut Session) {
    session.line("tasti ctrl grave_accent");
    session.line("riposa 20");
    session.line("cambia fiducia 500000");
    session.line("riposa 5");
    session.line("tasti ret");
}

/// Apre la cartella dei documenti in VSCodium, scrive in una lettera e la salva.
fn open_codium(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "VSCodium")?;
    session.line("cambia aperta 200000");
    session.line("riposa 90");
    session.line("cambia ferma 0");
    // «Open Folder…», poi i documenti stessi.
    session.line("tasti ctrl k");
    session.line("riposa 2");
    session.line("tasti ctrl o");
    session.line("riposa 30");
    choose_in_craft(session, "cartella", 100_000)?;
    session.line("riposa 120");
    session.line("cambia documenti 20000");
    session.line("tasti ctrl p");
    session.line("riposa 20");
    for key in ["l", "e", "t", "t", "e", "r", "a", "dot", "t", "x", "t"] {
        session.line(&format!("tasti {key}"));
        session.line("riposa 1");
    }
    session.line("riposa 40");
    session.line("cambia ricerca 5000");
    session.line("tasti ret");
    session.line("riposa 30");
    session.line("cambia lettera 5000");
    for key in ["shift n", "o", "v", "a", "spc"] {
        session.line(&format!("tasti {key}"));
        session.line("riposa 1");
    }
    session.line("riposa 10");
    session.line("cambia scritto 500");
    session.line("tasti ctrl s");
    session.line("riposa 20");
    session.line("cambia salvato 0");
    Ok(())
}

fn mario_brave(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "Brave")?;
    session.line("cambia aperta 200000");
    session.line("riposa 90");
    session.line("cambia ferma 0");
    // La sua pagina che dice quali protezioni sono accese.
    type_address(session, "brave://sandbox");
    session.line("cambia protezione 5000");
    // Le regole del pacchetto, per esempio quella che non salva le password.
    type_address(session, "brave://policy");
    session.line("cambia regole 5000");
    type_address(session, "http://negozio.prova/");
    session.line("cambia negozio 5000");
    type_address(session, "http://negozio.prova/ricevuta");
    // Brave chiede dove salvare.
    choose_in_craft(session, "salva", 100_000)?;
    session.line("cambia scaricato 2000");
    type_address(session, "http://negozio.prova/film");
    session.line("cambia pagina 5000");
    session.point_at(524, 400)?;
    session.line("premi");
    session.line("rilascia");
    session.line("riposa 20");
    session.line("scorre film 5000");
    // Tra una schermata e l'altra le immagini cambiano da sole.
    session.line("scorre film-dopo 1000");
    close_craft(session)
}

/// Scrive un indirizzo nella barra di un browser per Linux, sulla tastiera italiana.
fn type_address(session: &mut Session, address: &str) {
    session.line("tasti ctrl l");
    session.line("riposa 3");
    for letter in address.chars() {
        match letter {
            '.' => session.line("tasti dot"),
            ':' => session.line("tasti shift dot"),
            '-' => session.line("tasti slash"),
            '/' => session.line("tasti shift 7"),
            _ => session.line(&format!("tasti {letter}")),
        }
        session.line("riposa 1");
    }
    session.line("tasti ret");
    session.line("riposa 45");
}

fn close_craft(session: &mut Session) -> Outcome {
    session.close_window()?;
    session.line("con-calma");
    session.look("chiusa")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

const LINUX: [Turn; 2] = [
    ("mario", "", mario_linux, End::LogOut),
    ("anna", DEEP_BLUE, anna_linux, End::ShutDown),
];

const VAULT_COPIES: [Turn; 1] = [("mario", "", mario_vault_copy, End::ShutDown)];
const VAULTS: [Turn; 2] = [
    ("mario", "", mario_vault, End::LogOut),
    ("anna", DEEP_BLUE, anna_vault, End::ShutDown),
];

const STORES: [Turn; 2] = [
    ("mario", "", mario_store, End::LogOut),
    ("anna", DEEP_BLUE, anna_store, End::ShutDown),
];

/// L'immagine comprende il menu aperto, e non la finestra di RustyShot.
fn mario_shot(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "Appunti")?;
    session.look("appunti")?;
    session.click(Part::Bar, session.name)?;
    session.look("menu")?;
    session.print()?;
    session.look("immagine")?;
    session.click_in(Role::Button, "Salva")?;
    session.look("salvata")?;
    session.click_in(Role::Button, "Chiudi")?;
    session.look("chiusa")?;
    mario_places(session)?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// La seconda va dove vuole mario, che non può usare il nome di un file che esiste già.
fn mario_places(session: &mut Session) -> Outcome {
    session.print()?;
    session.look("immagine-2")?;
    session.click_in(Role::Button, "Salva in…")?;
    session.look("dove")?;
    session.click_in(Role::ListItem, "Viaggi")?;
    session.look("cartella")?;
    session.click_in(Role::TextField, "Nome del file")?;
    session.look("nome")?;
    session.write(" 2")?;
    session.look("scritto")?;
    session.click_in(Role::Button, "Salva")?;
    session.look("salvata-dove-vuole")?;
    session.click_in(Role::Button, "Chiudi")?;
    session.look("chiusa-2")
}

/// Finestre di RustyShot aperte insieme alla prima.
const OTHER_SHOTS: u32 = 5;

/// Con il tocco e la tastiera. Un'immagine scartata non lascia nulla.
fn anna_shot(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.print()?;
    session.look("immagine")?;
    // Con molte finestre aperte ogni nuova applicazione deve trovare ancora memoria.
    for count in 1..=OTHER_SHOTS {
        session.print()?;
        session.look(&format!("altra-{count}"))?;
    }
    for count in 1..=OTHER_SHOTS {
        session.click_in(Role::Button, "Scarta")?;
        session.look(&format!("meno-{count}"))?;
    }
    session.touch_in(Role::Button, "Scarta")?;
    session.look("scartata")?;
    session.touch(Part::Dock, "RustyShot")?;
    session.look("immagine-dal-dock")?;
    // Solo una parte, prima con il mouse e poi con la tastiera.
    session.click_in(Role::Button, "Ritaglia")?;
    session.look("ritaglio")?;
    session.drag_picture((-120, -60), "Anteprima dello schermo", "riquadro")?;
    session.look("riquadro-disegnato")?;
    session.key(RIGHT)?;
    session.look("riquadro-spostato")?;
    session.shift(DOWN)?;
    session.look("riquadro-piu-alto")?;
    session.key(ENTER)?;
    session.look("parte")?;
    session.key(ENTER)?;
    session.look("salvata")?;
    session.key(ENTER)?;
    session.look("chiusa")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Finestre di RustyShot che riempiono la memoria.
const MANY_SHOTS: u32 = 9;

/// Quando la memoria sta per finire le finestre liberano la propria immagine. Poi tornano uguali a prima.
fn mario_full_memory(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "Appunti")?;
    session.look("appunti")?;
    session.minimize()?;
    session.look("ridotta")?;
    for count in 1..=MANY_SHOTS {
        session.print()?;
        // Con l'ultima arriva l'avviso, e non si sa quale si vede prima.
        if count < MANY_SHOTS {
            session.look(&format!("immagine-{count}"))?;
        }
    }
    session.fill_memory()?;
    session.look("avviso")?;
    session.click(Part::Banner, "Chiudi l'avviso")?;
    session.look("letto")?;
    session.click(Part::Dock, "Appunti")?;
    // Fermo sul dock ne mostrerebbe l'anteprima.
    session.point_at(100, 300)?;
    session.look("riaperta")?;
    session.minimize()?;
    session.look("di-nuovo-ridotta")?;
    for count in 1..=MANY_SHOTS {
        session.click_in(Role::Button, "Scarta")?;
        session.look(&format!("scartata-{count}"))?;
    }
    session.click(Part::Dock, "Appunti")?;
    session.point_at(100, 300)?;
    session.look("alla-fine")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Una shell vera e i suoi programmi, nella finestra del terminale.
fn mario_terminal(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "Strumenti")?;
    session.look("aperta")?;
    session.write("colori")?;
    session.key(ENTER)?;
    session.look("colori")?;
    session.select_line(1, 9)?;
    session.look("selezione")?;
    session.control_shift(COPY)?;
    session.control_shift(PASTE)?;
    session.look("incollato")?;
    session.key(ENTER)?;
    session.look("sconosciuto")?;
    session.write("attesa")?;
    session.key(ENTER)?;
    session.look("attesa")?;
    session.write("ciao")?;
    session.key(ENTER)?;
    session.look("ripetuto")?;
    session.tile(Fill::LeftHalf)?;
    session.look("stretta")?;
    session.control(COPY)?;
    session.look("interrotto")?;
    session.write("attesa")?;
    session.key(ENTER)?;
    session.look("di-nuovo")?;
    // Si interromperebbe un programma.
    session.close_window()?;
    session.look("domanda")?;
    session.click_in(Role::Button, "Chiudi")?;
    session.look("chiusa")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Un nome in giapponese e coreano nel Launcher, poi nomi e testi di quattro scritture nel terminale.
fn mario_writings(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Bar, "Applicazioni")?;
    session.look("launcher")?;
    session.key(ESCAPE)?;
    session.look("chiuso")?;
    session.click(Part::Dock, "RustyTerminal")?;
    for question in ["documenti", "modifiche"] {
        session.look(question)?;
        session.read_question();
        session.click(Part::Menu, "Consenti sempre")?;
    }
    session.look("aperta")?;
    for (line, screen) in [
        ("ls viaggio", "nomi"),
        ("cat lingue.txt", "testi"),
        ("cat titolo.txt", "titolo"),
    ] {
        session.write(line)?;
        session.key(ENTER)?;
        session.look(screen)?;
    }
    session.write("exit")?;
    session.key(ENTER)?;
    session.look("chiusa")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// La shell di NOVA OS dal vivo: permessi, correzione, cronologia, tastiera ai programmi avviati, Ctrl+C e chiusura.
fn mario_shell(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "RustyTerminal")?;
    session.look("documenti")?;
    session.read_question();
    session.click(Part::Menu, "Consenti sempre")?;
    session.look("modifiche")?;
    session.read_question();
    session.click(Part::Menu, "Consenti sempre")?;
    session.look("aperta")?;
    session.write("echo prva")?;
    session.key(LEFT)?;
    session.key(LEFT)?;
    session.write("o")?;
    session.key(END)?;
    session.write(" riuscita")?;
    session.key(ENTER)?;
    session.look("corretta")?;
    // Ciò che si scrive mentre un comando lavora comparirebbe subito, prima della sua uscita.
    session.write("echo read > leggi")?;
    session.key(ENTER)?;
    session.look("scritto")?;
    session.write("brush leggi")?;
    session.key(ENTER)?;
    session.look("in-attesa")?;
    session.write("ciao")?;
    session.key(ENTER)?;
    session.look("letta")?;
    session.key(UP)?;
    session.look("cronologia")?;
    session.key(ENTER)?;
    session.look("di-nuovo")?;
    session.control(COPY)?;
    session.look("interrotto")?;
    session.write("while true; do true; done")?;
    session.key(ENTER)?;
    session.look("ciclo")?;
    session.control(COPY)?;
    session.look("ciclo-interrotto")?;
    session.write("echo ciao > nota.txt")?;
    session.key(ENTER)?;
    session.look("nota")?;
    session.write("echo let")?;
    session.key(TAB)?;
    session.look("completata")?;
    // Abbandona la riga.
    session.control(COPY)?;
    session.look("abbandonata")?;
    for (line, screen) in [
        ("mkdir prove vecchie", "cartelle"),
        ("cp lettera.txt bozza.txt", "copiato"),
        ("cp bozza.txt prove", "nella-cartella"),
        ("mv prove/bozza.txt prove/copia.txt", "spostato"),
        ("rm bozza.txt", "eliminato"),
        // Una cartella: `rm` legge la risposta dalla tastiera.
        ("rm -r vecchie", "conferma"),
    ] {
        session.write(line)?;
        session.key(ENTER)?;
        session.look(screen)?;
    }
    session.write("s")?;
    session.key(ENTER)?;
    session.look("cartella-eliminata")?;
    session.write("ls")?;
    session.key(ENTER)?;
    session.look("elenco")?;
    session.write("cat prove/copia.txt")?;
    session.key(ENTER)?;
    session.look("letto")?;
    session.write("sleep 300")?;
    session.key(ENTER)?;
    session.look("pausa")?;
    session.control(COPY)?;
    session.look("pausa-interrotta")?;
    session.write(
        "head -n 1 lettera.txt; tail -n 1 lettera.txt; sort bilancio.csv; wc -l lettera.txt",
    )?;
    session.key(ENTER)?;
    session.look("righe")?;
    session.write("date > ora.txt; wc -l ora.txt; mkdir vuota; rmdir vuota; rm ora.txt")?;
    session.key(ENTER)?;
    session.look("data")?;
    // Un'applicazione si apre come dal dock.
    session.write("appunti")?;
    session.key(ENTER)?;
    session.look("applicazione")?;
    session.close_window()?;
    session.look("applicazione-chiusa")?;
    // Non è installata.
    session.write("wordcraft")?;
    session.key(ENTER)?;
    session.look("applicazione-assente")?;
    // Uno script potrebbe leggere lo schermo di nascosto.
    session.write("rustyshot")?;
    session.key(ENTER)?;
    session.look("applicazione-rifiutata")?;
    session.write("exit")?;
    session.key(ENTER)?;
    session.look("chiusa")?;
    // I permessi e la cronologia restano.
    session.click(Part::Dock, "RustyTerminal")?;
    session.look("riaperta")?;
    session.key(UP)?;
    session.key(UP)?;
    session.look("conservata")?;
    session.control(COPY)?;
    session.write("while true; do true; done")?;
    session.key(ENTER)?;
    session.look("ancora-il-ciclo")?;
    session.close_window()?;
    session.look("domanda")?;
    session.click_in(Role::Button, "Chiudi")?;
    session.look("fermata")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Copia e incolla tra NOVA OS e il computer che lo ospita. Vince sempre l'ultimo testo copiato.
fn mario_shared_clipboard(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "RustyTerminal")?;
    session.look("documenti")?;
    session.read_question();
    session.click(Part::Menu, "Consenti sempre")?;
    session.look("modifiche")?;
    session.read_question();
    session.click(Part::Menu, "Consenti sempre")?;
    session.look("aperta")?;
    session.copy_outside("echo però, da fuori")?;
    session.control_shift(PASTE)?;
    session.look("incollato")?;
    session.key(ENTER)?;
    session.look("eseguito")?;
    // Dalla riga in cui il comando ha scritto.
    session.select_line_of("RustyTerminal", 1, 14)?;
    session.look("selezione")?;
    session.control_shift(COPY)?;
    session.line("altro-computer riceve però, da fuori");
    session.copy_outside("echo secondo")?;
    session.control_shift(PASTE)?;
    session.look("incollato-ancora")?;
    session.key(ENTER)?;
    session.look("eseguito-ancora")?;
    session.select_line_of("RustyTerminal", 3, 7)?;
    session.look("altra-selezione")?;
    session.control_shift(COPY)?;
    session.line("altro-computer riceve secondo");
    // Si incolla lo stesso, dopo una breve attesa.
    session.line("altro-computer tace");
    session.control_shift(PASTE)?;
    session.look("senza-risposta")?;
    session.control(COPY)?;
    session.write("exit")?;
    session.key(ENTER)?;
    session.look("chiusa")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Due testi copiati dal terminale, e il primo incollato di nuovo dall'elenco.
fn mario_clipboard_history(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "RustyTerminal")?;
    session.look("documenti")?;
    session.read_question();
    session.click(Part::Menu, "Consenti sempre")?;
    session.look("modifiche")?;
    session.read_question();
    session.click(Part::Menu, "Consenti sempre")?;
    session.look("aperta")?;
    session.write("echo primo; echo secondo")?;
    session.key(ENTER)?;
    session.look("scritti")?;
    for (row, columns, name) in [(1, 5, "primo"), (2, 7, "secondo")] {
        session.select_line_of("RustyTerminal", row, columns)?;
        session.look(&format!("selezione-{name}"))?;
        session.control(COPY)?;
        session.look(&format!("copiato-{name}"))?;
    }
    session.write("echo ")?;
    session.copies()?;
    session.look("elenco")?;
    session.key(DOWN)?;
    session.look("scelto")?;
    session.key(ENTER)?;
    session.look("incollato")?;
    session.key(ENTER)?;
    session.look("eseguito")?;
    session.copies()?;
    session.look("elenco-ancora")?;
    session.key(ESCAPE)?;
    session.look("chiuso")?;
    session.write("exit")?;
    session.key(ENTER)?;
    session.look("chiusa")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// L'elenco di mario non c'è più.
fn anna_clipboard_history(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.copies()?;
    session.look("elenco")?;
    session.key(ESCAPE)?;
    session.look("chiuso")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

const CLIPBOARD_HISTORY: [Turn; 2] = [
    ("mario", "", mario_clipboard_history, End::LogOut),
    ("anna", DEEP_BLUE, anna_clipboard_history, End::ShutDown),
];

/// anna fa solo leggere i documenti: un comando che li cambia è rifiutato.
fn anna_shell(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.touch(Part::Dock, "RustyTerminal")?;
    session.look("documenti")?;
    session.read_question();
    session.touch(Part::Menu, "Consenti fino all'uscita")?;
    session.look("modifiche")?;
    session.read_question();
    session.touch(Part::Menu, "Non consentire")?;
    session.look("aperta")?;
    session.write("echo prova > nuovo.txt")?;
    session.key(ENTER)?;
    session.look("rifiutato")?;
    session.write("touch vuoto.txt")?;
    session.key(ENTER)?;
    session.look("non-creato")?;
    session.write("rm lettera.txt")?;
    session.key(ENTER)?;
    session.look("non-eliminato")?;
    session.write("cat lettera.txt")?;
    session.key(ENTER)?;
    session.look("solo-lettura")?;
    // Si avviano solo i comandi del sistema.
    session.write("/applicazione/programma")?;
    session.key(ENTER)?;
    session.look("programma-rifiutato")?;
    // Le domande sono quelle del dock: i permessi della shell non passano all'applicazione.
    session.write("ricette")?;
    session.key(ENTER)?;
    session.look("rete")?;
    session.read_question();
    session.touch(Part::Menu, "Non consentire")?;
    session.look("microfono")?;
    session.read_question();
    session.touch(Part::Menu, "Non consentire")?;
    session.look("applicazione")?;
    session.close_window()?;
    session.look("applicazione-chiusa")?;
    session.write("exit")?;
    session.key(ENTER)?;
    session.look("chiusa")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Un programma per Linux con una finestra propria: testo, puntatore, menu e dimensioni.
fn mario_linux(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "Finestre")?;
    session.look("aperta")?;
    session.write("prova")?;
    session.look("scritta")?;
    session.control((0x06, "c"))?;
    session.control((0x19, "v"))?;
    session.look("incollata")?;
    session.click_inside((200, 150))?;
    session.look("segno")?;
    // Il testo si trascina: si può lasciare sullo sfondo, ma non dov'è già.
    session.drag_inside((40, 16), (350, 100), "trascinato")?;
    session.hold_button(false)?;
    session.look("lasciato")?;
    session.drag_inside((40, 16), (250, 20), "rifiutato")?;
    session.hold_button(false)?;
    session.look("tornato")?;
    session.drag_inside((40, 16), (350, 250), "da-annullare")?;
    session.key(ESCAPE)?;
    session.look("annullato")?;
    session.hold_button(false)?;
    session.click_secondary_inside((100, 100))?;
    session.look("menu")?;
    // Fuori dal menu: si chiude, e il clic arriva alla finestra.
    session.click_inside((300, 200))?;
    session.look("menu-chiuso")?;
    session.tile(Fill::LeftHalf)?;
    session.look("affiancata")?;
    session.click_secondary_inside((100, 100))?;
    session.look("di-nuovo")?;
    // «Cancella», nella metà inferiore.
    session.click_inside((150, 150))?;
    session.look("cancellata")?;
    session.close_window()?;
    session.look("chiusa")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Un testo e un documento passano tra RustyFiles e un programma per Linux, affiancati.
fn mario_exchange(session: &mut Session) -> Outcome {
    const SELECT_ALL: (u16, &str) = (0x04, "a");
    session.has_stick = false;
    session.look("vuota")?;
    session.click(Part::Dock, "RustyFiles")?;
    session.look("documenti")?;
    session.tile(Fill::RightHalf)?;
    session.look("a-destra")?;
    let field = session.place_in(Role::TextField, "Cerca qui")?;
    let letter = session.place_in(Role::ListItem, "lettera.txt")?;
    session.click(Part::Dock, "Finestre")?;
    session.look("aperta")?;
    session.tile(Fill::LeftHalf)?;
    session.look("affiancate")?;
    session.write("pane")?;
    session.look("scritta")?;
    let text = session.place_inside((40, 16))?;
    let ground = session.place_inside((350, 200))?;

    // Da Linux a NOVA OS: prima si rinuncia, poi si lascia dove non si scrive, e infine nel campo.
    session.drag_across(text, field, "da-annullare")?;
    session.key(ESCAPE)?;
    session.look("annullato")?;
    session.hold_button(false)?;
    session.drag_across(text, letter, "rifiutato")?;
    session.hold_button(false)?;
    session.look("tornato")?;
    session.drag_across(text, field, "sul-campo")?;
    session.hold_button(false)?;
    session.look("cercato")?;

    // Da NOVA OS a Linux, un testo e poi un documento.
    session.control(SELECT_ALL)?;
    session.look("scelto")?;
    session.drag_across(field, ground, "sulla-finestra")?;
    session.hold_button(false)?;
    session.look("arrivato")?;
    session.click_at(field.0, field.1)?;
    session.control(SELECT_ALL)?;
    session.key(BACKSPACE)?;
    session.look("tutti")?;
    session.drag_across(letter, ground, "documento")?;
    session.hold_button(false)?;
    session.look("letto")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

fn anna_linux(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.touch(Part::Dock, "Finestre")?;
    session.look("aperta")?;
    session.touch_inside((200, 150))?;
    session.look("segno")?;
    session.write("dito")?;
    session.look("scritta")?;
    session.drag_inside_with_a_finger((40, 16), (350, 100), "trascinato")?;
    session.look("lasciato")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// git e Python in un'applicazione che dichiara più memoria: la rete c'è solo per chi la concede.
fn mario_tools(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "Strumenti")?;
    session.look("domanda")?;
    session.read_question();
    session.click(Part::Menu, "Consenti sempre")?;
    use_tools(session)?;
    session.click(Part::Menu, "Esci")
}

fn anna_tools(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.touch(Part::Dock, "Strumenti")?;
    session.look("domanda")?;
    session.read_question();
    session.touch(Part::Menu, "Non consentire")?;
    use_tools(session)?;
    session.click(Part::Menu, "Spegni")
}

fn use_tools(session: &mut Session) -> Outcome {
    session.look("aperta")?;
    for tool in ["memoria", "versioni", "rete"] {
        session.line("con-calma");
        session.write(tool)?;
        session.key(ENTER)?;
        session.look(tool)?;
    }
    session.write("exit")?;
    session.key(ENTER)?;
    session.look("chiusa")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")
}

/// La finestra si chiude con la shell, ma dopo un errore resta da leggere.
fn anna_terminal(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.touch(Part::Dock, "Strumenti")?;
    session.look("aperta")?;
    session.write("exit")?;
    session.key(ENTER)?;
    session.look("uscita")?;
    session.touch(Part::Dock, "Strumenti")?;
    session.look("riaperta")?;
    session.write("exec errore")?;
    session.key(ENTER)?;
    session.look("errore")?;
    session.key(ENTER)?;
    session.look("chiusa")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Chi non è amministratore vede le stesse protezioni, ma non le cambia.
fn anna_network(session: &mut Session) -> Outcome {
    session.protect()?;
    session.look("vuota")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("aspetto")?;
    session.click_in(Role::NavigationItem, "Rete")?;
    session.look("rete")?;
    session.click_in(Role::Radio, "Pubblica")?;
    session.wheel(4)?;
    session.look("piu-in-basso")?;
    session.click_in(Role::Switch, "Blocca Ricette")?;
    session.look("invariata")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Aggiunge una VPN da un file, la usa, la spegne dai Controlli rapidi e la elimina.
fn mario_vpn(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("aspetto")?;
    session.click_in(Role::NavigationItem, "VPN")?;
    session.look("nessuna")?;
    session.click_in(Role::Button, "Scegli il file")?;
    session.look("finestra")?;
    session.click_in(Role::ListItem, files::VPN.0)?;
    session.look("scelto")?;
    session.click_in(Role::Button, "Scegli")?;
    session.look("riassunto")?;
    session.click_in(Role::TextField, "La tua password")?;
    session.look("password")?;
    session.write(services::MARIO)?;
    session.key(ENTER)?;
    session.look("modificabile")?;
    session.click_in(Role::Button, "Aggiungi")?;
    session.look("aggiunta")?;
    session.click_in(Role::Button, "Collega")?;
    session.look("collegata")?;
    session.click(Part::Bar, "Controlli rapidi")?;
    session.look("controlli")?;
    session.click(Part::Menu, "VPN Casa")?;
    session.refresh()?;
    session.look("spenta")?;
    session.key(ESCAPE)?;
    session.look("scollegata")?;
    session.click_in(Role::Button, "Elimina")?;
    session.look("conferma")?;
    session.click_in(Role::Button, "Elimina la VPN")?;
    session.look("eliminata")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Chi non è amministratore non aggiunge VPN, e non vede quelle degli altri.
fn anna_vpn(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("aspetto")?;
    session.click_in(Role::NavigationItem, "VPN")?;
    session.look("nessuna")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Sceglie una rete Wi-Fi, prima con la password sbagliata, poi la lascia e la ritrova dai Controlli rapidi.
fn mario_wifi(session: &mut Session) -> Outcome {
    session.use_radio(None);
    session.look("vuota")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("aspetto")?;
    session.click_in(Role::NavigationItem, "Wi-Fi")?;
    session.look("reti")?;
    session.click_beside("NOVA tre", "Collega")?;
    session.look("scelta")?;
    session.click_in(Role::TextField, "Password della rete")?;
    session.write("buonanotte a tutti")?;
    session.look("password")?;
    session.key(ENTER)?;
    session.look("sbagliata")?;
    session.click_beside("NOVA tre", "Collega")?;
    session.look("scelta-di-nuovo")?;
    session.click_in(Role::TextField, "Password della rete")?;
    session.write(services::WIFI_PASSWORD)?;
    session.key(ENTER)?;
    session.look("collegata")?;
    session.click(Part::Bar, "Controlli rapidi")?;
    session.look("controlli")?;
    session.click(Part::Menu, "Wi-Fi NOVA tre")?;
    session.update_controls()?;
    // Anche la pagina, dietro, rilegge lo stato.
    session.refresh()?;
    session.look("lasciata")?;
    session.click(Part::Menu, "Wi-Fi NOVA tre")?;
    session.update_controls()?;
    session.refresh()?;
    session.look("ritrovata")?;
    session.key(ESCAPE)?;
    session.look("ancora-collegata")?;
    // Il computer entra di nuovo, con l'indirizzo che la macchina virtuale ha dato alla scheda.
    session.click_in(Role::Switch, "Usa l'indirizzo della scheda per NOVA tre")?;
    session.look("indirizzo-della-scheda")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Il computer resta collegato, ma la password conservata da un altro utente non si vede.
fn anna_wifi(session: &mut Session) -> Outcome {
    session.use_radio(Some("NOVA tre"));
    session.look("vuota")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("aspetto")?;
    session.click_in(Role::NavigationItem, "Wi-Fi")?;
    session.look("reti")?;
    session.click_in(Role::Button, "Rete nascosta")?;
    session.look("nascosta")?;
    session.click_in(Role::Button, "Annulla")?;
    session.look("annullata")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// La pagina degli aggiornamenti è in fondo all'elenco, che scorre.
fn open_updates(session: &mut Session) -> Outcome {
    session.point_in(Role::NavigationItem, "Tastiera")?;
    session.wheel(10)?;
    session.look("elenco-in-fondo")?;
    session.click_in(Role::NavigationItem, "Aggiornamenti")
}

/// Installa una nuova versione da un file, dopo averne scelti due che non vanno bene, e riavvia.
fn mario_updates(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("aspetto")?;
    open_updates(session)?;
    session.look("versione")?;
    choose_version(session, files::RUINED, "rovinata")?;
    choose_version(session, files::ALTERED, "alterata")?;
    session.click_in(Role::TextField, "La tua password")?;
    session.look("password")?;
    session.write(services::MARIO)?;
    session.key(ENTER)?;
    session.look("modificabile")?;
    session.click_in(Role::Button, "Installa")?;
    session.refresh()?;
    session.look("firma-errata")?;
    choose_version(session, files::VERSION, "scelta")?;
    session.click_in(Role::Button, "Installa")?;
    // Mentre copia mostra quanto manca: si guarda solo la fine.
    session.line("con-calma");
    session.installed()?;
    session.look("pronta")?;
    session.click(Part::Bar, "Controlli rapidi")?;
    session.look("controlli")?;
    session.key(ESCAPE)?;
    session.look("pronta-ancora")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Riavvia")?;
    session.restarted();
    Ok(())
}

/// Alla prima domanda sceglie la ricerca giornaliera. Quando arriva l'avviso di una nuova versione apre le Impostazioni, la
/// scarica e riavvia.
fn mario_search(session: &mut Session) -> Outcome {
    session.look("domanda")?;
    session.read_question();
    session.click(Part::Menu, "Cerca una volta al giorno")?;
    session.look("avviso")?;
    session.wait_banner()?;
    session.look("nella-barra")?;
    session.click(Part::Bar, "1 nuova")?;
    session.look("elenco")?;
    session.click(Part::Menu, "Apri")?;
    session.look("trovata")?;
    session.click_in(Role::TextField, "La tua password")?;
    session.look("password")?;
    session.write(services::MARIO)?;
    session.key(ENTER)?;
    session.look("modificabile")?;
    session.click_in(Role::Button, "Scarica e installa")?;
    // Quanto manca cambia da una prova all'altra: si guarda solo la fine.
    session.line("con-calma");
    session.installed()?;
    session.look("pronta")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Riavvia")?;
    session.restarted();
    Ok(())
}

/// La scelta resta, e la domanda non torna.
fn mario_searched(session: &mut Session) -> Outcome {
    session.look("riavviato")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("aspetto-nuovo")?;
    open_updates(session)?;
    session.look("aggiornata")?;
    session.click(Part::Bar, session.name)?;
    session.look("uscita")?;
    session.click(Part::Menu, "Spegni")
}

/// Sceglie due file rovinati, poi installa un'applicazione, la usa, la aggiorna mentre è aperta e ne rimuove un'altra.
fn mario_packages(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("aspetto")?;
    session.click_in(Role::NavigationItem, "Applicazioni e permessi")?;
    session.look("applicazioni")?;
    choose_version(session, files::FORGED, "alterata")?;
    choose_version(session, files::DAMAGED, "cambiata")?;
    session.click_in(Role::TextField, "La tua password")?;
    session.look("password")?;
    session.write(services::MARIO)?;
    session.key(ENTER)?;
    session.look("modificabile")?;
    session.click_in(Role::Button, "Installa")?;
    session.refresh()?;
    session.look("contenuto-alterato")?;
    choose_version(session, files::DIARY, "diario")?;
    session.click_in(Role::Button, "Installa")?;
    session.refresh()?;
    session.look("installata")?;

    session.applications_changed();
    session.click(Part::Bar, "Applicazioni")?;
    session.look("launcher")?;
    session.click(Part::Menu, "Diario")?;
    session.look("aperta")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("impostazioni-davanti")?;
    choose_version(session, files::NEW_DIARY, "nuovo-diario")?;
    session.click_in(Role::Button, "Installa")?;
    session.refresh()?;
    session.look("aggiornata")?;

    session.click_in(Role::Button, "Rimuovi Appunti…")?;
    session.look("rimuovere")?;
    session.click_in(Role::Button, "Rimuovi")?;
    session.look("rimossa")?;
    session.applications_changed();
    session.click(Part::Bar, "Applicazioni")?;
    session.look("launcher-senza-appunti")?;
    session.click(Part::Menu, "Esci")
}

/// Accende l'intelligenza artificiale, fa una domanda al modello di prova, che nega a sé stesso file e rete, decide che cosa può
/// leggere e ricordare, e la spegne.
fn mario_intelligence(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("aspetto")?;
    session.click_in(Role::NavigationItem, "Intelligenza artificiale")?;
    session.look("spenta")?;
    session.click_in(Role::Radio, "Modello rovinato, 17 byte")?;
    session.look("rovinato")?;
    session.click_in(Role::Switch, "Intelligenza artificiale su questo computer")?;
    session.look("accesa")?;
    session.click_in(Role::TextField, "Domanda")?;
    session.write("ci sei")?;
    session.key(ENTER)?;
    session.refresh()?;
    session.look("rifiutata")?;
    // Il programma del modello è finito, e tutto il resto continua.
    session.click_in(Role::Radio, "Modello di prova, 117,8 kB")?;
    session.look("scelto")?;
    session.click_in(Role::TextField, "Domanda")?;
    session.write("chi sei")?;
    session.look("domanda")?;
    session.key(ENTER)?;
    session.line("attendi Modello linguistico: file, rete e altri programmi negati");
    session.refresh()?;
    session.look("risposta")?;

    // Senza permesso non ha letto nulla. Ora può leggere i documenti e ricordare.
    session.wheel(20)?;
    session.look("permessi")?;
    session.click_in(Role::Radio, "Finché non lo tolgo")?;
    session.click_in(Role::Switch, "Documenti")?;
    session.click_in(Role::Switch, "Domande precedenti")?;
    session.look("permesse")?;
    ask_again(session, "con-documenti")?;
    session.wheel(20)?;
    session.look("ricordata")?;
    session.click_in(Role::Button, "Dimentica tutto")?;
    session.line("attendi Intelligenza artificiale: domande ricordate cancellate");
    session.look("dimenticata")?;
    session.click_in(Role::Switch, "Documenti")?;
    session.click_in(Role::Switch, "Domande precedenti")?;
    session.look("revocate")?;
    ask_again(session, "senza-documenti")?;

    session.click_in(Role::Switch, "Intelligenza artificiale su questo computer")?;
    session.line("attendi Modello linguistico terminato: memoria restituita");
    session.look("di-nuovo-spenta")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Comandi ad AI spenta, poi la accende dalla finestra e fa una domanda: ciò che l'assistente legge e se può rispondere lo
/// decidono le impostazioni, anche mentre la sua finestra è aperta.
fn mario_assistant(session: &mut Session) -> Outcome {
    session.has_stick = false;
    session.look("vuota")?;
    session.click(Part::Dock, "NOVA Assistant")?;
    session.look("aperto")?;
    ask_assistant(session, "chi sei")?;
    session.look("spenta")?;
    ask_assistant(session, "cerca orari")?;
    session.look("cercati")?;
    session.click(Part::Dock, "NOVA Assistant")?;
    session.look("dopo-la-ricerca")?;
    ask_assistant(session, "vai alle impostazioni intelligenza artificiale")?;
    session.look("impostazioni")?;
    session.click_in(Role::Radio, "Modello di prova, 117,8 kB")?;
    session.click_in(Role::Switch, "Intelligenza artificiale su questo computer")?;
    session.look("accesa")?;
    session.wheel(20)?;
    session.click_in(Role::Radio, "Finché non lo tolgo")?;
    session.click_in(Role::Switch, "Documenti")?;
    session.look("permessi")?;

    session.click(Part::Dock, "NOVA Assistant")?;
    session.look("di-nuovo")?;
    ask_assistant(session, "chi sei")?;
    session.line("attendi Modello linguistico: file, rete e altri programmi negati");
    session.refresh()?;
    session.look("risposta")?;

    // Spenta nelle impostazioni, vale subito anche qui.
    ask_assistant(session, "apri impostazioni")?;
    session.look("di-nuovo-impostazioni")?;
    session.click_in(Role::NavigationItem, "Intelligenza artificiale")?;
    session.wheel(-20)?;
    session.look("in-cima")?;
    session.click_in(Role::Switch, "Intelligenza artificiale su questo computer")?;
    session.line("attendi Modello linguistico terminato: memoria restituita");
    session.look("di-nuovo-spenta")?;
    session.click(Part::Dock, "NOVA Assistant")?;
    session.look("ultima")?;
    ask_assistant(session, "chi sei")?;
    session.look("non-risponde")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Un riordino proposto e lasciato perdere, uno confermato e annullato, e uno che resta.
fn mario_tidy(session: &mut Session) -> Outcome {
    session.has_stick = false;
    session.look("vuota")?;
    session.click(Part::Dock, "NOVA Assistant")?;
    session.look("aperto")?;
    ask_assistant(session, "riordina la cartella viaggi per data")?;
    session.look("elenco-viaggi")?;
    session.click_in(Role::Button, "Annulla")?;
    session.look("viaggi-uguale")?;
    ask_to_tidy(session, "documenti")?;
    session.click_in(Role::Button, "Sposta")?;
    session.look("spostati")?;
    session.click_in(Role::Button, "Annulla")?;
    session.look("annullato")?;
    ask_to_tidy(session, "di-nuovo")?;
    session.click_in(Role::Button, "Sposta")?;
    session.look("di-nuovo-spostati")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Ritorna all'assistente e chiede di riordinare i documenti.
fn ask_to_tidy(session: &mut Session, label: &str) -> Outcome {
    session.click(Part::Dock, "NOVA Assistant")?;
    session.look(&format!("domanda-{label}"))?;
    ask_assistant(session, "riordina i miei documenti")?;
    session.look(&format!("elenco-{label}"))
}

fn ask_assistant(session: &mut Session, text: &str) -> Outcome {
    session.click_in(Role::TextField, "Domanda o comando")?;
    session.write(text)?;
    session.key(ENTER)?;
    session.refresh()
}

/// Ripete la domanda dall'inizio della pagina.
fn ask_again(session: &mut Session, label: &str) -> Outcome {
    session.wheel(-20)?;
    session.look(&format!("inizio-{label}"))?;
    session.click_in(Role::TextField, "Domanda")?;
    session.write("chi sei")?;
    session.key(ENTER)?;
    session.refresh()?;
    session.look(label)
}

/// Chi non è amministratore sceglie solo i permessi.
fn anna_packages(session: &mut Session) -> Outcome {
    session.inherit_packages()?;
    session.look("vuota")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("aspetto")?;
    session.click_in(Role::NavigationItem, "Applicazioni e permessi")?;
    session.look("applicazioni")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

fn choose_version(session: &mut Session, name: &str, label: &str) -> Outcome {
    session.click_in(Role::Button, "Scegli il file")?;
    session.look(&format!("finestra-{label}"))?;
    session.click_in(Role::ListItem, name)?;
    session.look(&format!("scelto-{label}"))?;
    session.click_in(Role::Button, "Scegli")?;
    session.look(label)
}

/// Dopo il riavvio la nuova versione è quella in uso.
fn mario_updated(session: &mut Session) -> Outcome {
    session.look("riavviato")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("aspetto-nuovo")?;
    open_updates(session)?;
    session.look("aggiornata")?;
    session.click(Part::Bar, session.name)?;
    session.look("uscita")?;
    session.click(Part::Menu, "Esci")
}

/// Chi non è amministratore vede la versione, ma non ne installa.
fn anna_updates(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("aspetto")?;
    open_updates(session)?;
    session.look("versione")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Autorizza sempre una scheda di rete, la ricollega e la revoca, poi autorizza una volta sola un disco.
fn mario_cards(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.plug_card(Model::Network)?;
    session.look("avviso")?;
    session.click(Part::Banner, "Apri")?;
    session.look("da-autorizzare")?;
    session.click_in(Role::Radio, "Autorizza sempre")?;
    session.look("sempre")?;
    session.click_in(Role::TextField, "La tua password")?;
    session.look("password")?;
    session.write(services::MARIO)?;
    session.key(ENTER)?;
    session.look("modificabile")?;
    session.click_in(Role::Button, "Conferma")?;
    session.look("in-uso")?;
    session.line("attendi Driver rete pronto");
    session.unplug_card(Model::Network)?;
    session.look("ricordata")?;
    session.plug_card(Model::Network)?;
    session.look("ricollegata")?;
    session.line("attendi Driver rete pronto");
    session.click_in(Role::Button, "Revoca")?;
    session.look("conferma")?;
    session.click_in(Role::Button, "Revoca l'autorizzazione")?;
    session.look("revocata")?;

    session.plug_card(Model::Disk)?;
    session.look("avviso-del-disco")?;
    session.click(Part::Banner, "Chiudi l'avviso")?;
    session.look("disco")?;
    session.click_in(Role::Radio, "Solo questa volta")?;
    session.look("una-volta")?;
    session.click_in(Role::Button, "Conferma")?;
    session.look("disco-in-uso")?;
    // Il primo messaggio è del disco di avvio: il disco si toglie solo quando il suo driver è pronto.
    session.line("attendi Driver disco pronto");
    session.line("attendi Driver disco pronto");
    session.unplug_card(Model::Disk)?;
    session.unplug_card(Model::Network)?;
    session.look("nessuna")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Chi non è amministratore viene avvisato, ma non può autorizzare.
fn anna_cards(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.plug_card(Model::Network)?;
    session.look("avviso")?;
    session.click(Part::Banner, "Apri")?;
    session.look("ferma")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Password nuova di anna.
const NEW_PASSWORD: &str = "notte di luna";

/// Con la sola tastiera, dal tema scuro con il dock di lato. Chiamate due volte, le impostazioni restano una finestra.
fn anna_settings(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("aspetto")?;
    session.call(Shortcut::Settings, "i")?;
    session.key(TAB)?;
    session.key(TAB)?;
    session.look("tastiera")?;
    session.key(DOWN)?;
    session.key(ENTER)?;
    session.look("scrivania")?;
    session.click_in(Role::Radio, "In basso")?;
    session.look("dock-in-basso")?;
    session.click_in(Role::NavigationItem, "Schermi ed energia")?;
    session.look("schermi")?;
    session.touch_in(Role::Radio, "Prestazioni")?;
    session.look("prestazioni")?;

    // Un tentativo sbagliato, poi la password nuova.
    session.click_in(Role::NavigationItem, "Account")?;
    session.look("account")?;
    session.click_in(Role::TextField, "Password attuale")?;
    session.look("password-attuale")?;
    session.write("sole in cantina")?;
    session.key(TAB)?;
    session.write(NEW_PASSWORD)?;
    session.key(TAB)?;
    session.write(NEW_PASSWORD)?;
    session.look("password-scritte")?;
    session.key(ENTER)?;
    session.look("password-errata")?;
    session.write(services::PASSWORD)?;
    session.key(ENTER)?;
    session.look("password-cambiata")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Con il mouse: due schede, una copia da una chiavetta, la ricerca e il Cestino.
fn mario_files(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, rusty_files::TITLE)?;
    session.look("documenti")?;
    session.click_in(Role::ListItem, "lettera.txt")?;
    session.look("anteprima")?;
    // Prima si sceglie, poi si apre.
    session.click_in(Role::ListItem, "Viaggi")?;
    session.click_in(Role::ListItem, "Viaggi")?;
    session.look("cartella")?;
    session.click_in(Role::ListItem, "Lisbona")?;
    session.click_in(Role::ListItem, "Lisbona")?;
    session.click_in(Role::ListItem, "panorama.jpg")?;
    session.look("fotografia")?;
    session.click_in(Role::Button, "Nuova scheda")?;
    session.click_in(Role::NavigationItem, files::STICK)?;
    session.look("chiavetta")?;
    session.click_in(Role::ListItem, "Relazione finale.txt")?;
    session.look("relazione")?;
    session.click_in(Role::Button, "Copia")?;
    session.click_in(Role::NavigationItem, "Documenti")?;
    session.click_in(Role::Button, "Incolla")?;
    session.look("copiata")?;
    session.click_in(Role::TextField, "Cerca qui")?;
    session.write("orari")?;
    session.look("ricerca")?;

    // L'archivio creato qui si estrae accanto alla cartella da cui viene.
    session.click_in(Role::NavigationItem, "Documenti")?;
    session.click_in(Role::ListItem, "Viaggi")?;
    session.look("cartella-scelta")?;
    session.click_in(Role::Button, "Comprimi")?;
    session.look("archivio")?;
    session.click_in(Role::Button, "Estrai")?;
    session.look("estratto")?;

    session.click_in(Role::ListItem, "bilancio.csv")?;
    session.click_in(Role::Button, "Elimina")?;
    session.click_in(Role::NavigationItem, "Cestino")?;
    session.click_in(Role::ListItem, "bilancio.csv")?;
    session.look("cestino")?;
    session.click_in(Role::Button, "Elimina per sempre")?;
    session.look("domanda")?;
    session.click_in(Role::Button, "Elimina per sempre")?;
    session.look("eliminato")?;

    // Tra due dischi si copia, si confronta e poi si elimina.
    session.click_in(Role::NavigationItem, "Documenti")?;
    session.click_in(Role::ListItem, "lettera.txt")?;
    session.click_in(Role::Button, "Taglia")?;
    session.click_in(Role::NavigationItem, files::STICK)?;
    session.click_in(Role::Button, "Incolla")?;
    session.look("sulla-chiavetta")?;
    session.click_in(Role::Button, "Crea cartella")?;
    session.look("domanda-da-portare")?;
    session.write("da portare")?;
    session.key(ENTER)?;
    session.look("cartella-sulla-chiavetta")?;
    session.click_in(Role::ListItem, "Relazione finale.txt")?;
    session.click_in(Role::Button, "Elimina")?;
    session.look("senza-cestino")?;
    session.click_in(Role::Button, "Elimina per sempre")?;
    session.look("chiavetta-pronta")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    if session::has_suspension() {
        // Sospendere equivarrebbe a togliere la chiavetta senza espellerla.
        session.click(Part::Menu, "Sospendi")?;
        session.look("sospensione-rifiutata")?;
        session.click(Part::Menu, "Chiudi")?;
        session.click(Part::Bar, session.name)?;
        session.look("di-nuovo-utente")?;
    }
    session.click(Part::Menu, "Esci")
}

/// Con testo grande e scorciatoie da tastiera.
fn anna_files(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.touch(Part::Dock, rusty_files::TITLE)?;
    session.look("documenti")?;
    session.click_in(Role::ListItem, "lettera.txt")?;
    // Mouse e tastiera sono due dispositivi: senza attendere, il tasto può arrivare prima del clic.
    session.look("lettera-scelta")?;
    session.key(DELETE)?;
    session.look("eliminata")?;
    session.control(Z)?;
    session.look("annullato")?;
    session.drag_in("lettera.txt", "Viaggi", "trascinata")?;
    session.look("spostata")?;
    session.click_in(Role::Button, "Crea cartella")?;
    session.look("domanda-da-chiamare-foto")?;
    session.write("foto")?;
    session.look("nome")?;
    session.key(ENTER)?;
    session.key(F2)?;
    session.write("grafie")?;
    session.key(ENTER)?;
    session.look("rinominata")?;
    session.click_in(Role::NavigationItem, files::UNKNOWN)?;
    session.look("disco-sconosciuto")?;
    session.click_in(Role::Button, "Prepara il disco…")?;
    session.look("conferma")?;
    session.write("archivio")?;
    session.look("nome-del-disco")?;
    session.click_in(Role::Button, "Cancella e prepara")?;
    session.look("disco-pronto")?;
    session.click_in(Role::Button, "Crea cartella")?;
    session.look("cartella-da-creare")?;
    session.write("copie")?;
    session.key(ENTER)?;
    session.look("cartella-sul-disco")?;
    session.click_in(Role::NavigationItem, "Documenti")?;
    session.click_in(Role::ListItem, "bilancio.csv")?;
    session.look("bilancio-scelto")?;
    session.key(DELETE)?;
    session.look("nel-cestino")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Un'applicazione avvisa, e l'utente decide che cosa vedere. L'altra non ha il permesso.
fn mario_notifications(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "Appunti")?;
    session.look("aperta")?;
    session.key(TAB)?;
    session.write("spesa")?;
    session.key(ENTER)?;
    session.look("avviso")?;
    session.wait_banner()?;
    session.look("nella-barra")?;
    session.click(Part::Bar, "1 nuova")?;
    session.look("elenco")?;
    session.click(Part::Menu, "Silenzia")?;
    session.look("silenziata")?;
    session.click(Part::Menu, "Non disturbare")?;
    session.look("non-disturbare")?;
    session.key(ESCAPE)?;
    session.look("menu-chiuso")?;
    session.key(ENTER)?;
    session.look("senza-avviso")?;

    session.click(Part::Dock, "Ricette")?;
    session.look("senza-permesso")?;
    session.key(TAB)?;
    session.write("forno")?;
    session.key(ENTER)?;
    session.look("nessuna-notifica")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Rete, volume e Non disturbare con il mouse, mentre qualcuno scollega il cavo.
fn mario_controls(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Bar, "Controlli rapidi")?;
    session.look("controlli")?;
    session.set_cable(false)?;
    session.look("senza-cavo")?;
    session.set_cable(true)?;
    session.look("con-il-cavo")?;
    session.click(Part::Menu, "Volume")?;
    session.look("abbassato")?;
    session.click(Part::Menu, "Silenzioso")?;
    session.look("silenzioso")?;
    session.click(Part::Menu, "Non disturbare")?;
    session.look("non-disturbare")?;
    session.key(ESCAPE)?;
    session.look("chiusi")?;
    // Una riga nascosta si vede subito nell'anteprima, e poi nei controlli.
    session.call(Shortcut::Edit, "e")?;
    session.look("modifica")?;
    session.click(Part::Menu, "Controlli")?;
    session.look("anteprima")?;
    session.click(Part::Menu, "Versione del sistema")?;
    session.look("senza-versione")?;
    session.click(Part::Menu, "Fine")?;
    session.look("salvata")?;
    session.click(Part::Bar, "Controlli rapidi")?;
    session.look("controlli-ridotti")?;
    session.key(ESCAPE)?;
    session.look("richiusi")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Con la sola tastiera: il volume è del computer, e vale anche per chi arriva dopo.
fn anna_controls(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.call(Shortcut::Controls, "a")?;
    session.look("controlli")?;
    session.key(RIGHT)?;
    session.look("piu-forte")?;
    session.key(ESCAPE)?;
    session.look("chiusi")?;
    session.touch(Part::Bar, "Controlli rapidi")?;
    session.look("toccati")?;
    session.click(Part::Menu, "Impostazioni")?;
    session.look("impostazioni")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Assegna un'operazione a un gesto, la prova e sceglie un altro profilo.
fn mario_gestures(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.swipe()?;
    session.look("senza-effetto")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("impostazioni")?;
    session.click_in(Role::NavigationItem, GESTURES)?;
    session.look("gesti")?;
    session.point_in(Role::Slider, "Tempo del doppio clic")?;
    session.wheel(13)?;
    session.look("gesti-del-touchpad")?;
    session.click_in(Role::Button, "3 dita verso l'alto: Nessuna azione")?;
    session.look("scelta")?;
    session.click_in(Role::Radio, "Applicazioni")?;
    session.look("scelto")?;
    session.swipe()?;
    session.look("launcher")?;
    session.key(ESCAPE)?;
    session.look("launcher-chiuso")?;
    session.wheel(3)?;
    session.look("scelta-in-fondo")?;
    session.click_in(Role::Button, "Fatto")?;
    session.look("modificato")?;
    session.point_in(Role::Radio, "Standard")?;
    session.wheel(12)?;
    session.look("tempi")?;
    session.slide_in("Movimento tollerato", 0.4)?;
    session.look("movimento")?;
    // Una pagina aperta di nuovo comincia dall'alto.
    session.click_in(Role::NavigationItem, KEYBOARD)?;
    session.look("tastiera")?;
    session.click_in(Role::NavigationItem, GESTURES)?;
    session.look("di-nuovo-in-alto")?;
    // Salva le scelte, ne prova altre e torna alle proprie dopo aver visto che cosa cambia.
    session.click_in(Role::Button, SAVED_PROFILES)?;
    session.look("profili")?;
    session.click_in(Role::TextField, "Nome del profilo")?;
    session.look("nome-del-profilo")?;
    session.write("ufficio")?;
    session.key(ENTER)?;
    session.look("profilo-salvato")?;
    session.click_in(Role::Button, "Fatto")?;
    session.look("di-nuovo-i-gesti")?;
    session.click_in(Role::Radio, "macOS-like")?;
    session.look("altro-profilo")?;
    session.click_in(Role::Button, SAVED_PROFILES)?;
    session.look("elenco-dei-profili")?;
    session.click_in(Role::Button, "ufficio")?;
    session.look("differenze")?;
    session.click_in(Role::Button, "Usa questo profilo")?;
    session.look("profilo-usato")?;
    session.click_in(Role::Switch, "Scorrimento naturale")?;
    session.look("scorrimento")?;
    // Da qui il mouse deve percorrere il doppio: se la scelta non valesse, il puntatore arriverebbe altrove.
    session.slide_in("Velocità del puntatore", 0.09)?;
    session.look("puntatore-lento")?;
    session.line("velocita 50");
    session.slide_in("Tempo del doppio clic", 0.8)?;
    session.look("doppio-clic")?;
    session.click_slowly_in(Role::TextField, "Prova del doppio clic")?;
    session.look("parola")?;
    session.click_in(
        Role::Button,
        "Doppio clic sul titolo: Ingrandisci la finestra",
    )?;
    session.look("scelta-del-titolo")?;
    session.click_in(Role::Radio, "Riduci a icona")?;
    session.look("titolo-scelto")?;
    session.click_in(Role::Button, "Fatto")?;
    session.look("titolo-fatto")?;
    session.click_in(Role::NavigationItem, KEYBOARD)?;
    session.look("di-nuovo-la-tastiera")?;
    session.click_in(Role::NavigationItem, GESTURES)?;
    session.look("ancora-in-alto")?;
    session.point_in(Role::Radio, "Standard")?;
    session.wheel(3)?;
    session.look("dock-e-barra")?;
    session.click_in(Role::Button, "Pressione prolungata: Modifica disposizione")?;
    session.look("scelta-della-pressione")?;
    session.click_in(Role::Radio, "Applicazioni")?;
    session.look("pressione-scelta")?;
    session.click_in(Role::Button, "Fatto")?;
    session.look("pressione-fatta")?;
    session.point_in(Role::Radio, "Standard")?;
    session.wheel(3)?;
    session.look("di-nuovo-dock-e-barra")?;
    session.click_in(Role::Button, "Continuando a premere: Nessuna azione")?;
    session.look("scelta-del-secondo-grado")?;
    session.click_in(Role::Radio, "Notifiche")?;
    session.look("secondo-grado-scelto")?;
    session.hold(Part::Dock, "Ricette", &["primo-grado"])?;
    session.look("launcher-dalla-pressione")?;
    session.key(ESCAPE)?;
    session.look("dopo-il-primo-grado")?;
    session.hold(Part::Dock, "Ricette", &["ancora-il-primo", "secondo-grado"])?;
    session.key(ESCAPE)?;
    session.look("dopo-il-secondo-grado")?;
    session.hold_and_cancel(Part::Bar, session.name, "primo-sulla-barra")?;
    session.look("dopo-la-pressione")?;
    session.double_click_title()?;
    session.look("ridotta-dal-titolo")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Le scelte di mario non valgono per anna. Il profilo Standard torna con la tastiera.
fn anna_gestures(session: &mut Session) -> Outcome {
    // Quella scelta da mario non vale per gli altri.
    session.line("velocita 100");
    session.look("vuota")?;
    session.swipe()?;
    session.look("senza-effetto")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("impostazioni")?;
    session.click_in(Role::NavigationItem, GESTURES)?;
    session.look("gesti")?;
    session.click_in(Role::Button, SAVED_PROFILES)?;
    session.look("nessun-profilo")?;
    session.click_in(Role::Button, "Fatto")?;
    session.look("tornata-ai-gesti")?;
    session.point_in(Role::Slider, "Tempo del doppio clic")?;
    session.wheel(18)?;
    session.look("piu-in-basso")?;
    session.click_in(Role::Button, "3 dita verso l'alto: Nessuna azione")?;
    session.click_in(Role::Radio, "Notifiche")?;
    session.look("scelto")?;
    session.swipe()?;
    session.look("notifiche")?;
    session.key(ESCAPE)?;
    session.look("notifiche-chiuse")?;
    // Sulla finestra delle Impostazioni lo stesso gesto fa altro.
    session.click_in(Role::NavigationItem, KEYBOARD)?;
    session.look("tastiera")?;
    session.click_in(Role::NavigationItem, GESTURES)?;
    session.look("di-nuovo-i-gesti")?;
    session.point_in(Role::Slider, "Tempo del doppio clic")?;
    session.wheel(31)?;
    session.look("gesti-per-applicazione")?;
    session.click_in(Role::Button, "Scegli un'applicazione…")?;
    session.look("quale-applicazione")?;
    session.click_in(Role::Button, "Impostazioni")?;
    session.look("gesti-nelle-impostazioni")?;
    session.click_in(
        Role::Button,
        "3 dita verso l'alto: come altrove (Notifiche)",
    )?;
    session.look("scelta-nelle-impostazioni")?;
    session.click_in(Role::Radio, "Applicazioni")?;
    session.look("scelto-nelle-impostazioni")?;
    // Già in fondo: finché il gesto non è riconosciuto le dita fanno scorrere la pagina, più o meno secondo i tempi.
    session.wheel(12)?;
    // Lontano dalla finestra: dopo un tocco il mouse non evidenzia più ciò che ha sotto.
    session.point_at(60, 690)?;
    session.look("in-fondo")?;
    session.swipe_on_window()?;
    session.look("launcher-dalla-finestra")?;
    session.key(ESCAPE)?;
    session.look("launcher-chiuso")?;
    session.swipe()?;
    session.look("notifiche-dallo-sfondo")?;
    session.key(ESCAPE)?;
    session.look("di-nuovo-chiuse")?;
    session.restore_gestures()?;
    session.swipe_on_window()?;
    session.look("ripristinato-sulla-finestra")?;
    session.swipe()?;
    session.look("ripristinato")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Sposta il launcher su un'altra combinazione, dopo averne provata una già in uso.
fn mario_shortcuts(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("impostazioni")?;
    session.click_in(Role::NavigationItem, KEYBOARD)?;
    session.look("tastiera")?;
    session.click_in(Role::Radio, "Americana")?;
    session.look("tastiera-americana")?;
    session.click_in(Role::TextField, "Cerca")?;
    session.symbol()?;
    session.look("trattino")?;
    session.key(BACKSPACE)?;
    session.look("di-nuovo-la-tastiera")?;
    session.click_in(Role::Radio, "Greca")?;
    session.look("tastiera-greca")?;
    session.click_in(Role::TextField, "Cerca")?;
    session.type_with(&["g", "e", "i", "semicolon", "a"], "γειά")?;
    session.look("greco")?;
    for _ in "γειά".chars() {
        session.key(BACKSPACE)?;
    }
    session.look("greco-cancellato")?;
    session.switch_keyboard()?;
    session.write("a")?;
    session.look("lettere-latine")?;
    session.key(BACKSPACE)?;
    session.look("latine-cancellate")?;
    // Il pulsante della barra torna alla disposizione scelta.
    session.click(Part::Bar, "Americana")?;
    session.look("di-nuovo-greca")?;
    session.click_in(Role::Radio, "Ebraica")?;
    session.look("tastiera-ebraica")?;
    session.click_in(Role::TextField, "Cerca")?;
    session.type_with(&["a", "k", "u", "o"], "שלום")?;
    session.look("ebraico")?;
    // La freccia a destra torna verso l'inizio.
    session.key(RIGHT)?;
    session.look("ebraico-indietro")?;
    session.key(LEFT)?;
    session.look("ebraico-avanti")?;
    for _ in "שלום".chars() {
        session.key(BACKSPACE)?;
    }
    session.look("ebraico-cancellato")?;
    session.click_in(Role::Radio, "Araba")?;
    session.look("tastiera-araba")?;
    session.click_in(Role::TextField, "Cerca")?;
    // Il secondo tasto scrive due lettere.
    session.type_with(&["s", "b", "l"], "سلام")?;
    session.look("arabo")?;
    for _ in "سلام".chars() {
        session.key(BACKSPACE)?;
    }
    session.look("arabo-cancellato")?;
    session.click_in(Role::Radio, "Americana")?;
    session.look("di-nuovo-americana")?;
    session.click_in(Role::Button, "Applicazioni: Maiusc+Sistema+Spazio")?;
    session.look("scelta")?;
    session.click_in(Role::TextField, "Lettera o cifra")?;
    session.look("campo")?;
    session.write("b")?;
    session.look("tasto")?;
    session.key(ENTER)?;
    session.look("in-uso")?;
    session.click_in(Role::Radio, "Ctrl+Alt")?;
    session.look("tenuti")?;
    session.click_in(Role::Button, "Usa Ctrl+Alt+B")?;
    session.look("cambiata")?;
    // La nuova funziona subito, la precedente non fa più nulla.
    session.press_shortcut("maiusc+sistema+tasto:spazio", "meta_l shift spc")?;
    session.look("senza-effetto")?;
    session.press_shortcut("ctrl+alt+tasto:b", "ctrl alt b")?;
    session.look("launcher")?;
    session.key(ESCAPE)?;
    session.look("launcher-chiuso")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Le scorciatoie di mario non valgono per anna, che ne toglie una. Il menu dell'utente non la mostra più.
fn anna_shortcuts(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.press_shortcut("ctrl+alt+tasto:b", "ctrl alt b")?;
    session.look("senza-effetto")?;
    session.press_shortcut("maiusc+sistema+tasto:spazio", "meta_l shift spc")?;
    session.look("launcher")?;
    session.key(ESCAPE)?;
    session.look("launcher-chiuso")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("impostazioni")?;
    session.click_in(Role::NavigationItem, KEYBOARD)?;
    session.look("tastiera")?;
    session.touch_in(Role::Radio, "Spagnola")?;
    session.look("tastiera-spagnola")?;
    session.touch_in(Role::TextField, "Cerca")?;
    session.accented()?;
    session.look("accento")?;
    session.key(BACKSPACE)?;
    session.look("di-nuovo-la-tastiera")?;
    session.point_in(Role::Button, "Cerca: Sistema+F")?;
    session.wheel(4)?;
    session.look("scorciatoie")?;
    session.touch_in(Role::Button, "Impostazioni: Sistema+I")?;
    session.look("scelta")?;
    session.touch_in(Role::Button, "Togli la scorciatoia")?;
    session.look("tolta")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// L'orologio passa subito all'ora di Tokyo.
fn mario_zone(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("impostazioni")?;
    session.click_in(Role::NavigationItem, "Data e ora")?;
    session.look("data-e-ora")?;
    session.click_in(Role::TextField, "La tua password")?;
    session.look("password")?;
    session.write(services::MARIO)?;
    session.key(ENTER)?;
    session.look("modificabile")?;
    session.click_in(Role::Button, "Usa l'orologio del computer")?;
    session.look("orologio-del-computer")?;
    session.click_in(Role::TextField, "Giorno, come 28/12/2026")?;
    session.look("giorno")?;
    session.write("28 12 2026")?;
    session.look("giorno-scritto")?;
    session.click_in(Role::TextField, "Ora, come 14:05")?;
    session.look("ora")?;
    session.write("16 20")?;
    session.key(ENTER)?;
    session.look("regolata")?;
    session.point_in(Role::Button, "Regola")?;
    session.wheel(4)?;
    session.look("piu-in-basso")?;
    session.click_in(Role::TextField, PLACE)?;
    session.look("campo")?;
    session.write("giappone")?;
    session.look("trovata")?;
    session.click_in(Role::Radio, "Tokyo, Giappone")?;
    session.look("tokyo")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// La data regolata da mario vale anche per anna, il suo fuso orario no. Con l'aspetto automatico, dove è notte il tema diventa scuro.
fn anna_zone(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("impostazioni")?;
    session.click_in(Role::NavigationItem, "Data e ora")?;
    session.look("data-e-ora")?;
    session.click_in(Role::TextField, PLACE)?;
    session.look("campo")?;
    session.write("nuova zelanda")?;
    session.look("trovata")?;
    session.touch_in(Role::Radio, "Auckland, Nuova Zelanda")?;
    session.look("auckland")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

const NAME_SERVER: &str = "Indirizzo e nome del server, come 9.9.9.9 dns.esempio.it";
const TIME_SERVER: &str = "Server, come ora.esempio.it";

/// Sceglie da chi prendere l'ora.
fn follow(session: &mut Session, server: &str, name: &str) -> Outcome {
    session.click_in(Role::TextField, TIME_SERVER)?;
    session.look(&format!("{name}-campo"))?;
    session.control(A)?;
    session.write(server)?;
    session.key(ENTER)?;
    session.look(name)
}

/// Il server scelto prima della prova non risponde, e il computer funziona. Altri quattro non meritano fiducia, e la data non
/// cambia. L'ultimo la corregge.
fn mario_time(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("impostazioni")?;
    session.click_in(Role::NavigationItem, "Data e ora")?;
    session.look("senza-risposta")?;
    session.click_in(Role::TextField, "La tua password")?;
    session.look("password")?;
    session.write(services::MARIO)?;
    session.key(ENTER)?;
    session.look("modificabile")?;
    session.point_in(Role::Button, "Regola")?;
    session.wheel(4)?;
    session.look("piu-in-basso")?;
    follow(session, "altro.prova", "certificato-errato")?;
    follow(session, REVOKED, "certificato-revocato")?;
    follow(session, "negozio.prova", "risposta-alterata")?;
    follow(session, "banca.prova", "ora-assurda")?;
    follow(session, "tls.prova", "ora-giusta")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// L'ora è giusta per tutti. Chi non è un amministratore vede da dove viene, e non può cambiarlo.
fn anna_time(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("impostazioni")?;
    // Con il testo grande l'elenco non sta nella finestra.
    session.point_in(Role::NavigationItem, "VPN")?;
    session.wheel(2)?;
    session.look("elenco")?;
    session.click_in(Role::NavigationItem, "Data e ora")?;
    session.look("data-e-ora")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Il server dei nomi non è quello scelto: nessun nome si traduce, e quello dell'ora non si trova. Uno con il certificato
/// revocato non vale di più. Con quello giusto sì.
fn mario_names(session: &mut Session) -> Outcome {
    session.use_names("altro.prova");
    session.look("vuota")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("impostazioni")?;
    session.click_in(Role::NavigationItem, "Data e ora")?;
    session.look("data-e-ora")?;
    session.click_in(Role::TextField, "La tua password")?;
    session.look("password")?;
    session.write(services::MARIO)?;
    session.key(ENTER)?;
    session.look("modificabile")?;
    follow(session, "tls.prova", "senza-nomi")?;
    session.click_in(Role::Button, "Spegni")?;
    session.look("ora-spenta")?;
    session.click_in(Role::NavigationItem, "Rete")?;
    session.look("server-falso")?;
    session.click_in(Role::TextField, "La tua password")?;
    session.look("password-rete")?;
    session.write(services::MARIO)?;
    session.key(ENTER)?;
    session.look("rete-modificabile")?;
    session.click_in(Role::TextField, NAME_SERVER)?;
    session.look("campo")?;
    session.control(A)?;
    session.write(&format!("10.0.2.2 {REVOKED}"))?;
    session.key(ENTER)?;
    session.look("server-revocato")?;
    session.click_in(Role::TextField, NAME_SERVER)?;
    session.look("di-nuovo-campo")?;
    session.control(A)?;
    session.write("10.0.2.2 tls.prova")?;
    session.key(ENTER)?;
    session.look("cifrati")?;
    session.click_in(Role::NavigationItem, "Data e ora")?;
    session.look("di-nuovo-data-e-ora")?;
    session.click_in(Role::TextField, "La tua password")?;
    session.look("di-nuovo-password")?;
    session.write(services::MARIO)?;
    session.key(ENTER)?;
    session.look("di-nuovo-modificabile")?;
    follow(session, "tls.prova", "ora-giusta")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// La scelta vale per tutti.
fn anna_names(session: &mut Session) -> Outcome {
    session.use_names("tls.prova");
    session.look("vuota")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("impostazioni")?;
    session.click_in(Role::NavigationItem, "Rete")?;
    session.look("rete")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Ingrandisce tutto con il mouse: finestre, barra e dock cambiano insieme.
fn mario_zoom(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("impostazioni")?;
    session.click_in(Role::NavigationItem, "Schermi ed energia")?;
    session.look("schermi")?;
    session.click_in(Role::Radio, "125%")?;
    session.look("ingrandita")?;
    session.touch(Part::Bar, "Applicazioni")?;
    session.look("launcher")?;
    session.key(ESCAPE)?;
    session.look("launcher-chiuso")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Per anna tutto è come all'inizio. Al 200% questo schermo si ferma al 150%.
fn anna_zoom(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("impostazioni")?;
    session.click_in(Role::NavigationItem, "Schermi ed energia")?;
    session.look("schermi")?;
    session.touch_in(Role::Radio, "200%")?;
    session.look("ingrandita")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Modifica il dock con mouse e tocco: prova, annulla, conferma.
fn mario_layout(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click_secondary(Part::Dock, "Appunti")?;
    session.look("modifica")?;
    session.click(Part::Menu, "A sinistra")?;
    session.look("di-lato")?;
    session.click(Part::Menu, "Annulla modifica")?;
    session.look("annullata")?;
    session.click(Part::Menu, "A sinistra")?;
    session.click(Part::Menu, "Esci senza salvare")?;
    session.look("non-salvata")?;
    session.hold(Part::Dock, "Ricette", &["pressione"])?;
    session.click_at(SMALLER.0, SMALLER.1)?;
    session.look("piccolo")?;
    session.drag(Part::Dock, "Ricette", "Appunti", "riordinate")?;
    session.click(Part::Menu, "Fine")?;
    session.look("salvata")?;
    // Dalla barra si nascondono le sue parti e quelle del launcher.
    session.click_secondary(Part::Bar, "Finestre")?;
    session.look("barra")?;
    session.click(Part::Menu, "Data")?;
    session.click(Part::Menu, "Nome del sistema")?;
    session.look("barra-ridotta")?;
    session.click(Part::Menu, "Sposta Utente prima")?;
    session.look("barra-riordinata")?;
    session.click(Part::Menu, "In basso")?;
    session.look("barra-in-basso")?;
    session.click(Part::Menu, "Launcher")?;
    session.look("launcher")?;
    session.click(Part::Menu, "Applicazioni preferite")?;
    session.look("launcher-ridotto")?;
    session.click(Part::Menu, "Controlli")?;
    session.look("controlli")?;
    session.click(Part::Menu, "Sposta Non disturbare prima")?;
    session.click(Part::Menu, "Sposta Non disturbare prima")?;
    session.look("controlli-riordinati")?;
    session.click(Part::Menu, "Fine")?;
    session.look("tutto-salvato")?;
    session.click(Part::Bar, "Applicazioni")?;
    session.look("senza-preferite")?;
    session.key(ESCAPE)?;
    session.look("launcher-chiuso")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Le stesse modifiche con la sola tastiera e il testo al 150%. Parte dalla disposizione iniziale: quella di mario è sua.
fn anna_layout(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.call(Shortcut::Edit, "e")?;
    session.look("modifica")?;
    for _ in 0..6 {
        session.key(TAB)?;
    }
    session.key(ENTER)?;
    session.look("di-lato")?;
    session.key(TAB)?;
    session.key(RIGHT)?;
    session.look("grande")?;
    for _ in 0..7 {
        session.key(TAB)?;
    }
    session.look("fine")?;
    session.key(ENTER)?;
    session.look("salvata")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Il sistema avvisa di un'interruzione, e l'applicazione riparte dall'avviso. Con il testo al 150%.
fn anna_notifications(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "Ricette")?;
    session.look("aperta")?;
    session.key(TAB)?;
    session.interrupt()?;
    session.look("interrotta")?;
    session.click(Part::Banner, "Apri")?;
    session.look("riaperta")?;
    session.call(Shortcut::Notifications, "n")?;
    session.look("elenco-vuoto")?;
    session.key(ESCAPE)?;
    session.look("elenco-chiuso")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Con il mouse: volume, profilo, un evento spento, e un suono ascoltato a volume 50.
fn mario_sounds(session: &mut Session) -> Outcome {
    session.call(Shortcut::Settings, "i")?;
    session.look("aspetto")?;
    session.click_in(Role::NavigationItem, "Suoni")?;
    session.look("suoni")?;
    session.slide_in("Suoni di sistema", 0.42)?;
    session.look("volume")?;
    session.click_in(Role::Radio, "Completo")?;
    session.look("completo")?;
    session.wheel(20)?;
    session.look("rete")?;
    session.click_in(Role::Switch, "Connessione di rete ripristinata")?;
    session.look("rete-spenta")?;
    session.listen("Connessione di rete persa")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Con la tastiera, dal tema scuro. Un suono si può ascoltare anche con il profilo silenzioso.
fn anna_sounds(session: &mut Session) -> Outcome {
    const CONNECTED: &str = "Dispositivo USB collegato";
    session.call(Shortcut::Settings, "i")?;
    session.look("aspetto")?;
    // Il campo Cerca, che porta alla pagina.
    session.key(TAB)?;
    session.write("volume")?;
    session.key(ENTER)?;
    session.look("suoni")?;
    session.slide_in("Tutto il computer", 0.42)?;
    session.look("volume-del-computer")?;
    // L'altra scheda non suona in un file: `check_settings` controlla che questo suono manchi.
    session.click_in(Role::Radio, "Audio del computer (2)")?;
    session.look("altra-scheda")?;
    session.wheel(26)?;
    session.look("eventi")?;
    session.listen(CONNECTED)?;
    session.wheel(-26)?;
    session.look("di-nuovo-in-alto")?;
    session.click_in(Role::Radio, "Scelta automatica")?;
    session.look("prima-scheda")?;
    session.click_in(Role::Radio, "Silenzioso")?;
    session.wheel(26)?;
    session.look("dispositivi")?;
    session.listen(CONNECTED)?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Con il tocco e il testo grande. In silenzio non si sente nulla, e la pagina lo dice.
fn luca_sounds(session: &mut Session) -> Outcome {
    session.call(Shortcut::Settings, "i")?;
    session.look("aspetto")?;
    session.touch_in(Role::NavigationItem, "Suoni")?;
    session.look("suoni")?;
    session.touch_in(Role::Switch, "Silenzia i suoni di sistema")?;
    session.look("silenzio")?;
    session.point_in(Role::Switch, "Silenzia i suoni di sistema")?;
    session.wheel(20)?;
    session.look("eventi")?;
    session.touch_in(Role::Button, "Ascolta: Notifica ordinaria")?;
    session.look("non-si-sente")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Un file rovinato, poi uno buono: il suono scelto si sente al posto dell'originale.
fn mario_chooses(session: &mut Session) -> Outcome {
    const LOST: &str = "Usa un tuo file: Connessione di rete persa";
    session.call(Shortcut::Settings, "i")?;
    session.look("aspetto")?;
    session.click_in(Role::NavigationItem, "Suoni")?;
    session.look("suoni")?;
    session.point_in(Role::Radio, "Completo")?;
    session.wheel(20)?;
    session.look("rete")?;
    session.click_in(Role::Button, LOST)?;
    session.look("finestra")?;
    session.click_in(Role::ListItem, "Suoni")?;
    session.look("cartella")?;
    session.click_in(Role::ListItem, "rovinato.wav")?;
    session.look("scelto")?;
    session.click_in(Role::Button, "Scegli")?;
    session.look("non-va-bene")?;
    session.click_in(Role::Button, LOST)?;
    session.look("di-nuovo")?;
    session.click_in(Role::ListItem, "Suoni")?;
    session.look("di-nuovo-la-cartella")?;
    session.click_in(Role::ListItem, "campanello.wav")?;
    session.look("campanello")?;
    // Come un doppio clic.
    session.click_in(Role::ListItem, "campanello.wav")?;
    session.look("sostituito")?;
    session.listen("Connessione di rete persa")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Con la tastiera e il tocco. Rinuncia, poi esce mentre la finestra è aperta.
fn anna_chooses(session: &mut Session) -> Outcome {
    const FOUND: &str = "Usa un tuo file: Dispositivo USB collegato";
    session.call(Shortcut::Settings, "i")?;
    session.look("aspetto")?;
    session.touch_in(Role::NavigationItem, "Suoni")?;
    session.look("suoni")?;
    session.point_in(Role::Radio, "Scelta automatica: Audio del computer")?;
    session.wheel(28)?;
    session.look("dispositivi")?;
    // Dove la finestra che si apre non ha nulla: il mouse, anche fermo, evidenzia ciò che gli compare sotto.
    session.point_at(400, 690)?;
    session.touch_in(Role::Button, FOUND)?;
    session.look("finestra")?;
    session.touch_in(Role::TextField, "Cerca qui")?;
    session.look("campo")?;
    session.write("campan")?;
    session.look("trovato")?;
    session.touch_in(Role::Button, "Annulla")?;
    session.look("rinuncia")?;
    session.touch_in(Role::Button, FOUND)?;
    session.look("riaperta")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Con il profilo Completo: finestre, menu, volume e Cestino.
fn mario_hears(session: &mut Session) -> Outcome {
    session.has_stick = false;
    session.look("vuota")?;
    // Finisce il suono dell'accesso.
    session.line("pausa");
    session.click(Part::Dock, rusty_files::TITLE)?;
    session.look("documenti")?;
    session.line("pausa");
    session.click_in(Role::ListItem, "bilancio.csv")?;
    session.click_in(Role::Button, "Copia")?;
    session.click_in(Role::Button, "Incolla")?;
    session.look("copiato")?;
    session.line("pausa");
    session.click_in(Role::ListItem, "bilancio.csv")?;
    session.click_in(Role::Button, "Elimina")?;
    session.look("eliminato")?;
    session.line("pausa");
    session.click_in(Role::NavigationItem, "Cestino")?;
    session.click_in(Role::Button, "Svuota il Cestino")?;
    session.look("domanda")?;
    session.line("pausa");
    session.click_in(Role::Button, "Elimina per sempre")?;
    session.look("svuotato")?;
    session.line("pausa");
    session.click(Part::Bar, "Finestre")?;
    session.look("menu")?;
    session.line("pausa");
    session.key(ESCAPE)?;
    // Finché il menu è aperto la tastiera è sua, e le scorciatoie non riguardano la finestra.
    session.look("menu-chiuso")?;
    session.maximize()?;
    session.look("ingrandita")?;
    session.line("pausa");
    session.close_window()?;
    session.look("chiusa")?;
    session.line("pausa");
    session.click(Part::Bar, "Controlli rapidi")?;
    session.look("controlli")?;
    session.click(Part::Menu, "Volume")?;
    session.look("abbassato")?;
    session.line("pausa");
    // Al massimo il suono esce identico al file.
    session.key(END)?;
    session.look("al-massimo")?;
    session.line("pausa");
    session.key(ESCAPE)?;
    session.look("controlli-chiusi")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.line("pausa");
    session.click(Part::Menu, "Esci")
}

/// Con il profilo iniziale si sentono solo gli avvisi.
fn anna_hears(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "Appunti")?;
    session.look("aperta")?;
    session.line("pausa");
    session.key(TAB)?;
    session.write("spesa")?;
    session.key(ENTER)?;
    session.look("avviso")?;
    session.line("pausa");
    session.close_window()?;
    session.look("chiusa")?;
    session.click(Part::Dock, "Appunti")?;
    session.look("riaperta")?;
    session.key(TAB)?;
    session.interrupt()?;
    session.look("interrotta")?;
    session.line("pausa");
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Anteprime delle finestre accanto al dock. Le due applicazioni sono lo stesso programma, con lo stesso titolo.
fn mario_previews(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "Appunti")?;
    session.look("appunti")?;
    session.click(Part::Dock, "Ricette")?;
    session.look("insieme")?;
    session.minimize()?;
    session.look("ridotta")?;
    session.rest_on("Appunti")?;
    session.look("anteprima")?;
    // Da un'icona all'altra non si attende di nuovo.
    session.point_to(Part::Dock, "Ricette")?;
    session.look("anteprima-ridotta")?;
    session.point_to(Part::Peek, "Appunti")?;
    session.look("sul-pannello")?;
    session.click(Part::Peek, "Appunti")?;
    session.look("riaperta")?;
    session.rest_on("Appunti")?;
    session.look("di-nuovo-anteprima")?;
    session.point_at(640, 300)?;
    session.await_change()?;
    session.look("chiusa")?;
    // Dopo un clic sull'icona il pannello non copre la finestra.
    session.click(Part::Dock, "Appunti")?;
    session.line("riposa 1");
    session.look("dopo-il-clic")?;
    // Una finestra si chiude dalla sua anteprima.
    session.rest_on("Ricette")?;
    session.look("da-chiudere")?;
    session.click(Part::Peek, "Chiudi Appunti")?;
    session.look("chiusa-dal-pannello")?;
    // Con la tastiera, dal dock.
    session.call(Shortcut::Dock, "t")?;
    session.look("dock")?;
    session.key(UP)?;
    session.look("dalla-tastiera")?;
    session.key(TAB)?;
    session.look("sul-pulsante")?;
    session.key(ESCAPE)?;
    session.look("di-nuovo-nel-dock")?;
    session.key(UP)?;
    session.look("ancora-dalla-tastiera")?;
    session.key(ENTER)?;
    session.look("scelta-dalla-tastiera")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Accanto al dock laterale, una finestra di un altro desktop.
fn anna_previews(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "Appunti")?;
    session.look("appunti")?;
    session.next_desktop(true)?;
    session.look("secondo")?;
    session.click(Part::Dock, "Ricette")?;
    session.look("ricette")?;
    session.rest_on("Appunti")?;
    session.look("altro-desktop")?;
    session.click(Part::Peek, "Appunti")?;
    session.look("ritrovata")?;
    session.point_at(640, 300)?;
    session.call(Shortcut::Dock, "t")?;
    session.look("dock")?;
    session.key(UP)?;
    session.look("dock-appunti")?;
    session.key(RIGHT)?;
    session.look("dalla-tastiera")?;
    session.key(TAB)?;
    session.look("sul-pulsante")?;
    session.key(ENTER)?;
    session.look("chiusa-dalla-tastiera")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Le tre parti del dock: tutte le applicazioni, ciò che è aperto senza essere fissato, le finestre ridotte a icona e il
/// Cestino.
fn mario_dock(session: &mut Session) -> Outcome {
    session.has_stick = false;
    session.look("vuota")?;
    session.click(Part::Dock, rusty_files::TITLE)?;
    session.look("documenti")?;
    session.minimize()?;
    session.look("ridotta")?;
    session.click(Part::Dock, "Applicazioni")?;
    session.look("tutte")?;
    session.write("ric")?;
    session.look("trovata")?;
    session.click(Part::Menu, "Ricette")?;
    session.look("non-fissata")?;
    session.minimize()?;
    session.look("due-ridotte")?;
    session.point_to_minimized("Appunti")?;
    session.look("nome")?;
    session.click_minimized("Appunti")?;
    session.look("richiamata")?;
    // RustyFiles torna davanti, sul Cestino. La cartella di prima resta in un'altra scheda.
    session.click(Part::Dock, "Cestino")?;
    session.look("cestino-vuoto")?;
    session.click_in(Role::NavigationItem, "Documenti")?;
    session.click_in(Role::ListItem, "bilancio.csv")?;
    session.look("bilancio")?;
    session.click_in(Role::Button, "Elimina")?;
    session.look("eliminato")?;
    session.minimize()?;
    session.look("di-nuovo-ridotta")?;
    session.click(Part::Dock, "Cestino, non vuoto")?;
    session.look("cestino-pieno")?;
    session.click_in(Role::ListItem, "bilancio.csv")?;
    session.click_in(Role::Button, "Elimina per sempre")?;
    session.look("domanda")?;
    session.click_in(Role::Button, "Elimina per sempre")?;
    session.look("svuotato")?;
    // Un'applicazione entra nel dock dall'elenco, cambia posto, e ne esce restando aperta.
    session.click(Part::Dock, "Applicazioni")?;
    session.look("elenco-riaperto")?;
    let in_list = (Part::Menu, "Ricette");
    session.carry(in_list, Target::Place(300, 300), "in-viaggio")?;
    session.carry(in_list, Target::Dock("Appunti"), "sul-dock")?;
    session.look("fissata")?;
    session.key(ESCAPE)?;
    session.look("elenco-chiuso")?;
    let appunti = (Part::Dock, "Appunti");
    session.carry(appunti, Target::Dock(rusty_files::TITLE), "riordinata")?;
    session.look("prima")?;
    session.carry_and_cancel(appunti, Target::Place(480, 600), "fuori")?;
    let ricette = (Part::Dock, "Ricette");
    session.carry(ricette, Target::Place(480, 600), "tolta")?;
    session.look("solo-aperta")?;
    // Da RustyFiles: una cartella e un documento escono dalla finestra.
    session.click(Part::Dock, rusty_files::TITLE)?;
    session.look("rustyfiles")?;
    session.click_in(Role::NavigationItem, "Documenti")?;
    session.look("documenti-di-nuovo")?;
    session.carry_out("Viaggi", Target::Place(1220, 300), "cartella-in-viaggio")?;
    session.look("cartella-lasciata")?;
    session.carry_out(
        "Viaggi",
        Target::Dock(rusty_files::TITLE),
        "cartella-sul-dock",
    )?;
    session.look("cartella-fissata")?;
    session.carry_out("Ricette", Target::Dock("Viaggi"), "altra-cartella")?;
    session.look("due-cartelle")?;
    session.carry_out("lettera.txt", Target::Dock("Cestino"), "sul-cestino")?;
    session.look("lettera-nel-cestino")?;
    session.click(Part::Dock, "Viaggi")?;
    session.look("viaggi")?;
    let viaggi = (Part::Dock, "Viaggi");
    session.carry(viaggi, Target::Place(1220, 300), "cartella-fuori")?;
    session.look("cartella-tolta")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Il dock laterale con il testo al 150%, con il dito e con la tastiera.
/// Una finestra a schermo intero, con barra e dock richiamati dal bordo con il mouse e con la tastiera.
fn mario_full_screen(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "Appunti")?;
    session.look("appunti")?;
    session.full_screen_button()?;
    session.look("schermo-intero")?;
    session.point_at(640, 799)?;
    session.look("dock-dal-bordo")?;
    session.point_at(640, 600)?;
    session.look("dock-nascosto")?;
    session.point_at(500, 0)?;
    session.look("barra-dal-bordo")?;
    session.click(Part::Bar, "Finestre")?;
    session.look("menu")?;
    // Il menu tiene la barra dov'è.
    session.point_at(700, 500)?;
    session.look("menu-aperto")?;
    session.key(ESCAPE)?;
    session.look("menu-chiuso")?;
    // Sfiora il bordo e preme subito un comando lì vicino: la barra non deve mettersi in mezzo.
    session.pass_by(300, 1)?;
    session.click_at(300, 62)?;
    session.look("campo")?;
    session.write("intero")?;
    session.look("scritto")?;
    session.call(Shortcut::Dock, "t")?;
    session.look("dock-con-la-tastiera")?;
    session.key(ESCAPE)?;
    session.look("dock-lasciato")?;
    // Un'altra finestra davanti riporta barra e dock.
    session.point_at(640, 799)?;
    session.look("dock-di-nuovo")?;
    session.click(Part::Dock, "Ricette")?;
    session.look("ricette")?;
    session.next_window()?;
    session.look("di-nuovo-intero")?;
    session.point_at(500, 0)?;
    session.look("titolo")?;
    session.full_screen_button()?;
    session.look("come-prima")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Con il dito, il dock di lato e il testo grande. Il mouse non serve.
fn anna_full_screen(session: &mut Session) -> Outcome {
    // Il mouse è rimasto dov'era all'uscita di mario, e lì si aprirà un menu.
    session.point_at(640, 500)?;
    session.look("vuota")?;
    session.touch(Part::Dock, "Ricette")?;
    session.look("ricette")?;
    session.maximize()?;
    session.look("ingrandita")?;
    session.full_screen()?;
    session.look("schermo-intero")?;
    session.touch_at(3, 400)?;
    session.look("dock-dal-bordo")?;
    session.touch_at(700, 600)?;
    session.look("dock-nascosto")?;
    session.touch_at(700, 4)?;
    session.look("barra-dal-bordo")?;
    session.full_screen()?;
    session.look("ancora-ingrandita")?;
    session.full_screen()?;
    session.look("di-nuovo-intero")?;
    session.touch_at(700, 4)?;
    session.look("barra-di-nuovo")?;
    session.touch(Part::Bar, session.name)?;
    session.look("utente")?;
    session.touch(Part::Menu, "Spegni")
}

fn anna_dock(session: &mut Session) -> Outcome {
    session.has_stick = false;
    // Il mouse è rimasto dov'era all'uscita di mario: lì si aprirà RustyFiles.
    session.point_at(150, 700)?;
    session.look("vuota")?;
    session.touch(Part::Dock, "Applicazioni")?;
    session.look("tutte")?;
    session.touch(Part::Menu, "Ricette")?;
    session.look("ricette")?;
    session.minimize()?;
    session.look("ridotta")?;
    // Da un estremo del dock all'altro.
    session.call(Shortcut::Dock, "t")?;
    session.look("tastiera")?;
    session.key(LEFT)?;
    session.look("sul-cestino")?;
    session.key(LEFT)?;
    session.look("sulla-finestra")?;
    session.key(ENTER)?;
    session.look("richiamata")?;
    // Dall'elenco si trascina ciò che si è tenuto premuto, nel dock basta spostarlo.
    session.touch(Part::Dock, "Applicazioni")?;
    session.look("elenco-riaperto")?;
    let settings = (Part::Menu, "Impostazioni");
    session.carry_with_a_finger(settings, Target::Place(64, 205), "sul-dock")?;
    session.look("fissata")?;
    session.key(ESCAPE)?;
    session.look("elenco-chiuso")?;
    let appunti = (Part::Dock, "Appunti");
    session.carry_with_a_finger(appunti, Target::Place(700, 400), "tolta")?;
    session.look("senza-appunti")?;
    // RustyFiles si apre direttamente sul Cestino.
    session.touch(Part::Dock, "Cestino")?;
    session.look("cestino")?;
    // Con il dito, da una finestra.
    session.click_in(Role::NavigationItem, "Documenti")?;
    session.look("documenti")?;
    session.carry_out_with_a_finger("Viaggi", Target::Dock("Cestino"), "viaggi-sul-cestino")?;
    session.look("viaggi-nel-cestino")?;
    session.carry_out_with_a_finger("Ricette", Target::Dock("Applicazioni"), "cartella")?;
    session.look("cartella-fissata")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Due finestre in due desktop, spostate e ritrovate dal menu.
fn mario_desktops(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "Appunti")?;
    session.look("appunti")?;
    session.click(Part::Dock, "Ricette")?;
    session.look("insieme")?;
    // I pulsanti della finestra rispondono al puntatore. Lasciati altrove, non fanno nulla.
    session.point_title_button(1)?;
    session.look("riduci-indicato")?;
    session.point_title_button(0)?;
    session.hold_button(true)?;
    session.look("chiudi-premuto")?;
    session.point_at(640, 500)?;
    session.look("chiudi-lasciato")?;
    session.hold_button(false)?;
    session.click(Part::Bar, "Finestre")?;
    session.look("un-desktop")?;
    session.click(Part::Menu, "Sposta nel desktop seguente")?;
    session.look("spostata")?;
    session.click(Part::Bar, "Finestre")?;
    session.look("due-desktop")?;
    session.click(Part::Menu, "Desktop 1")?;
    session.look("primo")?;
    session.click(Part::Bar, "Finestre")?;
    session.look("altrove")?;
    session.click(Part::Menu, "Nuovo desktop")?;
    session.look("nuovo")?;
    session.click(Part::Bar, "Finestre")?;
    session.look("elenco")?;
    session.click(Part::Menu, "Panoramica")?;
    session.look("panoramica-vuota")?;
    session.click(Part::Menu, "Desktop 2")?;
    session.look("panoramica")?;
    session.click(Part::Menu, "Appunti")?;
    session.look("scelta")?;
    // Dal dock si torna alla finestra già aperta, ovunque sia.
    session.click(Part::Dock, "Ricette")?;
    session.look("ritrovata")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Desktop aperti e chiusi con la sola tastiera, con il testo al 150%.
fn anna_desktops(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.next_desktop(true)?;
    session.click(Part::Dock, "Appunti")?;
    session.look("aperta")?;
    session.next_desktop(true)?;
    session.look("secondo")?;
    session.next_desktop(false)?;
    session.look("ritorno")?;
    session.click(Part::Dock, "Ricette")?;
    session.look("insieme")?;
    session.call(Shortcut::Overview, "tab")?;
    session.look("panoramica")?;
    session.key(ESCAPE)?;
    session.look("panoramica-chiusa")?;
    session.call(Shortcut::Overview, "tab")?;
    session.look("panoramica-di-nuovo")?;
    for _ in 0..3 {
        session.key(TAB)?;
    }
    session.key(RIGHT)?;
    session.look("panoramica-destra")?;
    session.key(ENTER)?;
    session.look("scelta")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")
}

/// Finestre affiancate con la tastiera e trascinandole al bordo, accanto al dock laterale.
fn luca_desktops(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Dock, "Appunti")?;
    session.look("appunti")?;
    session.tile(Fill::LeftHalf)?;
    session.look("a-sinistra")?;
    session.click(Part::Dock, "Ricette")?;
    session.look("ricette")?;
    session.lift_window()?;
    session.point_at(1279, 400)?;
    session.look("posto-a-destra")?;
    session.drop_window()?;
    session.look("affiancate")?;
    // Trascinata via torna grande com'era, e in alto si ingrandisce.
    session.lift_window()?;
    session.point_at(700, 300)?;
    session.look("staccata")?;
    session.point_at(700, 0)?;
    session.look("posto-intero")?;
    session.drop_window()?;
    session.look("ingrandita")?;
    session.tile(Fill::RightHalf)?;
    session.look("di-nuovo-a-destra")?;
    // Ridotta a icona con la tastiera e con il suo pulsante, torna dalla panoramica e dal dock.
    session.minimize()?;
    session.look("ridotta")?;
    session.click(Part::Bar, "Finestre")?;
    session.look("elenco-ridotta")?;
    session.click(Part::Menu, "Panoramica")?;
    session.look("panoramica-ridotta")?;
    session.click(Part::Menu, "Appunti (ridotta a icona)")?;
    session.look("richiamata")?;
    session.minimize_button()?;
    session.look("ridotta-con-il-pulsante")?;
    session.click(Part::Dock, "Ricette")?;
    session.look("richiamata-dal-dock")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

/// Una sessione: utente, preferenze che `tools/nova-dev` scrive sul disco, azioni, uscita.
type Turn = (&'static str, &'static str, fn(&mut Session) -> Outcome, End);

const DESKTOP: [Turn; 3] = [
    ("mario", "", mario, End::LogOut),
    ("anna", COSMIC, anna, End::LogOut),
    ("luca", DEEP_BLUE, luca, End::LogOut),
];
const DOCUMENTS: [Turn; 3] = [
    ("mario", "", mario_documents, End::LogOut),
    ("anna", COSMIC, anna_documents, End::LogOut),
    ("luca", DEEP_BLUE, luca_documents, End::ShutDown),
];
const FINDER: [Turn; 3] = [
    ("mario", "", mario_finder, End::LogOut),
    ("anna", COSMIC, anna_finder, End::LogOut),
    ("luca", DEEP_BLUE, luca_finder, End::ShutDown),
];
const LAUNCHER: [Turn; 3] = [
    ("mario", "", mario_launcher, End::Restart),
    ("mario", "", mario_again, End::LogOut),
    ("anna", DEEP_BLUE, anna_launcher, End::ShutDown),
];

const UPDATES: [Turn; 3] = [
    ("mario", "", mario_updates, End::Restart),
    ("mario", "", mario_updated, End::LogOut),
    ("anna", DEEP_BLUE, anna_updates, End::ShutDown),
];

const SEARCHES: [Turn; 2] = [
    ("mario", "", mario_search, End::Restart),
    ("mario", "", mario_searched, End::ShutDown),
];

const PACKAGES: [Turn; 2] = [
    ("mario", "", mario_packages, End::LogOut),
    ("anna", DEEP_BLUE, anna_packages, End::ShutDown),
];

const ASSISTED: [Turn; 1] = [("mario", "", mario_assistant, End::ShutDown)];
const TIDIED: [Turn; 1] = [("mario", "", mario_tidy, End::ShutDown)];
const INTELLIGENCE: [Turn; 1] = [("mario", "", mario_intelligence, End::ShutDown)];

const CARDS: [Turn; 2] = [
    ("mario", "", mario_cards, End::LogOut),
    ("anna", DEEP_BLUE, anna_cards, End::ShutDown),
];

const SETTINGS: [Turn; 2] = [
    ("mario", "", mario_settings, End::LogOut),
    ("anna", GLASS, anna_settings, End::ShutDown),
];

const NETWORK: [Turn; 2] = [
    ("mario", "", mario_network, End::LogOut),
    ("anna", DEEP_BLUE, anna_network, End::ShutDown),
];

const VPNS: [Turn; 2] = [
    ("mario", "", mario_vpn, End::LogOut),
    ("anna", DEEP_BLUE, anna_vpn, End::ShutDown),
];

const WIRELESS: [Turn; 2] = [
    ("mario", "", mario_wifi, End::LogOut),
    ("anna", DEEP_BLUE, anna_wifi, End::ShutDown),
];

const COPIES: [Turn; 2] = [
    ("mario", "", mario_copies, End::LogOut),
    ("anna", DEEP_BLUE, anna_copies, End::ShutDown),
];

const RUSTY_FILES: [Turn; 2] = [
    ("mario", "", mario_files, End::LogOut),
    ("anna", DEEP_BLUE, anna_files, End::ShutDown),
];

const ADVICE: [Turn; 1] = [("mario", "", mario_advice, End::ShutDown)];
const MEASURES: [Turn; 2] = [
    ("mario", "", mario_monitor, End::LogOut),
    ("anna", DEEP_BLUE, anna_monitor, End::ShutDown),
];

const SHOTS: [Turn; 2] = [
    ("mario", "", mario_shot, End::LogOut),
    ("anna", DEEP_BLUE, anna_shot, End::ShutDown),
];

const SHELLS: [Turn; 2] = [
    ("mario", "", mario_shell, End::LogOut),
    ("anna", DEEP_BLUE, anna_shell, End::ShutDown),
];

const WRITINGS: [Turn; 1] = [("mario", "", mario_writings, End::ShutDown)];

const FULL_MEMORY: [Turn; 1] = [("mario", "", mario_full_memory, End::ShutDown)];

const TERMINALS: [Turn; 2] = [
    ("mario", "", mario_terminal, End::LogOut),
    ("anna", DEEP_BLUE, anna_terminal, End::ShutDown),
];

const LARGE_TOOLS: [Turn; 2] = [
    ("mario", "", mario_tools, End::LogOut),
    ("anna", DEEP_BLUE, anna_tools, End::ShutDown),
];

const SHORTCUTS: [Turn; 2] = [
    ("mario", "", mario_shortcuts, End::LogOut),
    ("anna", DEEP_BLUE, anna_shortcuts, End::ShutDown),
];

const ZONES: [Turn; 2] = [
    ("mario", "", mario_zone, End::LogOut),
    ("anna", "aspetto = automatico\n", anna_zone, End::ShutDown),
];

const NAMES: [Turn; 2] = [
    ("mario", "", mario_names, End::LogOut),
    ("anna", DEEP_BLUE, anna_names, End::ShutDown),
];

const TIMES: [Turn; 2] = [
    ("mario", "", mario_time, End::LogOut),
    ("anna", DEEP_BLUE, anna_time, End::ShutDown),
];

const ZOOMS: [Turn; 2] = [
    ("mario", "", mario_zoom, End::LogOut),
    ("anna", DEEP_BLUE, anna_zoom, End::ShutDown),
];

const PERMISSIONS: [Turn; 2] = [
    ("mario", "", mario_permissions, End::LogOut),
    ("anna", DEEP_BLUE, anna_permissions, End::ShutDown),
];

const NOTIFICATIONS: [Turn; 2] = [
    ("mario", "", mario_notifications, End::LogOut),
    ("anna", DEEP_BLUE, anna_notifications, End::ShutDown),
];

const CONTROLS: [Turn; 2] = [
    ("mario", "", mario_controls, End::LogOut),
    ("anna", DEEP_BLUE, anna_controls, End::ShutDown),
];

const LAYOUTS: [Turn; 2] = [
    ("mario", "", mario_layout, End::LogOut),
    ("anna", DEEP_BLUE, anna_layout, End::ShutDown),
];

const FULL_SCREENS: [Turn; 2] = [
    ("mario", "", mario_full_screen, End::LogOut),
    ("anna", SIDE, anna_full_screen, End::ShutDown),
];

const PREVIEWS: [Turn; 2] = [
    ("mario", "", mario_previews, End::LogOut),
    ("anna", COSMIC, anna_previews, End::ShutDown),
];

const DOCKS: [Turn; 2] = [
    ("mario", "", mario_dock, End::LogOut),
    ("anna", SIDE, anna_dock, End::ShutDown),
];

const VIRTUAL_DESKTOPS: [Turn; 3] = [
    ("mario", "", mario_desktops, End::LogOut),
    ("anna", DEEP_BLUE, anna_desktops, End::LogOut),
    ("luca", RIGHT_BUTTONS, luca_desktops, End::ShutDown),
];

/// Inizio del cursore della dimensione.
const SMALLER: (i32, i32) = (474, 258);

const GESTURE_CHOICES: [Turn; 2] = [
    ("mario", STILL, mario_gestures, End::LogOut),
    ("anna", DEEP_BLUE, anna_gestures, End::ShutDown),
];

/// Password di mario, di anna prima e dopo il primo accesso: le conosce anche `src/program.rs`.
const MARIO: &str = "cavallo batteria graffetta";
const ANNA: [&str; 2] = ["pioggia sul tetto", "sole in terrazza"];

/// Le applicazioni di prova, preferite di chi non ne ha scelte altre.
fn applications() -> Applications {
    let mut applications = Applications::default();
    for favorite in APPLICATIONS {
        applications.toggle_favorite(favorite);
    }
    applications
}

/// Il primo utente si crea, blocca lo schermo e lo ritrova bloccato dopo ogni guasto; poi entrano un'altra persona e
/// un ospite.
fn accesso(output: &Path) -> Outcome<String> {
    let mut mario = Session::start_at_login("prima", None, output.into())?;
    let session = &mut mario;
    session.look("benvenuto")?;
    session.write("mario")?;
    session.key(ENTER)?;
    session.look("nome")?;
    session.write(MARIO)?;
    session.key(ENTER)?;
    session.write("c")?;
    session.key(ENTER)?;
    session.look("diverse")?;
    session.key(BACKSPACE)?;
    session.write(MARIO)?;
    session.key(ENTER)?;

    session.enter("mario", Some(MARIO), "", applications())?;
    session.look("vuota")?;
    session.click(Part::Dock, "Appunti")?;
    session.look("aperta")?;
    session.click_at(640, 352)?;
    session.look("campo")?;
    session.write("riservato")?;
    session.look("scritta")?;
    session.lock()?;
    session.look("bloccata")?;
    session.click_guard("Tastiera: Italiana")?;
    session.look("tastiera-americana")?;
    // Dock, menu e scorciatoie non rispondono, e le lettere arrivano solo alla schermata.
    session.click_at(640, 750)?;
    session.click_at(60, 16)?;
    session.write("sbagliata")?;
    session.look("sbagliata")?;
    session.key(ENTER)?;
    session.look("errata")?;
    session.interrupt_graphics()?;
    session.look("dopo-il-guasto")?;
    session.interrupt_guard()?;
    session.look("altra-schermata")?;
    session.write(MARIO)?;
    session.key(ENTER)?;
    session.look("sbloccata")?;
    // Per la password era cambiata la disposizione: ora è di nuovo quella dell'utente.
    session.symbol()?;
    session.write("o")?;
    session.look("scrive-ancora")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Blocca")?;
    session.look("bloccata-dal-menu")?;
    session.write(MARIO)?;
    session.key(ENTER)?;
    session.look("di-nuovo")?;
    session.click(Part::Bar, session.name)?;
    session.look("uscita")?;
    session.click(Part::Menu, "Esci")?;
    let (mut actions, ..) = mario.end(End::LogOut)?;

    let mut anna = Session::start_at_login("seconda", Some(("anna", ANNA[0])), output.into())?;
    let session = &mut anna;
    session.look("accesso")?;
    session.write("anna")?;
    session.key(ENTER)?;
    session.look("nome")?;
    session.write(ANNA[0])?;
    session.key(ENTER)?;
    session.enter("anna", Some(ANNA[1]), DEEP_BLUE, applications())?;
    session.look("vuota")?;
    session.lock()?;
    session.look("bloccata")?;
    session.write(ANNA[1])?;
    session.key(ENTER)?;
    session.look("sbloccata")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")?;
    actions += &anna.end(End::LogOut)?.0;

    let mut guest = Session::start_at_login("terza", Some(("", "")), output.into())?;
    let session = &mut guest;
    session.look("accesso")?;
    session.click_guard("Ospite")?;
    // Su questo disco delle iniziali c'è solo Impostazioni.
    let mut applications = Applications::initial();
    applications.arrange(&["impostazioni".into()]);
    session.enter(GUEST, None, "", applications)?;
    session.look("vuota")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Esci")?;
    actions += &guest.end(End::LogOut)?.0;

    let mut last = Session::start_at_login("ultima", Some(("", "")), output.into())?;
    last.look("accesso")?;
    last.click_guard("Spegni")?;
    Ok(actions + &last.end_at_login()?)
}

/// Lo schermo si blocca da solo, e con la password tutto torna com'era.
fn inattivita(output: &Path) -> Outcome<String> {
    let mut mario = Session::start_at_login("prima", None, output.into())?;
    let session = &mut mario;
    session.look("benvenuto")?;
    session.write("mario")?;
    session.key(ENTER)?;
    session.look("nome")?;
    session.write(MARIO)?;
    session.key(ENTER)?;
    session.write(MARIO)?;
    session.key(ENTER)?;
    session.enter(
        "mario",
        Some(MARIO),
        "blocco-automatico = 1\nspegni-schermo = 1",
        applications(),
    )?;
    session.look("vuota")?;
    session.click(Part::Dock, "Appunti")?;
    session.look("aperta")?;
    session.rest()?;
    session.look("bloccata")?;
    session.write(MARIO)?;
    session.key(ENTER)?;
    session.look("sbloccata")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")?;
    Ok(mario.end(End::ShutDown)?.0)
}

/// Il computer si sospende due volte. Al risveglio lo schermo è bloccato, poi tutto è come prima: finestre, tastiera,
/// mouse, disco e rete.
fn sospensione(output: &Path) -> Outcome<String> {
    let mut mario = Session::start_at_login("prima", None, output.into())?;
    let session = &mut mario;
    session.look("benvenuto")?;
    session.write("mario")?;
    session.key(ENTER)?;
    session.look("nome")?;
    session.write(MARIO)?;
    session.key(ENTER)?;
    session.write(MARIO)?;
    session.key(ENTER)?;
    session.enter("mario", Some(MARIO), DEEP_BLUE, applications())?;
    session.look("vuota")?;
    session.has_stick = false;
    session.click(Part::Dock, "Appunti")?;
    session.look("aperta")?;
    session.click_at(640, 352)?;
    session.look("campo")?;
    session.write("prima")?;
    session.look("scritta")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Sospendi")?;
    // Lo risveglia tools/nova-dev, dopo aver controllato che sia sospeso.
    session.line("risveglia");
    session.look("bloccata")?;
    session.write(MARIO)?;
    session.key(ENTER)?;
    session.look("sbloccata")?;
    session.write(" e dopo")?;
    session.look("scrive-ancora")?;
    // Va letta dal disco.
    session.click(Part::Dock, "Ricette")?;
    session.look("dal-disco")?;
    session.click(Part::Bar, "Controlli rapidi")?;
    session.look("rete")?;
    session.key(ESCAPE)?;
    session.click(Part::Bar, session.name)?;
    session.look("di-nuovo-utente")?;
    session.click(Part::Menu, "Sospendi")?;
    session.line("risveglia");
    session.look("di-nuovo-bloccata")?;
    session.write(MARIO)?;
    session.key(ENTER)?;
    session.look("di-nuovo")?;
    session.click(Part::Bar, session.name)?;
    session.look("uscita")?;
    session.click(Part::Menu, "Spegni")?;
    Ok(mario.end(End::ShutDown)?.0)
}

/// Per chi legge a fatica o non vede: testo doppio, contrasto aumentato e lettore dello schermo.
const READER: &str = "aspetto = scuro\ntema-scuro = deep-blue\ncontrasto = aumentato\ntesto = 200%\n\
                      lettore-schermo = acceso";
/// Parola con cui la voce di prova si interrompe.
const SILENCE: &str = "guasto";

/// Solo tastiera e ascolto, compreso lo schermo bloccato e un'interruzione del lettore.
fn lettore(output: &Path) -> Outcome<String> {
    let mut mario = Session::start_at_login("prima", None, output.into())?;
    let session = &mut mario;
    session.look("benvenuto")?;
    session.write("mario")?;
    session.key(ENTER)?;
    session.look("nome")?;
    session.write(MARIO)?;
    session.key(ENTER)?;
    session.write(MARIO)?;
    session.key(ENTER)?;

    session.enter("mario", Some(MARIO), READER, applications())?;
    session.line("attendi Lettore dello schermo pronto");
    session.look("vuota")?;
    session.call(Shortcut::Launcher, "shift spc")?;
    session.look("launcher")?;
    session.write("app")?;
    session.key(ENTER)?;
    session.look("appunti")?;
    session.key(TAB)?;
    session.write("spesa")?;
    session.key(BACKSPACE)?;
    session.look("scritto")?;
    // I pulsanti della finestra hanno solo il mouse e le dita, quindi il loro nome si sente puntandoli.
    session.point_title_button(1)?;
    session.look("riduci")?;
    session.call(Shortcut::Settings, "i")?;
    session.look("impostazioni")?;
    for _ in 0..4 {
        session.key(TAB)?;
    }
    session.key(ENTER)?;
    session.look("gesti")?;

    // Dello schermo bloccato si sente solo la schermata di accesso, e mai la password.
    session.lock()?;
    session.look("bloccata")?;
    session.write(MARIO)?;
    session.key(ENTER)?;
    session.look("sbloccata")?;

    session.call(Shortcut::Launcher, "shift spc")?;
    session.look("cerca")?;
    session.write(SILENCE)?;
    // Il giro torna al campo, e la voce lo legge intero.
    for _ in 0..4 {
        session.key(TAB)?;
    }
    session.line("attendi Lettore dello schermo pronto");
    session.key(ESCAPE)?;
    session.call(Shortcut::Bar, "b")?;
    session.look("barra")?;
    session.key(ESCAPE)?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")?;
    Ok(mario.end(End::ShutDown)?.0)
}

/// Attesa della fine di una frase, più lunga di ognuna.
const PHRASE: &str = "riposa 10";

/// La voce del sistema. Le frasi da sentire per intero sono in `tools/nova-dev/src/sound.rs`.
/// Con `is_slow` c'è anche quella naturale, che non arriva mai in tempo: si devono sentire le stesse frasi.
fn voce(output: &Path, is_slow: bool) -> Outcome<String> {
    let mut mario = Session::start_at_login("prima", None, output.into())?;
    let session = &mut mario;
    session.look("benvenuto")?;
    // Prima dell'accesso nessuno ha ancora scelto il lettore.
    session.turn_reader_on()?;
    if is_slow {
        session.line("attendi-con-calma Voce naturale pronta");
    }
    session.line(PHRASE);
    session.write("mario")?;
    session.key(ENTER)?;
    session.look("nome")?;
    session.write(MARIO)?;
    session.key(ENTER)?;
    session.write(MARIO)?;
    session.key(ENTER)?;

    session.enter("mario", Some(MARIO), READER, applications())?;
    session.look("vuota")?;
    // Finisce il suono dell'accesso.
    session.line("pausa");
    session.call(Shortcut::Launcher, "shift spc")?;
    session.look("launcher")?;
    session.line(PHRASE);
    session.write("app")?;
    session.key(ENTER)?;
    session.look("appunti")?;
    session.key(TAB)?;
    session.line(PHRASE);
    session.lock()?;
    session.look("bloccata")?;
    session.line(PHRASE);
    session.write(MARIO)?;
    session.key(ENTER)?;
    session.look("sbloccata")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")?;
    let actions = mario.end(End::ShutDown)?.0;
    // Questa voce si sente: non scrive nel registro ciò che dice.
    let actions = actions
        .lines()
        .filter(|line| !line.starts_with("attendi Voce"));
    Ok(actions.collect::<Vec<_>>().join("\n"))
}

/// La voce naturale, che in emulazione impiega molto a preparare una frase.
fn voce_naturale(output: &Path) -> Outcome<String> {
    let mut mario = Session::start_at_login("prima", None, output.into())?;
    let session = &mut mario;
    session.is_natural_voice = true;
    session.look("benvenuto")?;
    session.write("mario")?;
    session.key(ENTER)?;
    session.look("nome")?;
    session.write(MARIO)?;
    session.key(ENTER)?;
    session.write(MARIO)?;
    session.key(ENTER)?;

    session.enter("mario", Some(MARIO), READER, applications())?;
    session.look("vuota")?;
    session.call(Shortcut::Launcher, "shift spc")?;
    session.look("launcher")?;
    session.write("app")?;
    session.key(ENTER)?;
    session.look("appunti")?;
    session.line("attendi-con-calma Voce naturale pronta");
    session.key(TAB)?;
    session.line("attendi-con-calma Voce naturale: prima frase");
    session.line(PHRASE);
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")?;
    let actions = mario.end(End::ShutDown)?.0;
    // Come in [`voce`].
    let actions = actions
        .lines()
        .filter(|line| !line.starts_with("attendi Voce:"));
    Ok(actions.collect::<Vec<_>>().join("\n"))
}

/// Pagina delle impostazioni.
const GESTURES: &str = "Interazione e gesti";
const COPIES_PAGE: &str = "Copie di sicurezza";
const SAVED_PROFILES: &str = "Profili salvati";
const KEYBOARD: &str = "Tastiera";
/// Campo della pagina "Data e ora".
const PLACE: &str = "Cerca una città o un Paese";

const SOUNDS: [Turn; 3] = [
    ("mario", "", mario_sounds, End::LogOut),
    ("anna", COSMIC, anna_sounds, End::LogOut),
    ("luca", DEEP_BLUE, luca_sounds, End::ShutDown),
];

const CHOICES_OF_FILES: [Turn; 2] = [
    ("mario", "", mario_chooses, End::LogOut),
    ("anna", DEEP_BLUE, anna_chooses, End::ShutDown),
];

const HEARD: [Turn; 2] = [
    ("mario", "", mario_hears, End::LogOut),
    ("anna", DEEP_BLUE, anna_hears, End::ShutDown),
];

/// Senza i suoni di avvio e spegnimento non c'è nulla da attendere.
fn mario_quiet(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Riavvia")?;
    session.line("attendi Riavvio del computer");
    session.line("puntatore-al-centro");
    Ok(())
}

/// I suoni sono accesi, ma il computer è in silenzio.
fn anna_quiet(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Bar, "Controlli rapidi")?;
    session.look("controlli")?;
    session.click(Part::Menu, "Silenzioso")?;
    session.look("silenzioso")?;
    session.key(ESCAPE)?;
    session.look("chiusi")?;
    session.click(Part::Bar, session.name)?;
    session.look("utente")?;
    session.click(Part::Menu, "Spegni")
}

const QUIET: [Turn; 3] = [
    ("mario", "", mario_quiet, End::Restart),
    ("mario", "", mario_leaves, End::LogOut),
    ("anna", DEEP_BLUE, anna_quiet, End::ShutDown),
];

fn mario_leaves(session: &mut Session) -> Outcome {
    session.look("dopo-il-riavvio")?;
    session.click(Part::Bar, session.name)?;
    session.look("uscita")?;
    session.click(Part::Menu, "Esci")
}

fn main() -> Outcome {
    let mut arguments = std::env::args().skip(1);
    let output = PathBuf::from(arguments.next().ok_or("manca la cartella")?);
    fs::create_dir_all(&output)?;
    let scenario = arguments.next();
    let (turns, favorites): (_, &[&str]) = match scenario.as_deref() {
        Some("accesso") => {
            let actions = accesso(&output)?;
            return Ok(fs::write(output.join("azioni.txt"), actions)?);
        }
        Some("installazione-guidata") => {
            let actions = setup::install(&output)?;
            return Ok(fs::write(output.join("azioni.txt"), actions)?);
        }
        Some("installazione-bios") => {
            let actions = setup::install_without_uefi(&output)?;
            return Ok(fs::write(output.join("azioni.txt"), actions)?);
        }
        Some("installazione-voce") => {
            let actions = setup::install_by_ear(&output)?;
            return Ok(fs::write(output.join("azioni.txt"), actions)?);
        }
        Some("installazione-cifrata") => {
            let actions = setup::install_encrypted(&output)?;
            return Ok(fs::write(output.join("azioni.txt"), actions)?);
        }
        Some("riparazione-guidata") => {
            let actions = setup::repair(&output, false)?;
            return Ok(fs::write(output.join("azioni.txt"), actions)?);
        }
        Some("riparazione-cifrata") => {
            let actions = setup::repair(&output, true)?;
            return Ok(fs::write(output.join("azioni.txt"), actions)?);
        }
        Some("lettore") => {
            let actions = lettore(&output)?;
            return Ok(fs::write(output.join("azioni.txt"), actions)?);
        }
        Some("voce") => {
            let actions = voce(&output, false)?;
            return Ok(fs::write(output.join("azioni.txt"), actions)?);
        }
        Some("voce-riserva") => {
            let actions = voce(&output, true)?;
            return Ok(fs::write(output.join("azioni.txt"), actions)?);
        }
        Some("voce-naturale") => {
            let actions = voce_naturale(&output)?;
            return Ok(fs::write(output.join("azioni.txt"), actions)?);
        }
        Some("sospensione-scrivania") => {
            let actions = sospensione(&output)?;
            return Ok(fs::write(output.join("azioni.txt"), actions)?);
        }
        Some("inattivita") => {
            let actions = inattivita(&output)?;
            return Ok(fs::write(output.join("azioni.txt"), actions)?);
        }
        Some("scrivania") => (DESKTOP.to_vec(), &APPLICATIONS),
        Some("ricerca-documenti") => (DOCUMENTS.to_vec(), &[FILES, PHOTOS]),
        Some("ricerca") => (FINDER.to_vec(), &["appunti"]),
        Some("launcher") => (LAUNCHER.to_vec(), &[]),
        Some("impostazioni") => (SETTINGS.to_vec(), &[]),
        Some("impostazioni-rete") => (NETWORK.to_vec(), &[]),
        Some("impostazioni-vpn") => (VPNS.to_vec(), &[]),
        Some("impostazioni-wifi") => (WIRELESS.to_vec(), &[]),
        Some("impostazioni-aggiornamenti") => (UPDATES.to_vec(), &[]),
        Some("impostazioni-ricerca") => (SEARCHES.to_vec(), &[]),
        Some("impostazioni-applicazioni") => (PACKAGES.to_vec(), &[]),
        Some("intelligenza") => (INTELLIGENCE.to_vec(), &[]),
        Some("assistente") => (ASSISTED.to_vec(), &[ASSISTANT, FILES]),
        Some("riordino") => (TIDIED.to_vec(), &[ASSISTANT, FILES]),
        Some("impostazioni-schede") => (CARDS.to_vec(), &[]),
        Some("impostazioni-copie") => (COPIES.to_vec(), &[]),
        Some("impostazioni-suoni") => (SOUNDS.to_vec(), &[]),
        Some("scelta-file") => (CHOICES_OF_FILES.to_vec(), &[]),
        Some("browser") => (BROWSING.to_vec(), &[BROWSER]),
        Some("browser-siti") => {
            browser::start_sites(false)?;
            (SITES.to_vec(), &[BROWSER])
        }
        Some("browser-video") => {
            browser::start_sites(false)?;
            (FILMS.to_vec(), &[BROWSER])
        }
        Some("browser-guasti") => (BROKEN_PAGES.to_vec(), &[BROWSER, APPLICATIONS[0]]),
        Some("browser-cronologia") => (REMEMBERED.to_vec(), &[BROWSER, APPLICATIONS[0]]),
        Some("browser-nome-nascosto") => {
            browser::start_sites(true)?;
            (HIDDEN.to_vec(), &[BROWSER, APPLICATIONS[0]])
        }
        Some("browser-veri") => {
            browser::reach_real_sites()?;
            (REAL_SITES.to_vec(), &[BROWSER])
        }
        Some("browser-password") => {
            browser::start_sites(false)?;
            (KEPT_PASSWORDS.to_vec(), &[BROWSER, VAULT])
        }
        Some("browser-memoria") => (SMALL_MEMORY.to_vec(), &[BROWSER, APPLICATIONS[0]]),
        Some("rustyfiles") => (RUSTY_FILES.to_vec(), &[FILES]),
        Some("scorciatoie") => (SHORTCUTS.to_vec(), &[]),
        Some("ingrandimento") => (ZOOMS.to_vec(), &[]),
        Some("ora-di-rete") => (TIMES.to_vec(), &[]),
        Some("nomi-cifrati") => (NAMES.to_vec(), &[]),
        Some("fuso-orario") => (ZONES.to_vec(), &[]),
        Some("primo-avvio") => (PERMISSIONS.to_vec(), &[APPLICATIONS[1]]),
        Some("monitor") => (MEASURES.to_vec(), &[MONITOR, APPLICATIONS[0]]),
        Some("rustydisks") => (REPAIRS.to_vec(), &[FILES, DISKS]),
        Some("consigli") => (ADVICE.to_vec(), &[TERMINAL, MONITOR]),
        Some("rustysecurity") => (PROTECTIONS.to_vec(), &[SECURITY, APPLICATIONS[0]]),
        Some("rustysecurity-protetto") => (PROTECTED.to_vec(), &[SECURITY, APPLICATIONS[0]]),
        Some("rustyphotos") => (PICTURES.to_vec(), &[FILES, PHOTOS]),
        Some("rustyvault") => (VAULTS.to_vec(), &[VAULT]),
        Some("rustyvault-copia") => (VAULT_COPIES.to_vec(), &[VAULT]),
        Some("rustystore") => (STORES.to_vec(), &[STORE]),
        Some("memoria-piena") => (FULL_MEMORY.to_vec(), &[SHOT, APPLICATIONS[0]]),
        Some("schermata") => (SHOTS.to_vec(), &[SHOT, APPLICATIONS[0]]),
        // Dopo la prova: l'immagine salvata, e lo schermo che doveva mostrare.
        Some("confronta") => {
            let [saved, name] = [arguments.next(), arguments.next()].map(Option::unwrap_or_default);
            let expected = output.join(format!("{name}.bgrx"));
            return shot::check(Path::new(&saved), &expected, arguments.next().as_deref());
        }
        Some("scritture-scrivania") => (WRITINGS.to_vec(), &[TERMINAL]),
        Some("shell-dal-vivo") => (SHELLS.to_vec(), &[TERMINAL]),
        Some("appunti-condivisi") => (
            vec![("mario", "", mario_shared_clipboard, End::ShutDown)],
            &[TERMINAL],
        ),
        Some("cronologia-appunti") => (CLIPBOARD_HISTORY.to_vec(), &[TERMINAL]),
        Some("terminale") => (TERMINALS.to_vec(), &[TOOLS]),
        Some("terminale-strumenti") => (LARGE_TOOLS.to_vec(), &[TOOLS]),
        Some("linux-finestre") => (LINUX.to_vec(), &[WINDOWS]),
        Some("trascinamento") => (
            vec![("mario", "", mario_exchange, End::ShutDown)],
            &[FILES, WINDOWS],
        ),
        Some("claude-code") => (
            vec![("mario", "", mario_claude_code, End::ShutDown)],
            &[CLAUDE_CODE],
        ),
        Some("wordcraft") => (
            vec![("mario", "", mario_wordcraft, End::ShutDown)],
            &["wordcraft"],
        ),
        Some("gridcraft") => (
            vec![("mario", "", mario_gridcraft, End::ShutDown)],
            &["gridcraft"],
        ),
        Some("deckcraft") => (
            vec![("mario", "", mario_deckcraft, End::ShutDown)],
            &["deckcraft"],
        ),
        Some("pdfcraft") => (
            vec![("mario", "", mario_pdfcraft, End::ShutDown)],
            &["pdfcraft"],
        ),
        Some("notepadrr") => (
            vec![("mario", "", mario_notepadrr, End::ShutDown)],
            &["notepadrr"],
        ),
        Some("rscode") => (
            vec![("mario", "", mario_rscode, End::ShutDown)],
            &["rscode"],
        ),
        Some("codium") => (
            vec![("mario", "", mario_codium, End::ShutDown)],
            &["codium"],
        ),
        Some("codium-git") => (
            vec![("mario", "", mario_code_work, End::ShutDown)],
            &["codium"],
        ),
        Some("brave") => (vec![("mario", "", mario_brave, End::ShutDown)], &["brave"]),
        Some(name) if let Some(craft) = CRAFTS[4..].iter().find(|craft| craft.0 == name) => (
            vec![("mario", "", mario_opens_craft, End::ShutDown)],
            std::slice::from_ref(&craft.0),
        ),
        Some("controlli") => (CONTROLS.to_vec(), &APPLICATIONS),
        Some("desktop") => (VIRTUAL_DESKTOPS.to_vec(), &APPLICATIONS),
        Some("disposizione") => (LAYOUTS.to_vec(), &APPLICATIONS),
        Some("anteprime") => (PREVIEWS.to_vec(), &APPLICATIONS),
        Some("schermo-intero") => (FULL_SCREENS.to_vec(), &APPLICATIONS),
        Some("dock") => (DOCKS.to_vec(), &[FILES, APPLICATIONS[0]]),
        Some("gesti") => (GESTURE_CHOICES.to_vec(), &APPLICATIONS),
        Some("notifiche") => (NOTIFICATIONS.to_vec(), &APPLICATIONS),
        Some("suoni-spenti") => (QUIET.to_vec(), &[]),
        Some("suoni-scrivania") => (HEARD.to_vec(), &[FILES, "appunti"]),
        _ => return Err("scenario sconosciuto".into()),
    };
    let mut actions = String::new();
    let mut last = None;
    // Prima della prova l'orologio è avanti di due ore: lo stesso valore è in `tools/nova-dev`, `DATE_CORRECTION`.
    let correction = if scenario.as_deref() == Some("fuso-orario") {
        120
    } else {
        0
    };
    let mut computer = match scenario.as_deref() {
        Some("impostazioni-aggiornamenti") => session::Computer::with_versions(),
        Some("rustysecurity-protetto") => session::Computer::with_secure_boot(),
        Some("impostazioni-ricerca") => session::Computer::with_search(),
        Some("ora-di-rete") => session::Computer::with_mute_time_server(),
        _ => session::Computer::new(correction),
    };
    for (name, preferences, script, end) in turns {
        let applications = match last.take() {
            Some((user, applications)) if user == name => applications,
            _ => {
                let mut applications = Applications::default();
                for favorite in favorites {
                    applications.toggle_favorite(favorite);
                }
                applications
            }
        };
        let mut session =
            Session::start(name, preferences, applications, computer, output.clone())?;
        script(&mut session)?;
        let (lines, applications, after) = session.end(end)?;
        actions += &lines;
        last = Some((name, applications));
        computer = after;
    }
    fs::write(output.join("azioni.txt"), actions)?;
    browser::write_visits(&output)
}
