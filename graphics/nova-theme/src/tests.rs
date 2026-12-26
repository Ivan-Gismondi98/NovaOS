use crate::*;

const NOON: MinuteOfDay = MinuteOfDay::new(12, 0).unwrap();
const NIGHT: MinuteOfDay = MinuteOfDay::new(23, 30).unwrap();

fn at(hour: u8, minute: u8) -> MinuteOfDay {
    MinuteOfDay::new(hour, minute).unwrap()
}

fn manager() -> ThemeManager<'static> {
    ThemeManager::new(themes::ALL, Preferences::default(), NOON).unwrap()
}

#[test]
fn contrast_matches_known_values() {
    assert!((Color::BLACK.contrast(Color::WHITE) - 21.0).abs() < 0.01);
    // Valore di riferimento noto: #767676 su bianco vale 4,54:1.
    let gray = Color::rgb(0x76, 0x76, 0x76);
    assert!((gray.contrast(Color::WHITE) - 4.54).abs() < 0.01);
}

#[test]
fn official_themes_are_valid_with_every_accessibility_option() {
    for dark in [themes::COSMIC.id, themes::DEEP_BLUE.id] {
        for appearance in [Appearance::Light, Appearance::Dark] {
            for (increased_contrast, transparency) in
                [(false, false), (false, true), (true, false), (true, true)]
            {
                let preferences = Preferences {
                    dark_theme: dark,
                    appearance,
                    increased_contrast,
                    transparency,
                    ..Preferences::default()
                };
                let resolved = preferences.resolve(themes::ALL, NOON).unwrap();
                let solid = resolved.theme.materials == resolved.theme.materials.solid();
                assert_eq!(solid, increased_contrast || !transparency);
            }
        }
    }
}

#[test]
fn every_accent_gets_a_readable_label() {
    for value in 0..=u8::MAX {
        for accent in [
            Color::rgb(value, value, value),
            Color::rgb(value, 0, 0),
            Color::rgb(0, value, 255),
            Color::rgb(255, value, 0),
        ] {
            let preferences = Preferences {
                accent: Some(accent),
                ..Preferences::default()
            };
            assert!(preferences.resolve(themes::ALL, NOON).is_ok(), "{accent:?}");
        }
    }
}

#[test]
fn changing_theme_publishes_one_revision() {
    let mut manager = manager();
    assert_eq!(manager.current().theme.id, themes::PURE.id);
    let dark = Preferences {
        appearance: Appearance::Dark,
        ..Preferences::default()
    };
    assert_eq!(manager.apply(dark, NOON), Ok(Change::Published(2)));
    assert_eq!(manager.current().theme.id, themes::COSMIC.id);
    assert_eq!(manager.apply(dark, NOON), Ok(Change::Unchanged));
    assert_eq!(manager.revision(), 2);
}

#[test]
fn a_rejected_theme_leaves_the_current_one() {
    let mut broken = themes::DEEP_BLUE;
    broken.id = ThemeId("broken");
    broken.colors.text = broken.colors.surface;
    let available = [themes::PURE, themes::COSMIC, broken];
    let mut manager = ThemeManager::new(&available, Preferences::default(), NOON).unwrap();
    let before = *manager.preferences();

    let unreadable = Preferences {
        dark_theme: broken.id,
        ..before
    };
    assert!(matches!(
        manager.apply(unreadable, NOON),
        Err(ThemeError::InsufficientContrast(ContrastFailure {
            foreground: "text",
            ..
        }))
    ));
    let unknown = Preferences {
        light_theme: ThemeId("missing"),
        ..before
    };
    assert_eq!(
        manager.apply(unknown, NOON),
        Err(ThemeError::UnknownTheme(ThemeId("missing")))
    );
    let swapped = Preferences {
        light_theme: themes::COSMIC.id,
        ..before
    };
    assert_eq!(
        manager.apply(swapped, NOON),
        Err(ThemeError::WrongMode {
            theme: themes::COSMIC.id,
            expected: Mode::Light
        })
    );
    assert_eq!(manager.preferences(), &before);
    assert_eq!(manager.current().theme.id, themes::PURE.id);
    assert_eq!(manager.revision(), 1);
}

#[test]
fn automatic_appearance_follows_the_clock() {
    let mut manager = manager();
    let automatic = |light_from, dark_from| Preferences {
        appearance: Appearance::Automatic {
            light_from,
            dark_from,
        },
        ..Preferences::default()
    };
    let day = automatic(at(7, 0), at(19, 0));
    assert_eq!(manager.apply(day, NOON), Ok(Change::Unchanged));
    for (now, mode) in [
        (at(6, 59), Mode::Dark),
        (at(7, 0), Mode::Light),
        (at(18, 59), Mode::Light),
        (at(19, 0), Mode::Dark),
    ] {
        manager.update_time(now).unwrap();
        assert_eq!(manager.current().theme.mode, mode, "{now:?}");
    }
    // Orario che attraversa la mezzanotte, per chi lavora di notte.
    manager
        .apply(automatic(at(20, 0), at(8, 0)), NIGHT)
        .unwrap();
    assert_eq!(manager.current().theme.mode, Mode::Light);
    assert_eq!(
        manager.apply(automatic(NOON, NOON), NOON),
        Err(ThemeError::EmptySchedule)
    );
}

#[test]
fn the_dock_choice_survives_a_theme_change() {
    let mut manager = manager();
    let dark = Preferences {
        appearance: Appearance::Dark,
        ..Preferences::default()
    };
    manager.apply(dark, NOON).unwrap();
    assert_eq!(manager.current().dock, DockPlacement::Side);
    let chosen = Preferences {
        dock: Some(DockPlacement::Bottom),
        ..dark
    };
    manager.apply(chosen, NOON).unwrap();
    assert_eq!(manager.current().dock, DockPlacement::Bottom);
    let light = Preferences {
        appearance: Appearance::Light,
        ..chosen
    };
    manager.apply(light, NOON).unwrap();
    assert_eq!(manager.current().dock, DockPlacement::Bottom);
}

#[test]
fn motion_preferences_limit_durations() {
    let slow = base::MOTION_SLOW;
    assert_eq!(Motion::Full.duration(slow, Effect::Movement), slow);
    assert_eq!(
        Motion::Reduced.duration(slow, Effect::Fade),
        base::MOTION_REDUCED
    );
    assert_eq!(
        Motion::Reduced.duration(slow, Effect::Movement),
        Milliseconds(0)
    );
    assert_eq!(Motion::Off.duration(slow, Effect::Fade), Milliseconds(0));
}

#[test]
fn easing_is_monotonic_and_reaches_both_ends() {
    for curve in [base::MOTION_ENTER, base::MOTION_EXIT] {
        assert_eq!(curve.progress(-1.0), 0.0);
        assert_eq!(curve.progress(2.0), 1.0);
        let mut previous = 0.0;
        for step in 0..=100_u8 {
            let value = curve.progress(f32::from(step) / 100.0);
            assert!(value >= previous - 1e-5);
            previous = value;
        }
    }
    let linear = CubicBezier::new(1.0 / 3.0, 1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0);
    assert!((linear.progress(0.3) - 0.3).abs() < 1e-3);
}

#[test]
fn text_scale_applies_to_size_and_line_height() {
    assert_eq!(TextScale::from_percent(99), None);
    assert_eq!(TextScale::from_percent(201), None);
    let preferences = Preferences {
        text_scale: TextScale::from_percent(200).unwrap(),
        ..Preferences::default()
    };
    let resolved = preferences.resolve(themes::ALL, NOON).unwrap();
    let body = resolved.text(base::TYPE_BODY);
    assert_eq!((body.size, body.line_height), (26.0, 36.0));
}
