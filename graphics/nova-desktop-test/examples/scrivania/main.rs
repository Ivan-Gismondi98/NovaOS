//! Usa su Linux la stessa scrivania, con le stesse regole delle finestre, e scrive le azioni e le immagini attese da uno
//! scenario: `scrivania -- <cartella> <scrivania, launcher o impostazioni>`.

#[path = "../../../nova-compositor/examples/comune/mod.rs"]
mod comune;
mod services;
mod session;

use std::fs;
use std::path::PathBuf;

use comune::Outcome;
use nova_desktop::{End, Part};
use nova_desktop_test::{DRAFT, FAULT, FAULTS};
use nova_display_protocol::Shortcut;
use nova_preferences::Applications;
use nova_ui::core::Role;
use session::{APPLICATIONS, Session};

const TAB: (u16, &str) = (0x2b, "tab");
const ENTER: (u16, &str) = (0x28, "ret");
const DOWN: (u16, &str) = (0x51, "down");
const ESCAPE: (u16, &str) = (0x29, "esc");

const COSMIC: &str = "aspetto = scuro\ntema-scuro = cosmic";
/// Accesa, invece di lasciar decidere al computer: le immagini attese non dipendono dalla sua velocità.
const GLASS: &str = "aspetto = scuro\ntema-scuro = cosmic\ntrasparenza = accesa";
const DEEP_BLUE: &str = "aspetto = scuro\ntema-scuro = deep-blue\ntesto = 150%";

/// Mouse, tastiera e tocco, poi le interruzioni.
fn mario(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.click(Part::Bar, "Finestre")?;
    session.look("nessuna-finestra")?;
    session.key(ESCAPE)?;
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
    session.key(DOWN)?;
    session.look("dock-con-la-tastiera")?;
    session.key(ESCAPE)?;
    session.maximize()?;
    session.look("ingrandita")?;

    // Un clic nel campo, poi il titolo che interrompe la scrivania.
    session.click_at(300, 130)?;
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
    session.key(TAB)?;
    session.key(TAB)?;
    session.key(ENTER)?;
    session.look("utente")?;
    // Dopo le Impostazioni.
    session.key(TAB)?;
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
    session.click(Part::Dock, "Applicazioni")?;
    session.look("recenti")?;
    session.click(Part::Menu, "Esci")
}

/// Il launcher con la sola tastiera e con il testo grande, poi lo spegnimento.
fn anna_launcher(session: &mut Session) -> Outcome {
    session.look("vuota")?;
    session.call(Shortcut::Launcher, "spc")?;
    session.look("launcher")?;
    session.write("zz")?;
    session.look("nessuna")?;
    session.key(ESCAPE)?;
    session.look("chiuso")?;
    session.touch(Part::Dock, "Applicazioni")?;
    session.look("toccato")?;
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

    session.click_in(Role::NavigationItem, "Applicazioni e permessi")?;
    session.look("permessi")?;
    session.click_in(Role::Switch, "Usare la rete")?;
    session.look("rete-concessa")?;
    session.click_in(Role::Switch, "Ascoltare dal microfono")?;
    session.click_in(Role::Switch, "Ascoltare dal microfono")?;
    session.look("microfono-negato")?;

    session.click_in(Role::TextField, "Cerca")?;
    session.write("vers")?;
    session.look("ricerca")?;
    session.key(ENTER)?;
    session.look("informazioni")?;
    session.click(Part::Bar, session.name)?;
    session.look("uscita")?;
    session.click(Part::Menu, "Esci")
}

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
const LAUNCHER: [Turn; 3] = [
    ("mario", "", mario_launcher, End::Restart),
    ("mario", "", mario_again, End::LogOut),
    ("anna", DEEP_BLUE, anna_launcher, End::ShutDown),
];

const SETTINGS: [Turn; 2] = [
    ("mario", "", mario_settings, End::LogOut),
    ("anna", GLASS, anna_settings, End::ShutDown),
];

fn main() -> Outcome {
    let mut arguments = std::env::args().skip(1);
    let output = PathBuf::from(arguments.next().ok_or("manca la cartella")?);
    let (turns, favorites): (_, &[&str]) = match arguments.next().as_deref() {
        Some("scrivania") => (DESKTOP.to_vec(), &APPLICATIONS),
        Some("launcher") => (LAUNCHER.to_vec(), &[]),
        Some("impostazioni") => (SETTINGS.to_vec(), &[]),
        _ => return Err("scenario sconosciuto".into()),
    };
    fs::create_dir_all(&output)?;
    let mut actions = String::new();
    let mut last = None;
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
        let mut session = Session::start(name, preferences, applications, output.clone())?;
        script(&mut session)?;
        let (lines, applications) = session.end(end)?;
        actions += &lines;
        last = Some((name, applications));
    }
    fs::write(output.join("azioni.txt"), actions)?;
    Ok(())
}
