use alloc::string::{String, ToString};
use alloc::{format, vec};

use nova_display_protocol::{KeyboardLayout, ThemeName};
use nova_interaction::{Button, Direction, Interaction, Operation, Target};
use nova_permissions::Owner;
use nova_theme::{
    Color, DockPlacement, DockSize, MinuteOfDay, Mode, Motion, TextScale, ThemeError, themes,
};

use crate::protocol::{Refusal, Reply, Request};
use crate::{
    Appearance, Applications, Component, Energy, Error, Folders, Gestures, Group, MAX_FAVORITES,
    MAX_FOLDERS, MAX_MUTED, MAX_RECENT, MAX_TEXT, Movable, NOON, Notifications, Order, Preferences,
    ProfileError, TimeZone, Transparency, Unplaced, appearance,
};

fn minute(hour: u8, minute: u8) -> MinuteOfDay {
    MinuteOfDay::new(hour, minute).unwrap()
}

fn unusual() -> Preferences {
    Preferences {
        light_theme: themes::PURE.id,
        dark_theme: themes::DEEP_BLUE.id,
        appearance: Appearance::Automatic,
        light_from: minute(6, 5),
        dark_from: minute(23, 59),
        accent: Some(Color::rgb(0x0a, 0x50, 0xc8)),
        increased_contrast: true,
        text_scale: TextScale::from_percent(135).unwrap(),
        motion: Motion::Reduced,
        transparency: Transparency::Off,
        dock: Some(DockPlacement::Side),
        dock_size: DockSize::from_percent(120).unwrap(),
        has_buttons_on_right: true,
        reads_aloud: true,
        lock_after: None,
        sleep_after: Some(30),
        time_zone: TimeZone::find("Asia/Kathmandu").unwrap(),
        zoom: 150,
        energy: Energy::Performance,
    }
}

#[test]
fn a_file_keeps_every_preference() {
    for preferences in [Preferences::default(), unusual()] {
        let text = preferences.to_string();
        assert!(text.len() <= MAX_TEXT, "{}", text.len());
        assert_eq!(Preferences::parse(&text), Ok(preferences), "{text}");
    }
}

#[test]
fn the_file_is_readable() {
    assert_eq!(
        unusual().to_string(),
        "versione = 1\n\
         tema-chiaro = pure\n\
         tema-scuro = deep-blue\n\
         aspetto = automatico\n\
         chiaro-dalle = 06:05\n\
         scuro-dalle = 23:59\n\
         colore = #0a50c8\n\
         contrasto = aumentato\n\
         testo = 135%\n\
         movimento = ridotto\n\
         trasparenza = spenta\n\
         dock = lato\n\
         dimensione-dock = 120%\n\
         pulsanti-finestre = destra\n\
         lettore-schermo = acceso\n\
         blocco-automatico = mai\n\
         spegni-schermo = 30\n\
         ingrandimento = 150%\n\
         fuso-orario = Asia/Kathmandu\n\
         energia = prestazioni\n"
    );
}

#[test]
fn efficiency_only_changes_an_automatic_transparency() {
    let start = Preferences::default();
    assert!(start.measures_transparency());
    let saving = start.changed("energia = efficienza").unwrap();
    assert_eq!(saving.energy, Energy::Efficiency);
    assert!(!saving.measures_transparency());
    let chosen = saving.changed("trasparenza = accesa").unwrap();
    assert!(chosen.theme(false).transparency);
    let fast = saving.changed("energia = prestazioni").unwrap();
    assert!(fast.measures_transparency());
    for (value, energy) in [
        ("giochi", Energy::Gaming),
        ("creativita", Energy::Creative),
        ("sviluppo", Energy::Development),
    ] {
        let line = format!("energia = {value}");
        let chosen = saving.changed(&line).unwrap();
        assert_eq!(chosen.energy, energy);
        assert!(chosen.measures_transparency());
        assert!(chosen.to_string().ends_with(&format!("{line}\n")));
    }
    assert_eq!(start.changed("energia = gaming"), Err(Error::Value));
}

#[test]
fn the_initial_time_zone_can_be_chosen_again() {
    assert!(TimeZone::all().any(|zone| zone == TimeZone::INITIAL));
}

#[test]
fn missing_and_newer_preferences_do_not_spoil_a_file() {
    let text = "# Scritto a mano\n\nversione = 1\naspetto=scuro\nfuturo = si\n";
    let expected = Preferences {
        appearance: Appearance::Dark,
        ..Preferences::default()
    };
    assert_eq!(Preferences::parse(text), Ok(expected));
}

#[test]
fn damaged_files_are_recognised() {
    let long = alloc::format!("versione = 1\n#{}", "a".repeat(MAX_TEXT));
    for (text, expected) in [
        ("", Error::Version),
        ("aspetto = scuro\n", Error::Version),
        ("versione = 2\n", Error::Version),
        ("versione = 1\naspetto", Error::Line),
        (
            "versione = 1\naspetto = scuro\naspetto = chiaro\n",
            Error::Line,
        ),
        ("versione = 1\naspetto = \n", Error::Value),
        (&long, Error::Length),
    ] {
        assert_eq!(Preferences::parse(text), Err(expected), "{text:?}");
    }
    // Un file interrotto in un punto qualsiasi non fa mai fermare il programma.
    let text = unusual().to_string();
    for end in 0..text.len() {
        let _ = Preferences::parse(&text[..end]);
    }
}

#[test]
fn changes_apply_together_or_not_at_all() {
    let start = Preferences::default();
    let changed = start.changed("tema-scuro = deep-blue\naspetto = scuro\n");
    let expected = Preferences {
        dark_theme: themes::DEEP_BLUE.id,
        appearance: Appearance::Dark,
        ..start
    };
    assert_eq!(changed, Ok(expected));
    for (text, error) in [
        ("aspetto = scuro\nsfondo = mare", Error::Name),
        ("versione = 1", Error::Name),
        ("tema-chiaro = assente", Error::Value),
        ("chiaro-dalle = 7:00", Error::Value),
        ("chiaro-dalle = 24:00", Error::Value),
        ("chiaro-dalle = +7:00", Error::Value),
        ("testo = 90%", Error::Value),
        ("testo = +150%", Error::Value),
        ("testo = 150", Error::Value),
        ("colore = #12345", Error::Value),
        ("colore = #+12345", Error::Value),
        ("colore = blu", Error::Value),
        ("fuso-orario = Europe/Atlantide", Error::Value),
    ] {
        assert_eq!(start.changed(text), Err(error), "{text}");
    }
    // Valori giusti presi da soli, che insieme non vanno.
    for text in [
        "chiaro-dalle = 19:00",
        "tema-chiaro = cosmic",
        "tema-scuro = pure",
    ] {
        assert!(
            matches!(start.changed(text), Err(Error::Theme(_))),
            "{text}"
        );
    }
    assert_eq!(
        start.changed("chiaro-dalle = 19:00"),
        Err(Error::Theme(ThemeError::EmptySchedule))
    );
}

#[test]
fn programs_draw_the_theme_of_the_system() {
    let mut choices = vec![Preferences::default(), unusual()];
    for (theme, look) in [
        ("cosmic", "automatico"),
        ("deep-blue", "scuro"),
        ("deep-blue", "chiaro"),
    ] {
        let text = alloc::format!("tema-scuro = {theme}\naspetto = {look}\n");
        choices.push(Preferences::default().changed(&text).unwrap());
    }
    for preferences in choices {
        for hour in 0..24 {
            for automatic in [false, true] {
                let (resolved, sent) = preferences.at(minute(hour, 30), automatic).unwrap();
                let received = appearance::resolve(&sent).unwrap();
                assert_eq!(received, resolved);
            }
        }
    }
}

#[test]
fn the_time_chooses_the_automatic_theme() {
    let preferences = Preferences::default()
        .changed("aspetto = automatico")
        .unwrap();
    for (time, mode) in [
        (minute(6, 59), Mode::Dark),
        (minute(7, 0), Mode::Light),
        (minute(18, 59), Mode::Light),
        (minute(19, 0), Mode::Dark),
        (minute(0, 0), Mode::Dark),
    ] {
        let (resolved, _) = preferences.at(time, false).unwrap();
        assert_eq!(resolved.theme.mode, mode, "{time:?}");
    }
}

#[test]
fn the_system_decides_only_the_automatic_transparency() {
    for (choice, expected) in [
        ("auto", [false, true]),
        ("accesa", [true, true]),
        ("spenta", [false, false]),
    ] {
        let text = alloc::format!("trasparenza = {choice}");
        let preferences = Preferences::default().changed(&text).unwrap();
        let used = [false, true].map(|automatic| {
            let (resolved, sent) = preferences.at(NOON, automatic).unwrap();
            assert_eq!(sent.is_transparent, resolved.theme.materials.window < 1.0);
            sent.is_transparent
        });
        assert_eq!(used, expected, "{choice}");
    }
}

#[test]
fn an_unknown_theme_keeps_its_brightness() {
    let (_, mut sent) = Preferences::default().at(NOON, false).unwrap();
    sent.theme = ThemeName::new("futuro").unwrap();
    assert_eq!(
        appearance::resolve(&sent).unwrap().theme.id,
        themes::PURE.id
    );
    sent.is_dark = true;
    let resolved = appearance::resolve(&sent).unwrap();
    assert_eq!(resolved.theme.mode, Mode::Dark);
}

#[test]
fn messages_survive_the_trip() {
    let long = "a".repeat(MAX_TEXT);
    let mut buffer = [0; MAX_TEXT];
    for request in [
        Request::Begin(Owner::Guest),
        Request::Begin(Owner::User(1000)),
        Request::Share(Owner::User(1000)),
        Request::Watch,
        Request::ReadOf(Owner::Guest),
        Request::Delete(1000),
        Request::Read,
        Request::Change("aspetto = scuro"),
        Request::Change(&long),
        Request::Renew,
    ] {
        let (kind, data) = request.encode(&mut buffer).unwrap();
        assert_eq!(Request::decode(kind, data), Some(request));
    }
    for reply in [
        Reply::Done,
        Reply::Shared,
        Reply::Text("versione = 1"),
        Reply::Refused(Refusal::Request),
        Reply::Refused(Refusal::Denied),
        Reply::Refused(Refusal::Invalid),
        Reply::Refused(Refusal::Full),
        Reply::Refused(Refusal::Unavailable),
    ] {
        let (kind, data) = reply.encode(&mut buffer).unwrap();
        assert_eq!(Reply::decode(kind, data), Some(reply));
    }
    let longer = String::from("a") + &long;
    assert_eq!(Request::Change(&longer).encode(&mut buffer), None);
    for (kind, data) in [
        (0, &[][..]),
        (1, &[1]),
        (3, &[0]),
        (10, &[]),
        (20, &[1]),
        (21, &[0xff]),
        (22, &[1]),
        (100, &[]),
    ] {
        assert_eq!(Request::decode(kind, data), None, "{kind}");
    }
    for (kind, data) in [(100, &[1][..]), (103, &[5]), (103, &[]), (1, &[])] {
        assert_eq!(Reply::decode(kind, data), None, "{kind}");
    }
}

#[test]
fn favorite_and_recent_applications_fit_in_a_message() {
    let name = |index: usize| alloc::format!("{index:0>32}");
    let mut applications = Applications::default();
    for index in 0..MAX_FAVORITES {
        assert!(applications.toggle_favorite(&name(index)));
    }
    assert!(!applications.toggle_favorite("altra"));
    for index in 0..MAX_RECENT + 3 {
        applications.launched(&name(index));
    }
    applications.launched(&name(5));
    let recent = [5, 8, 7, 6, 4, 3].map(name);
    assert_eq!(applications.recent(), recent);
    for component in Component::all() {
        applications.hidden.set(component, true);
    }
    applications.order.shift(Movable::User, false);
    applications.is_bar_low = true;
    let text = applications.to_string();
    assert!(text.len() <= MAX_TEXT, "{}", text.len());
    assert_eq!(Applications::parse(&text), Ok(applications.clone()));
    let request = Request::SaveApplications(&text);
    let mut buffer = [0; MAX_TEXT];
    let (kind, data) = request.encode(&mut buffer).unwrap();
    assert_eq!(Request::decode(kind, data), Some(request));

    assert!(applications.toggle_favorite(&name(0)));
    assert!(!applications.is_favorite(&name(0)));
    assert_eq!(applications.favorites()[0], name(1));
    applications.forget_recent();
    assert!(applications.recent().is_empty());
}

#[test]
fn the_initial_applications_can_be_saved_and_removed() {
    let mut applications = Applications::initial();
    assert_eq!(
        Applications::parse(&applications.to_string()),
        Ok(applications.clone())
    );
    assert!(applications.is_favorite("rustyfiles"));
    assert!(applications.toggle_favorite("rustyfiles"));
    let left = [
        "nova-browser",
        "rustystore",
        "rustyterminal",
        "impostazioni",
    ];
    assert_eq!(applications.favorites(), left);
}

#[test]
fn hidden_parts_of_the_desktop_are_kept() {
    let mut applications = Applications::initial();
    applications.hidden.set(Component::Date, true);
    applications.hidden.set(Component::Volume, true);
    applications.hidden.set(Component::Volume, false);
    let text = applications.to_string();
    assert!(text.ends_with("nascosto = data\n"), "{text}");
    let newer = alloc::format!("{text}nascosto = parte-futura\n");
    assert_eq!(Applications::parse(&newer), Ok(applications));
}

#[test]
fn wrong_application_lists_are_refused() {
    let parse = |lines: &str| Applications::parse(&alloc::format!("versione = 1\n{lines}"));
    let applications = parse("# mie\npreferita = files\nnovità = sì\nrecente = files").unwrap();
    assert_eq!(applications.favorites(), ["files"]);
    assert_eq!(applications.recent(), ["files"]);
    assert_eq!(parse("preferita = a\npreferita = a"), Err(Error::Line));
    assert_eq!(parse("preferita = ../a"), Err(Error::Value));
    assert_eq!(parse("preferita"), Err(Error::Line));
    assert_eq!(Applications::parse("preferita = a"), Err(Error::Version));
    let many: String = (0..=MAX_RECENT)
        .map(|index| alloc::format!("recente = a{index}\n"))
        .collect();
    assert_eq!(parse(&many), Err(Error::Line));
}

#[test]
fn notification_choices_fit_in_a_message() {
    let name = |index: usize| alloc::format!("{index:0>32}");
    let mut notifications = Notifications::default();
    notifications.is_quiet = true;
    notifications.announced = Some([u32::MAX; 3]);
    for index in 0..=MAX_MUTED {
        notifications.toggle_muted(&name(index));
    }
    // La prima ha ceduto il posto.
    assert!(!notifications.is_muted(&name(0)));
    assert!(notifications.is_muted(&name(1)) && notifications.is_muted(&name(MAX_MUTED)));
    let text = notifications.to_string();
    assert!(text.len() <= MAX_TEXT, "{}", text.len());
    assert_eq!(Notifications::parse(&text), Ok(notifications.clone()));
    let request = Request::SaveNotifications(&text);
    let mut buffer = [0; MAX_TEXT];
    let (kind, data) = request.encode(&mut buffer).unwrap();
    assert_eq!(Request::decode(kind, data), Some(request));

    notifications.toggle_muted(&name(1));
    assert!(!notifications.is_muted(&name(1)));
    let parse = |lines: &str| Notifications::parse(&alloc::format!("versione = 1\n{lines}"));
    assert_eq!(parse(""), Ok(Notifications::default()));
    assert_eq!(parse("domani = si"), Ok(Notifications::default()));
    let announced = parse("vista = 1.20.3").unwrap().announced;
    assert_eq!(announced, Some([1, 20, 3]));
    for value in ["1.2", "1.2.3.4", "1.2.x", ""] {
        assert!(parse(&alloc::format!("vista = {value}")).is_err());
    }
    assert_eq!(parse("non-disturbare = forse"), Err(Error::Value));
    assert_eq!(parse("silenziata = ../a"), Err(Error::Value));
    assert_eq!(parse("silenziata = a\nsilenziata = a"), Err(Error::Line));
    assert_eq!(
        parse("non-disturbare = attivo\nnon-disturbare = spento"),
        Err(Error::Line)
    );
}

#[test]
fn clicks_on_a_title_are_kept_until_another_profile_is_chosen() {
    let double = Interaction::click(Button::Left, 2);
    let middle = Interaction::click(Button::Middle, 1);
    let gestures = Gestures::default();
    assert_eq!(gestures.title_operation(double), Operation::MaximizeWindow);
    assert_eq!(gestures.title_operation(middle), Operation::Nothing);
    let changed = gestures
        .changed(&alloc::format!(
            "titolo = {double} nessuna\ntitolo = {middle} riduci-finestra"
        ))
        .unwrap();
    assert_eq!(changed.title_operation(double), Operation::Nothing);
    let text = changed.to_string();
    assert!(
        text.contains("titolo = doppio-clic:sinistro nessuna\n"),
        "{text}"
    );
    assert_eq!(Gestures::parse(&text), Ok(changed.clone()));
    assert_eq!(changed.changed("profilo = standard"), Ok(gestures));
    // Il clic sinistro e la chiusura non si assegnano.
    for wrong in [
        "clic:sinistro riduci-finestra",
        "clic:centrale chiudi-finestra",
        "clic:centrale",
    ] {
        let text = alloc::format!("titolo = {wrong}");
        assert_eq!(changed.changed(&text), Err(Error::Value), "{wrong}");
    }
}

#[test]
fn gesture_choices_fit_in_a_message() {
    let all: String = Gestures::swipes()
        .map(|gesture| alloc::format!("gesto = {gesture} finestre-applicazione\n"))
        .collect();
    let text = alloc::format!(
        "profilo = macos\nscorrimento-naturale = spento\ndoppio-clic = 3000\ndurate = 500%\nmovimento = 500%\n\
         solo-gesti-semplici = attivo\n{all}"
    );
    let gestures = Gestures::default().changed(&text).unwrap();
    assert!(gestures.is_customized() && !gestures.natural_scroll());
    let text = gestures.to_string();
    assert!(text.len() <= MAX_TEXT, "{}", text.len());
    assert_eq!(Gestures::parse(&text), Ok(gestures.clone()));
    let request = Request::ChangeGestures(&text);
    let mut buffer = [0; MAX_TEXT];
    let (kind, data) = request.encode(&mut buffer).unwrap();
    assert_eq!(Request::decode(kind, data), Some(request));
    // Un altro profilo toglie le modifiche, non le scelte di accessibilità.
    let standard = gestures.changed("profilo = standard").unwrap();
    assert_eq!(standard.assistance(), gestures.assistance());
    assert_eq!(
        standard.changed("durate = 100%\nmovimento = 100%\nsolo-gesti-semplici = spento"),
        Ok(Gestures::default())
    );
}

#[test]
fn a_gesture_can_differ_in_one_application() {
    let gesture = Interaction::swipe(3, Direction::Up);
    let initial = Gestures::default();
    let text = "gesto = swipe:3:su launcher\ngesto-in = rustyfiles swipe:3:su notifiche\n\
                gesto-in = rustyfiles swipe:3:giù nessuna\ngesto-in = editor swipe:3:su launcher";
    let changed = initial.changed(text).unwrap();
    assert_eq!(changed.applications(), [("rustyfiles", 2), ("editor", 1)]);
    assert_eq!(Gestures::parse(&changed.to_string()), Ok(changed.clone()));
    let engine = changed.engine().unwrap();
    for (application, expected) in [
        (Some("rustyfiles"), Operation::Notifications),
        (Some("rustyshot"), Operation::Launcher),
        (Some(""), Operation::Launcher),
        (None, Operation::Launcher),
    ] {
        let target = Target {
            application,
            context: None,
        };
        let found = engine.resolve(target, gesture).unwrap().operation;
        assert_eq!(found, expected, "{application:?}");
    }
    // Resta propria anche se altrove cambia, finché non si toglie.
    let changed = changed.changed("gesto = swipe:3:su cerca").unwrap();
    let own = changed.own_operation("editor", gesture);
    assert_eq!(own, Some(Operation::Launcher));
    let changed = changed.changed("gesto-in = editor swipe:3:su come-altrove");
    let changed = changed.unwrap();
    assert_eq!(changed.applications(), [("rustyfiles", 2)]);
    assert_eq!(changed.own_operation("editor", gesture), None);
    // Un altro profilo le toglie.
    let another = changed.changed("profilo = standard").unwrap();
    assert_eq!(another, initial);
    for wrong in [
        "editor swipe:3:su",
        "editor swipe:2:su launcher",
        "editor swipe:3:su elimina-definitivamente",
        "Editor swipe:3:su launcher",
        "../editor swipe:3:su launcher",
        " swipe:3:su launcher",
    ] {
        let text = alloc::format!("gesto-in = {wrong}");
        assert_eq!(initial.changed(&text), Err(Error::Value), "{wrong}");
    }
    let twice = "gesto-in = editor swipe:3:su cerca\ngesto-in = editor swipe:3:su launcher";
    assert_eq!(initial.changed(twice), Err(Error::Line));
}

#[test]
fn a_long_press_can_be_changed_or_turned_off() {
    let initial = Gestures::default();
    assert!(initial.presses().eq([(Operation::EditMode, 3000)]));
    assert!(!initial.to_string().contains("pressione ="));
    let text = "pressione = launcher\ntempo-pressione = 1500\ndurate = 200%";
    let changed = initial.changed(text).unwrap();
    assert!(changed.presses().eq([(Operation::Launcher, 3000)]));
    assert_eq!(Gestures::parse(&changed.to_string()), Ok(changed.clone()));
    let off = changed.changed("pressione = nessuna").unwrap();
    assert_eq!(off.presses().next(), None);
    // Il secondo grado segue sempre il primo, e può restare solo.
    let text = "pressione-lunga = notifiche\ntempo-pressione-lunga = 1000";
    let longer = changed.changed(text).unwrap();
    let both = [
        (Operation::Launcher, 3000),
        (Operation::Notifications, 5000),
    ];
    assert!(longer.presses().eq(both));
    assert_eq!(Gestures::parse(&longer.to_string()), Ok(longer.clone()));
    let alone = longer.changed("pressione = nessuna").unwrap();
    assert!(alone.presses().eq([(Operation::Notifications, 5000)]));
    for text in [
        "pressione-lunga = chiudi-finestra",
        "tempo-pressione-lunga = 100",
    ] {
        assert_eq!(initial.changed(text), Err(Error::Value), "{text}");
    }
    let again = changed.changed("profilo = standard").unwrap();
    assert_eq!(again.press_operation(), Operation::EditMode);
}

#[test]
fn the_keyboard_layout_outlives_a_new_preset() {
    let initial = Gestures::default();
    assert_eq!(initial.keyboard(), KeyboardLayout::Italian);
    assert!(!initial.to_string().contains("tastiera ="));
    let changed = initial.changed("tastiera = americana").unwrap();
    assert_eq!(Gestures::parse(&changed.to_string()), Ok(changed.clone()));
    let again = changed.changed("profilo = macos").unwrap();
    assert_eq!(again.keyboard(), KeyboardLayout::American);
    assert!(!again.is_customized());
    let unknown = initial.changed("tastiera = svedese");
    assert_eq!(unknown, Err(Error::Value));
}

#[test]
fn the_pointer_never_stops_following_the_mouse() {
    let initial = Gestures::default();
    let changed = initial.changed("velocita-puntatore = 50%").unwrap();
    assert_eq!(changed.pointer_speed(), 50);
    assert_eq!(Gestures::parse(&changed.to_string()), Ok(changed.clone()));
    assert_eq!(changed.to_profile(), initial.to_profile());
    for speed in ["0%", "24%", "301%", "50"] {
        let result = initial.changed(&format!("velocita-puntatore = {speed}"));
        assert_eq!(result, Err(Error::Value), "{speed}");
    }
}

#[test]
fn a_profile_leaves_personal_choices_alone() {
    let own = Gestures::default()
        .changed("durate = 200%\nsolo-gesti-semplici = attivo\ntastiera = americana")
        .unwrap();
    // Due operazioni si scambiano la combinazione: le righe valgono insieme.
    let text = "profilo = macos\ngesto = swipe:3:su launcher\ntitolo = clic:destro riduci\n\
                tasti = cerca sistema+tasto:i\ntasti = impostazioni sistema+tasto:spazio";
    let text = text.replace("riduci", Operation::MinimizeWindow.name());
    let other = Gestures::default().changed(&text).unwrap();
    let profile = other.to_profile();
    assert!(!profile.contains("durate"), "{profile}");
    assert!(!own.to_profile().contains("tastiera"));
    let used = own.with_profile(&profile).unwrap();
    assert_eq!(used.assistance(), own.assistance());
    assert_eq!(used.keyboard(), KeyboardLayout::American);
    assert_eq!(used.to_profile(), profile);
}

#[test]
fn an_unusable_profile_says_where() {
    let start = "# Da un amico\nversione = 1\n\nprofilo = standard\n";
    let whole = "tasti = launcher sistema+tasto:b\n";
    for (text, error) in [
        ("", ProfileError::Line(1)),
        ("profilo = standard", ProfileError::Line(1)),
        (&format!("{start}domani = si"), ProfileError::Line(5)),
        (&format!("{start}durate = 200%"), ProfileError::Line(5)),
        (&format!("{start}profilo = tocco"), ProfileError::Line(5)),
        (&format!("{start}gesto\n"), ProfileError::Line(5)),
        (&format!("{start}{whole}"), ProfileError::Whole),
        (&"#".repeat(MAX_TEXT + 1), ProfileError::Whole),
    ] {
        let result = Gestures::default().with_profile(text);
        assert_eq!(result, Err(error), "{text}");
    }
}

#[test]
fn unusable_gesture_choices_are_refused() {
    let choices = Gestures::default();
    for (text, error) in [
        ("profilo = altro", Error::Value),
        ("doppio-clic = 20", Error::Value),
        ("pressione = chiudi-finestra", Error::Value),
        ("tempo-pressione = 400", Error::Value),
        ("tempo-pressione = 10001", Error::Value),
        ("durate = 90%", Error::Value),
        ("durate = 100", Error::Value),
        // Un gesto non può eliminare per sempre, e i clic non si riassegnano da qui.
        ("gesto = swipe:3:su elimina-definitivamente", Error::Value),
        ("gesto = swipe:2:su launcher", Error::Value),
        ("gesto = clic:sinistro launcher", Error::Value),
        ("gesto = swipe:3:su", Error::Value),
        (
            "gesto = swipe:3:su launcher\ngesto = swipe:3:su cerca",
            Error::Line,
        ),
        // Le combinazioni delle applicazioni, quella riservata, e una già in uso.
        ("tasti = launcher ctrl+tasto:c", Error::Value),
        ("tasti = launcher tasto:f5", Error::Value),
        ("tasti = launcher ctrl+alt+tasto:canc", Error::Value),
        ("tasti = launcher sistema+tasto:b", Error::Value),
        ("tasti = launcher clic:destro", Error::Value),
        ("tasti = arresta sistema+tasto:k", Error::Value),
        ("tasti = launcher", Error::Value),
        (
            "tasti = launcher nessuna\ntasti = launcher nessuna",
            Error::Line,
        ),
        ("domani = si", Error::Name),
    ] {
        assert_eq!(choices.changed(text), Err(error), "{text}");
    }
    // In un file può essere di una versione più recente.
    assert_eq!(
        Gestures::parse("versione = 1\ndomani = si"),
        Ok(Gestures::default())
    );
    // Ciò che è uguale al profilo non è una modifica.
    let gesture = Gestures::swipes().next().unwrap();
    let same = alloc::format!("gesto = {gesture} {}", choices.operation(gesture).name());
    assert_eq!(choices.changed(&same), Ok(choices));
}

#[test]
fn shortcuts_can_be_changed_swapped_and_removed() {
    use nova_interaction::{Interaction, Operation, Target};
    let key = |text: &str| -> Interaction { text.parse().unwrap() };
    let initial = Gestures::default();
    let space = key("maiusc+sistema+tasto:spazio");
    assert_eq!(initial.shortcut(Operation::Launcher), Some(space));
    assert_eq!(initial.user_of(space), Some(Operation::Launcher));
    let resolve = |gestures: &Gestures, shortcut| {
        let engine = gestures.engine().unwrap();
        let found = engine.resolve(Target::default(), shortcut);
        found.map(|found| found.operation)
    };

    let moved = initial
        .changed("tasti = launcher ctrl+alt+tasto:k")
        .unwrap();
    assert!(moved.is_customized());
    // La precedente torna libera.
    assert_eq!(resolve(&moved, space), None);
    assert_eq!(
        resolve(&moved, key("ctrl+alt+tasto:k")),
        Some(Operation::Launcher)
    );
    assert_eq!(Gestures::parse(&moved.to_string()), Ok(moved.clone()));

    // Due operazioni si scambiano in una sola modifica.
    let swapped = initial
        .changed("tasti = barra sistema+tasto:t\ntasti = dock sistema+tasto:b")
        .unwrap();
    let top = key("sistema+tasto:b");
    assert_eq!(resolve(&swapped, top), Some(Operation::Dock));

    let removed = initial.changed("tasti = chiudi-finestra nessuna");
    let removed = removed.unwrap();
    assert_eq!(removed.shortcut(Operation::CloseWindow), None);
    assert_eq!(resolve(&removed, key("alt+tasto:f4")), None);

    // Quella iniziale si può sempre riprendere, anche se non sarebbe ammessa per un'altra operazione.
    let back = removed.changed("tasti = chiudi-finestra alt+tasto:f4");
    assert_eq!(back, Ok(initial.clone()));
    // Un altro profilo toglie anche queste.
    assert_eq!(moved.changed("profilo = standard"), Ok(initial));
}

/// La ricerca ha preso una combinazione che prima era del launcher, e il launcher una che era libera.
#[test]
fn choices_from_an_older_version_win_over_new_shortcuts() {
    use nova_interaction::{Interaction, Operation};
    let key = |text: &str| -> Interaction { text.parse().unwrap() };
    let space = key("sistema+tasto:spazio");
    let shift = key("maiusc+sistema+tasto:spazio");
    let old = "versione = 1\nprofilo = standard\ntasti = launcher ctrl+alt+tasto:k\n\
               tasti = impostazioni sistema+tasto:spazio\ntasti = dock maiusc+sistema+tasto:spazio\n";
    let own = Gestures::default();
    for gestures in [
        Gestures::parse(old).unwrap(),
        own.with_profile(old).unwrap(),
    ] {
        assert_eq!(gestures.user_of(space), Some(Operation::Settings));
        assert_eq!(gestures.user_of(shift), Some(Operation::Dock));
        let search = Some(key("sistema+tasto:f"));
        assert_eq!(gestures.shortcut(Operation::Search), search);
        assert_eq!(Gestures::parse(&gestures.to_string()), Ok(gestures));
    }
    let old = "versione = 1\ntasti = barra maiusc+sistema+tasto:spazio\n";
    let gestures = Gestures::parse(old).unwrap();
    assert_eq!(gestures.shortcut(Operation::Launcher), None);
    let search = key("ctrl+alt+tasto:r");
    assert_eq!(own.user_of(search), Some(Operation::Search));
    let old = "versione = 1\ntasti = launcher ctrl+alt+tasto:r\n";
    let gestures = Gestures::parse(old).unwrap();
    assert_eq!(gestures.user_of(search), Some(Operation::Launcher));
    let find = key("sistema+tasto:f");
    assert_eq!(gestures.shortcut(Operation::Search), Some(find));
    // La combinazione principale già data ad altro: resta quella con lo spazio, anche dopo averla riletta.
    let old = "versione = 1\ntasti = dock sistema+tasto:f\n";
    let gestures = Gestures::parse(old).unwrap();
    assert_eq!(gestures.user_of(find), Some(Operation::Dock));
    assert_eq!(gestures.shortcut(Operation::Search), Some(space));
    assert_eq!(Gestures::parse(&gestures.to_string()), Ok(gestures));
    // Chi sceglie ora viene avvisato, invece.
    let taken = own.changed("tasti = barra sistema+tasto:spazio");
    assert_eq!(taken, Err(Error::Value));
}

#[test]
fn too_many_choices_are_refused_whole() {
    let keys = |operations: &mut dyn Iterator<Item = _>| -> String {
        ('a'..)
            .zip(operations)
            .map(|(key, operation): (_, nova_interaction::Operation)| {
                alloc::format!("tasti = {} ctrl+alt+tasto:{key}\n", operation.name())
            })
            .collect()
    };
    // Tutte le scorciatoie, una riga per volta come fa la pagina delle Impostazioni.
    let mut gestures = Gestures::default();
    for line in keys(&mut Gestures::shortcuts()).lines() {
        gestures = gestures.changed(line).unwrap();
    }
    let text = gestures.to_string();
    assert!(text.len() <= MAX_TEXT, "{}", text.len());
    assert_eq!(Gestures::parse(&text), Ok(gestures.clone()));

    let mut result = Ok(gestures);
    for gesture in Gestures::swipes() {
        result = result.and_then(|gestures| {
            gestures.changed(&alloc::format!("gesto = {gesture} finestre-applicazione"))
        });
    }
    assert_eq!(result, Err(Error::Length));
}

#[test]
fn parts_keep_their_order_within_a_group() {
    let mut applications = Applications::default();
    let order = &mut applications.order;
    order.shift(Movable::Clock, false);
    assert_eq!(*order, Order::default());
    order.shift(Movable::User, false);
    order.shift(Movable::User, false);
    order.shift(Movable::Recent, false);
    let bar = [
        Movable::Clock,
        Movable::User,
        Movable::Controls,
        Movable::Notifications,
    ];
    assert!(order.of(Group::Bar).eq(bar));
    let text = applications.to_string();
    assert!(text.ends_with("ordine = oucn rp tvse\n"));
    assert_eq!(Applications::parse(&text), Ok(applications.clone()));
    applications.order.reset(Group::Bar);
    let recent = [Movable::Recent, Movable::Favorites];
    assert!(applications.order.of(Group::Launcher).eq(recent));
    assert!(
        applications
            .order
            .of(Group::Bar)
            .eq(Order::default().of(Group::Bar))
    );

    // Un nome sconosciuto o ripetuto si tralascia, e chi manca resta in fondo.
    let text = "versione = 1\nordine = zeet";
    let order = Applications::parse(text).unwrap().order;
    let controls = [
        Movable::Version,
        Movable::Network,
        Movable::Volume,
        Movable::Quiet,
    ];
    assert!(order.of(Group::Controls).eq(controls));
}

#[test]
fn folders_of_the_dock_never_leave_the_documents() {
    let mut folders = Folders::default();
    for path in ["Viaggi", "Foto/estate", "Ricette"] {
        folders.place(path, MAX_FOLDERS).unwrap();
    }
    assert_eq!(folders.paths(), ["Viaggi", "Foto/estate", "Ricette"]);
    folders.place("Ricette", 0).unwrap();
    folders.place("Ricette", 0).unwrap();
    folders.place("Viaggi", 3).unwrap();
    assert_eq!(folders.paths(), ["Ricette", "Foto/estate", "Viaggi"]);
    folders.remove(1);
    folders.remove(9);
    assert_eq!(folders.paths(), ["Ricette", "Viaggi"]);

    let too_long = "a".repeat(231);
    for path in [
        "", "..", "a/../b", "/etc", "a/", "./a", " a", "a ", "a\nb", &too_long,
    ] {
        assert_eq!(folders.place(path, 0), Err(Unplaced::Path), "{path}");
        let text = alloc::format!("versione = 1\ncartella = {path}\n");
        assert!(
            path.trim() != path || Folders::parse(&text).is_err(),
            "{path}"
        );
    }
    folders = Folders::default();
    for number in 0..MAX_FOLDERS {
        let path = alloc::format!("{number}{}", "è".repeat(114));
        folders.place(&path, MAX_FOLDERS).unwrap();
    }
    assert_eq!(folders.place("altra", 0), Err(Unplaced::Full));
    let text = folders.to_string();
    assert!(text.len() <= MAX_TEXT);
    assert_eq!(Folders::parse(&text), Ok(folders));
    let request = Request::SaveFolders(&text);
    let mut buffer = [0; MAX_TEXT];
    let (kind, data) = request.encode(&mut buffer).unwrap();
    assert_eq!(Request::decode(kind, data), Some(request));

    let parse = |lines: &str| Folders::parse(&alloc::format!("versione = 1\n{lines}"));
    assert_eq!(parse("domani = si"), Ok(Folders::default()));
    assert_eq!(parse("cartella = a\ncartella = a"), Err(Error::Line));
    assert_eq!(Folders::parse("cartella = a"), Err(Error::Version));
}
