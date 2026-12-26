use alloc::format;
use alloc::string::ToString;
use alloc::vec::Vec;

use crate::*;

const ALL_STAGES: [bool; HOLD_STAGES] = [true; HOLD_STAGES];
/// Come nel profilo Standard sulla Desktop Shell: i 10 secondi non hanno un'operazione.
const THREE_STAGES: [bool; HOLD_STAGES] = [true, true, true, false];
const NO_STAGES: [bool; HOLD_STAGES] = [false; HOLD_STAGES];
const HERE: Position = Position::new(100.0, 100.0);

fn pointer() -> PointerRecognizer {
    PointerRecognizer::new(Thresholds::default())
}

fn click(count: u8) -> Option<PointerEvent> {
    Some(PointerEvent::Click {
        button: Button::Left,
        count,
        position: HERE,
    })
}

fn click_at(pointer: &mut PointerRecognizer, now: Millis) -> Option<PointerEvent> {
    pointer.press(Button::Left, HERE, now, THREE_STAGES);
    pointer.release(Button::Left, HERE, now + 50)
}

/// Pressione di `duration` millisecondi senza chiamate intermedie.
fn hold_for(duration: Millis, stages: [bool; HOLD_STAGES]) -> Option<PointerEvent> {
    let mut pointer = pointer();
    pointer.press(Button::Left, HERE, 0, stages);
    pointer.release(Button::Left, HERE, duration)
}

fn hold(stage: u8) -> Option<PointerEvent> {
    Some(PointerEvent::Hold {
        stage,
        position: HERE,
    })
}

#[test]
fn clicks_are_immediate_and_counted() {
    let mut pointer = pointer();
    assert_eq!(click_at(&mut pointer, 0), click(1));
    assert_eq!(click_at(&mut pointer, 200), click(2));
    assert_eq!(click_at(&mut pointer, 400), click(3));
    assert_eq!(click_at(&mut pointer, 600), click(1));
    // Oltre l'intervallo si ricomincia.
    assert_eq!(click_at(&mut pointer, 1200), click(1));
}

#[test]
fn distant_clicks_are_not_a_double_click() {
    let mut pointer = pointer();
    assert_eq!(click_at(&mut pointer, 0), click(1));
    let far = Position::new(140.0, 100.0);
    pointer.press(Button::Left, far, 100, NO_STAGES);
    assert!(matches!(
        pointer.release(Button::Left, far, 150),
        Some(PointerEvent::Click { count: 1, .. })
    ));
}

#[test]
fn different_buttons_are_not_a_double_click() {
    let mut pointer = pointer();
    click_at(&mut pointer, 0);
    pointer.press(Button::Right, HERE, 100, ALL_STAGES);
    assert!(matches!(
        pointer.release(Button::Right, HERE, 5000),
        Some(PointerEvent::Click {
            button: Button::Right,
            count: 1,
            ..
        })
    ));
}

#[test]
fn a_hold_acts_on_release_with_the_reached_stage_only() {
    assert_eq!(hold_for(499, ALL_STAGES), click(1));
    assert_eq!(hold_for(500, ALL_STAGES), hold(1));
    assert_eq!(hold_for(1500, ALL_STAGES), hold(2));
    assert_eq!(hold_for(3500, ALL_STAGES), hold(3));
    // Un grado senza operazione non nasconde quello precedente.
    assert_eq!(hold_for(1500, [true, false, false, true]), hold(1));
    // Senza alcun grado resta un clic, per quanto lungo.
    assert_eq!(hold_for(20_000, NO_STAGES), click(1));
}

#[test]
fn the_last_stage_starts_by_itself_once() {
    let mut pointer = pointer();
    pointer.press(Button::Left, HERE, 0, THREE_STAGES);
    assert_eq!(pointer.deadline(), Some(3000));
    assert_eq!(pointer.tick(2999), None);
    let progress = pointer.hold(1500).unwrap();
    assert_eq!((progress.stage, progress.progress), (Some(2), 0.5));
    assert_eq!(pointer.tick(3000), hold(3));
    assert_eq!(pointer.tick(4000), None);
    assert_eq!(pointer.hold(4000), None);
    assert_eq!(pointer.release(Button::Left, HERE, 5000), None);
    assert_eq!(click_at(&mut pointer, 5100), click(1));
}

#[test]
fn small_movements_do_not_interrupt_a_hold() {
    let mut pointer = pointer();
    pointer.press(Button::Left, HERE, 0, THREE_STAGES);
    assert_eq!(pointer.moved(Position::new(104.0, 103.0), 400), None);
    assert!(matches!(
        pointer.release(Button::Left, HERE, 1200),
        Some(PointerEvent::Hold { stage: 2, .. })
    ));
}

#[test]
fn movement_turns_a_press_into_a_drag() {
    let mut pointer = pointer();
    let there = Position::new(130.0, 100.0);
    pointer.press(Button::Left, HERE, 0, THREE_STAGES);
    assert_eq!(
        pointer.moved(there, 700),
        Some(PointerEvent::DragStarted {
            origin: HERE,
            position: there
        })
    );
    assert_eq!(pointer.deadline(), None);
    assert_eq!(
        pointer.moved(HERE, 5000),
        Some(PointerEvent::DragMoved(HERE))
    );
    assert_eq!(
        pointer.release(Button::Left, HERE, 5100),
        Some(PointerEvent::DragEnded(HERE))
    );
}

#[test]
fn cancelling_prevents_any_action() {
    let mut pointer = pointer();
    pointer.press(Button::Left, HERE, 0, THREE_STAGES);
    assert_eq!(pointer.cancel(), None);
    assert_eq!(pointer.tick(9000), None);
    assert_eq!(pointer.release(Button::Left, HERE, 9000), None);

    pointer.press(Button::Left, HERE, 10_000, THREE_STAGES);
    pointer.moved(Position::new(200.0, 100.0), 10_100);
    assert_eq!(pointer.cancel(), Some(PointerEvent::DragCancelled));
}

#[test]
fn a_second_button_cancels_the_press() {
    let mut pointer = pointer();
    pointer.press(Button::Left, HERE, 0, THREE_STAGES);
    pointer.press(Button::Right, HERE, 100, THREE_STAGES);
    assert_eq!(pointer.release(Button::Right, HERE, 200), None);
    assert_eq!(pointer.release(Button::Left, HERE, 1500), None);
}

/// Appoggia le dita in fila, a 60 pixel l'una dall'altra.
fn touch(fingers: u8) -> (TouchRecognizer, Vec<Position>) {
    let mut recognizer = TouchRecognizer::new(Thresholds::default());
    let positions: Vec<_> = (0..fingers)
        .map(|index| Position::new(100.0 + 60.0 * f32::from(index), 300.0))
        .collect();
    for (id, position) in (0..).zip(&positions) {
        assert_eq!(recognizer.down(id, *position, Millis::from(id) * 10), None);
    }
    (recognizer, positions)
}

/// Sposta tutte le dita di `delta` in dieci passi e restituisce gli eventi.
fn slide(
    recognizer: &mut TouchRecognizer,
    positions: &mut [Position],
    delta: Position,
    start: Millis,
) -> Vec<TouchEvent> {
    let mut events = Vec::new();
    for step in 0..10 {
        for (id, position) in (0..).zip(positions.iter_mut()) {
            position.x += delta.x / 10.0;
            position.y += delta.y / 10.0;
            recognizer.moved(id, *position);
        }
        events.extend(recognizer.frame(start + step * 10));
    }
    events
}

#[test]
fn swipes_keep_their_fingers_and_direction() {
    for (fingers, delta, expected) in [
        (2, Position::new(0.0, -120.0), Direction::Up),
        (3, Position::new(-120.0, 20.0), Direction::Left),
        (4, Position::new(10.0, 120.0), Direction::Down),
        (5, Position::new(120.0, 0.0), Direction::Right),
    ] {
        let (mut recognizer, mut positions) = touch(fingers);
        let events = slide(&mut recognizer, &mut positions, delta, 200);
        assert!(
            matches!(
                events.first(),
                Some(TouchEvent::SwipeStarted { fingers: found, direction, .. })
                    if *found == fingers && *direction == expected
            ),
            "{events:?}"
        );
        assert_eq!(recognizer.up(0, 400), Some(TouchEvent::Ended));
        assert_eq!(recognizer.up(1, 410), None);
    }
}

#[test]
fn going_back_cancels_a_swipe() {
    let (mut recognizer, mut positions) = touch(3);
    slide(
        &mut recognizer,
        &mut positions,
        Position::new(-120.0, 0.0),
        200,
    );
    slide(
        &mut recognizer,
        &mut positions,
        Position::new(110.0, 0.0),
        400,
    );
    assert_eq!(recognizer.up(2, 600), Some(TouchEvent::Cancelled));
}

#[test]
fn the_number_of_fingers_is_decided_before_the_movement() {
    // Tre dita si muovono subito, la quarta arriva 30 ms dopo.
    let (mut recognizer, mut positions) = touch(3);
    for (id, position) in (0..).zip(positions.iter_mut()) {
        position.y -= 60.0;
        recognizer.moved(id, *position);
    }
    assert_eq!(recognizer.frame(40), None);
    positions.push(Position::new(280.0, 240.0));
    assert_eq!(recognizer.down(3, positions[3], 50), None);
    let events = slide(
        &mut recognizer,
        &mut positions,
        Position::new(0.0, -120.0),
        100,
    );
    assert!(matches!(
        events.first(),
        Some(TouchEvent::SwipeStarted { fingers: 4, .. })
    ));
}

#[test]
fn a_new_finger_does_not_change_a_running_gesture() {
    let (mut recognizer, mut positions) = touch(3);
    slide(
        &mut recognizer,
        &mut positions,
        Position::new(-100.0, 0.0),
        200,
    );
    assert_eq!(recognizer.down(9, Position::new(500.0, 500.0), 310), None);
    recognizer.moved(0, positions[0]);
    let event = recognizer.frame(320);
    assert!(matches!(
        event,
        Some(TouchEvent::SwipeMoved(offset)) if (offset.x + 100.0).abs() < 0.1
    ));
    assert_eq!(recognizer.up(9, 330), None);
}

#[test]
fn a_fast_swipe_with_close_fingers_is_not_a_pinch() {
    let (mut recognizer, positions) = touch(3);
    for (id, position) in (0..).zip(positions) {
        recognizer.moved(id, Position::new(position.x - 80.0, position.y));
    }
    let event = recognizer.frame(200);
    let left = Direction::Left;
    assert!(
        matches!(event, Some(TouchEvent::SwipeStarted { fingers: 3, direction, .. }) if direction == left),
        "{event:?}"
    );
}

#[test]
fn pinch_and_rotation_are_distinct() {
    let (mut recognizer, _) = touch(2);
    recognizer.moved(0, Position::new(85.0, 300.0));
    let event = recognizer.frame(200);
    assert!(
        matches!(event, Some(TouchEvent::PinchStarted { fingers: 2, scale }) if scale > 1.2),
        "{event:?}"
    );
    recognizer.moved(1, Position::new(205.0, 300.0));
    let event = recognizer.frame(220);
    assert!(matches!(event, Some(TouchEvent::PinchMoved(scale)) if (scale - 2.0).abs() < 0.001));

    // Le due dita girano attorno al loro centro, di 3 gradi alla volta.
    let (mut recognizer, _) = touch(2);
    let mut events = Vec::new();
    for step in 1..=10_u8 {
        let (sine, cosine) = sine_and_cosine(3.0 * f32::from(step));
        for (id, side) in [(0, -30.0), (1, 30.0)] {
            let position = Position::new(130.0 + side * cosine, 300.0 + side * sine);
            recognizer.moved(id, position);
        }
        events.extend(recognizer.frame(200 + u64::from(step) * 10));
    }
    assert!(matches!(events.first(), Some(TouchEvent::RotateStarted(_))));
    assert!(
        matches!(events.last(), Some(TouchEvent::RotateMoved(degrees)) if (degrees - 30.0).abs() < 0.5),
        "{events:?}"
    );
}

/// Seno e coseno con la serie di Taylor, sufficiente per angoli piccoli.
fn sine_and_cosine(degrees: f32) -> (f32, f32) {
    let x = degrees.to_radians();
    let square = x * x;
    (
        x * (1.0 - square / 6.0 * (1.0 - square / 20.0)),
        1.0 - square / 2.0 * (1.0 - square / 12.0),
    )
}

#[test]
fn short_touches_are_taps() {
    let (mut recognizer, _) = touch(3);
    assert_eq!(recognizer.up(0, 100), None);
    assert_eq!(recognizer.up(1, 110), None);
    assert!(matches!(
        recognizer.up(2, 120),
        Some(TouchEvent::Tap { fingers: 3, .. })
    ));
    let (mut recognizer, _) = touch(2);
    assert_eq!(recognizer.up(0, 100), None);
    assert_eq!(recognizer.up(1, 900), None);
}

#[test]
fn too_many_contacts_are_a_palm() {
    let (mut recognizer, mut positions) = touch(5);
    assert_eq!(recognizer.down(5, HERE, 60), None);
    let events = slide(
        &mut recognizer,
        &mut positions,
        Position::new(120.0, 0.0),
        200,
    );
    assert_eq!(events, []);
}

/// Sequenze casuali ma ripetibili: nessun errore e ogni gesto iniziato si conclude.
#[test]
fn random_sequences_always_finish() {
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = |limit: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % limit
    };
    let mut touch = TouchRecognizer::new(Thresholds::default());
    let mut pointer = pointer();
    let (mut now, mut gesture, mut drag) = (0, false, false);
    for _ in 0..200_000 {
        now += random(60);
        let position = Position::new(random(400) as f32, random(400) as f32);
        let id = random(7) as u32;
        let event = match random(12) {
            0..=2 => touch.down(id, position, now),
            3..=8 => {
                touch.moved(id, position);
                touch.frame(now)
            }
            9 | 10 => touch.up(id, now),
            _ => touch.cancel(),
        };
        match event {
            Some(
                TouchEvent::SwipeStarted { .. }
                | TouchEvent::PinchStarted { .. }
                | TouchEvent::RotateStarted(_),
            ) => {
                assert!(!gesture);
                gesture = true;
            }
            Some(TouchEvent::Ended | TouchEvent::Cancelled) => {
                assert!(gesture);
                gesture = false;
            }
            Some(
                TouchEvent::SwipeMoved(_) | TouchEvent::PinchMoved(_) | TouchEvent::RotateMoved(_),
            ) => assert!(gesture),
            Some(TouchEvent::Tap { .. }) => assert!(!gesture),
            None => {}
        }
        let event = match random(6) {
            0 => pointer.press(Button::Left, position, now, THREE_STAGES),
            1 => pointer.release(Button::Left, position, now),
            2 | 3 => pointer.moved(position, now),
            4 => pointer.tick(now),
            _ => pointer.cancel(),
        };
        match event {
            Some(PointerEvent::DragStarted { .. }) => {
                assert!(!drag);
                drag = true;
            }
            Some(PointerEvent::DragMoved(_)) => assert!(drag),
            Some(PointerEvent::DragEnded(_) | PointerEvent::DragCancelled) => {
                assert!(drag);
                drag = false;
            }
            Some(_) => assert!(!drag),
            None => {}
        }
    }
}

fn engine(preset: Preset, assistance: Assistance) -> Engine {
    Engine::new(preset.profile(), assistance).unwrap()
}

fn on(context: Context) -> Target<'static> {
    Target {
        application: None,
        context: Some(context),
    }
}

fn operation(engine: &Engine, target: Target<'_>, interaction: Interaction) -> Option<Operation> {
    engine
        .resolve(target, interaction)
        .map(|resolution| resolution.operation)
}

#[test]
fn presets_are_valid_and_reachable_without_gestures() {
    for preset in Preset::ALL {
        let profile = preset.profile();
        assert_eq!(profile.verify(), Ok(()), "{preset:?}");
        assert_eq!(profile.warnings(), [], "{preset:?}");
    }
}

#[test]
fn the_standard_profile_follows_the_specification() {
    let engine = engine(Preset::Standard, Assistance::default());
    let left = |count| Interaction::click(Button::Left, count);
    for (target, interaction, expected) in [
        (Context::Item, left(1), Some(Operation::Select)),
        (Context::Item, left(2), Some(Operation::Open)),
        (
            Context::Item,
            Interaction::Hold(1),
            Some(Operation::Preview),
        ),
        (
            Context::Item,
            Interaction::Hold(2),
            Some(Operation::ContextMenu),
        ),
        (
            Context::Item,
            Interaction::Hold(3),
            Some(Operation::SelectMany),
        ),
        (
            Context::Shell,
            Interaction::Hold(3),
            Some(Operation::EditMode),
        ),
        (Context::Content, Interaction::Hold(3), None),
        (Context::Shell, Interaction::Hold(4), None),
        (
            Context::Desktop,
            Interaction::swipe(2, Direction::Up),
            Some(Operation::Scroll),
        ),
        (
            Context::Desktop,
            Interaction::swipe(3, Direction::Left),
            Some(Operation::NextDesktop),
        ),
        (
            Context::Desktop,
            Interaction::swipe(4, Direction::Up),
            Some(Operation::WindowOverview),
        ),
        (Context::Content, Interaction::Pinch, Some(Operation::Zoom)),
    ] {
        assert_eq!(
            operation(&engine, on(target), interaction),
            expected,
            "{interaction} su {target:?}"
        );
    }
    assert_eq!(
        engine.hold_stages(on(Context::Shell)),
        [true, true, true, false]
    );
}

#[test]
fn the_most_specific_binding_wins() {
    let mut profile = Preset::Standard.profile();
    let middle = Interaction::click(Button::Middle, 1);
    let application = |context| Scope {
        application: Some("org.nova.files".into()),
        context,
    };
    for (scope, operation) in [
        (application(Some(Context::Item)), Operation::Open),
        (Scope::EVERYWHERE, Operation::Launcher),
        (application(None), Operation::Search),
        (Scope::context(Context::Item), Operation::Preview),
        (Scope::context(Context::Window), Operation::Nothing),
    ] {
        profile.assign(scope, middle, Some(operation));
    }
    assert!(profile.warnings().contains(&Warning::Hidden(middle)));
    let engine = Engine::new(profile, Assistance::default()).unwrap();
    let target = |application, context| Target {
        application,
        context,
    };
    let files = Some("org.nova.files");
    for (target, expected) in [
        (target(None, None), Some(Operation::Launcher)),
        (target(None, Some(Context::Item)), Some(Operation::Preview)),
        (target(files, None), Some(Operation::Search)),
        (target(files, Some(Context::Shell)), Some(Operation::Search)),
        (target(files, Some(Context::Item)), Some(Operation::Open)),
        // "Nessuna" disattiva l'associazione generale.
        (target(None, Some(Context::Window)), None),
    ] {
        assert_eq!(operation(&engine, target, middle), expected, "{target:?}");
    }
}

#[test]
fn opening_with_one_click_disables_the_double_click() {
    let mut profile = Preset::Standard.profile();
    let single = Interaction::click(Button::Left, 1);
    profile.assign(Scope::EVERYWHERE, single, Some(Operation::Open));
    assert_eq!(profile.warnings(), [Warning::IdleDoubleClick]);
    let engine = Engine::new(profile, Assistance::default()).unwrap();
    let target = on(Context::Item);
    assert_eq!(operation(&engine, target, single), Some(Operation::Open));
    let double = Interaction::click(Button::Left, 2);
    assert_eq!(operation(&engine, target, double), None);
}

#[test]
fn dangerous_or_ambiguous_profiles_are_rejected() {
    let shortcut = Interaction::shortcut(Modifiers::SYSTEM, Key::Character('x'));
    let double_right = Interaction::click(Button::Right, 2);
    let primary = Interaction::click(Button::Left, 1);
    for (interaction, operation, expected) in [
        (
            Interaction::Hold(4),
            Operation::EmptyTrash,
            Some(Problem::Destructive(
                Interaction::Hold(4),
                Operation::EmptyTrash,
            )),
        ),
        (
            double_right,
            Operation::DeletePermanently,
            Some(Problem::Destructive(
                double_right,
                Operation::DeletePermanently,
            )),
        ),
        (shortcut, Operation::EmptyTrash, None),
        (
            shortcut,
            Operation::Scroll,
            Some(Problem::NeedsMovement(shortcut, Operation::Scroll)),
        ),
        (
            Interaction::RESERVED[1],
            Operation::Launcher,
            Some(Problem::Reserved(Interaction::RESERVED[1])),
        ),
        (primary, Operation::ShutDown, Some(Problem::PrimaryClick)),
        (
            Interaction::Hold(5),
            Operation::Open,
            Some(Problem::Interaction(Interaction::Hold(5))),
        ),
        // Una lettera senza modificatori non si potrebbe più scrivere.
        (
            Interaction::shortcut(Modifiers::NONE, Key::Character('a')),
            Operation::Open,
            Some(Problem::Interaction(Interaction::shortcut(
                Modifiers::NONE,
                Key::Character('a'),
            ))),
        ),
    ] {
        let mut profile = Preset::Standard.profile();
        profile.assign(Scope::EVERYWHERE, interaction, Some(operation));
        assert_eq!(profile.verify().err(), expected, "{interaction}");
    }

    let mut profile = Preset::Standard.profile();
    profile.bindings.push(profile.bindings[0].clone());
    assert_eq!(profile.verify(), Err(Problem::Conflict(primary)));

    let mut profile = Preset::Standard.profile();
    profile.assign(Scope::EVERYWHERE, primary, None);
    assert_eq!(profile.verify(), Err(Problem::PrimaryClick));

    let mut profile = Preset::Standard.profile();
    profile.thresholds.hold = [500, 400, 3000, 10_000];
    assert_eq!(profile.verify(), Err(Problem::Threshold("pressione")));
}

#[test]
fn sensitive_operations_need_a_confirmation() {
    let mut profile = Preset::Standard.profile();
    profile.assign(
        Scope::EVERYWHERE,
        Interaction::Hold(4),
        Some(Operation::ShutDown),
    );
    assert_eq!(
        profile.warnings(),
        [Warning::NoAlternative(Operation::ShutDown)]
    );
    let engine = Engine::new(profile, Assistance::default()).unwrap();
    let resolution = engine.resolve(Target::default(), Interaction::Hold(4));
    assert!(resolution.is_some_and(|resolution| resolution.confirm));
    let click = engine.resolve(Target::default(), Interaction::click(Button::Left, 1));
    assert!(click.is_some_and(|resolution| !resolution.confirm));
}

#[test]
fn accessibility_rules_override_the_profile() {
    let assistance = Assistance {
        time_percent: 200,
        movement_percent: 300,
        simple_only: true,
    };
    let engine = engine(Preset::Standard, assistance);
    let limits = engine.thresholds();
    assert_eq!(limits.hold, [1000, 2000, 6000, 20_000]);
    assert_eq!((limits.double_click, limits.movement), (1000, 18));
    assert_eq!(engine.hold_stages(on(Context::Shell)), NO_STAGES);
    for (interaction, active) in [
        (Interaction::swipe(3, Direction::Left), false),
        (Interaction::Pinch, false),
        (Interaction::swipe(2, Direction::Up), true),
        (Interaction::click(Button::Left, 2), true),
        (
            Interaction::shortcut(Modifiers::SYSTEM, Key::Character('e')),
            true,
        ),
    ] {
        assert_eq!(
            engine.resolve(on(Context::Shell), interaction).is_some(),
            active,
            "{interaction}"
        );
    }
    let excessive = Assistance {
        time_percent: 50,
        ..Assistance::default()
    };
    assert!(Engine::new(Preset::Standard.profile(), excessive).is_err());
}

#[test]
fn profiles_survive_export_and_import() {
    for preset in Preset::ALL {
        let mut profile = preset.profile();
        profile.assign(
            Scope {
                application: Some("org.nova.files".into()),
                context: Some(Context::Item),
            },
            Interaction::click(Button::Middle, 3),
            Some(Operation::Preview),
        );
        assert_eq!(Profile::from_text(&profile.to_text()), Ok(profile));
    }
    for operation in Operation::all() {
        assert_eq!(Operation::from_name(operation.name()), Some(operation));
    }
}

#[test]
fn invalid_files_are_rejected_as_a_whole() {
    let valid = Preset::Standard.profile().to_text();
    let first_binding = valid
        .lines()
        .position(|line| line.starts_with("associa"))
        .unwrap()
        + 1;
    let extra = |line: &str| format!("{valid}{line}\n");
    let last = valid.lines().count() + 1;
    for (text, expected) in [
        ("".to_string(), FormatError::Version),
        (
            valid.replace("nova-interazione 1", "nova-interazione 2"),
            FormatError::Version,
        ),
        (extra("esegui /bin/sh"), FormatError::Line(last)),
        (extra("associa tocco:3 /bin/sh"), FormatError::Line(last)),
        (
            extra("associa tocco:3 cerca altro"),
            FormatError::Line(last),
        ),
        (extra("nome Altro"), FormatError::Line(last)),
        (extra("swipe 50"), FormatError::Line(last)),
        (extra(""), FormatError::Line(last)),
        (
            valid.replace("clic:sinistro seleziona", "clic:sinistro  seleziona"),
            FormatError::Line(first_binding),
        ),
        (
            valid.replace("pinch 15\n", ""),
            FormatError::Missing("pinch"),
        ),
        (
            valid.replace("pinch 15\n", "pinch 999999\n"),
            FormatError::Profile(Problem::Threshold("pinch")),
        ),
        (
            extra("associa tocco:3 svuota-cestino"),
            FormatError::Profile(Problem::Destructive(
                Interaction::Tap(3),
                Operation::EmptyTrash,
            )),
        ),
        (
            extra("associa app=../../etc tocco:3 cerca"),
            FormatError::Profile(Problem::Scope(Interaction::Tap(3))),
        ),
        ("x".repeat(MAX_FILE_SIZE + 1), FormatError::TooLarge),
    ] {
        assert_eq!(
            Profile::from_text(&text),
            Err(expected.clone()),
            "{expected}"
        );
    }
}

#[test]
fn interaction_names_have_one_spelling() {
    for name in [
        "clic:sinistro",
        "ctrl+maiusc+doppio-clic:centrale",
        "pressione:4",
        "tocco:3",
        "swipe:4:giù",
        "pinch",
        "rotazione",
        "sistema+tasto:e",
        "alt+tasto:f4",
        "maiusc+tasto:f10",
    ] {
        let interaction: Interaction = name.parse().unwrap();
        assert_eq!(interaction.to_string(), name);
    }
    for name in [
        "maiusc+ctrl+clic:sinistro",
        "pressione:5",
        "pressione:04",
        "swipe:1:su",
        "ctrl+pinch",
        "pinch:",
        "ctrl+tasto:A",
        "ctrl+tasto:f04",
        "ctrl+tasto:f25",
        "tasto:a",
        "clic",
        "",
    ] {
        assert!(name.parse::<Interaction>().is_err(), "{name}");
    }
}

#[test]
fn differences_show_what_an_import_changes() {
    let before = Preset::Standard.profile();
    let mut after = before.clone();
    let middle = Interaction::click(Button::Middle, 1);
    after.assign(Scope::EVERYWHERE, middle, Some(Operation::Launcher));
    after.assign(Scope::EVERYWHERE, Interaction::Pinch, None);
    let differences: Vec<_> = before
        .differences(&after)
        .into_iter()
        .map(|difference| (difference.interaction, difference.before, difference.after))
        .collect();
    assert_eq!(
        differences,
        [
            (Interaction::Pinch, Some(Operation::Zoom), None),
            (middle, None, Some(Operation::Launcher)),
        ]
    );
    assert_eq!(before.differences(&before), []);
}

#[test]
fn the_library_protects_presets_and_names() {
    let mut library = ProfileLibrary::default();
    assert_eq!(library.active().name, "Standard");
    assert_eq!(library.duplicate("Standard", "Il mio"), Ok(()));
    assert_eq!(
        library.duplicate("Standard", "IL MIO"),
        Err(LibraryError::NameInUse)
    );
    assert_eq!(
        library.duplicate("Assente", "Altro"),
        Err(LibraryError::NotFound)
    );
    assert_eq!(
        library.duplicate("Standard", " "),
        Err(LibraryError::Invalid(Problem::Name))
    );
    assert_eq!(library.delete("Touch"), Err(LibraryError::Preset));
    assert_eq!(
        library.update(Preset::Standard.profile()),
        Err(LibraryError::Preset)
    );
    assert_eq!(library.select("Il mio"), Ok(()));

    let mut changed = library.active().clone();
    changed.natural_scroll = true;
    assert_eq!(library.update(changed), Ok(()));
    assert!(library.active().natural_scroll);
    assert_eq!(
        library.rename("Il mio", "standard"),
        Err(LibraryError::NameInUse)
    );
    assert_eq!(library.rename("Il mio", "Il Mio"), Ok(()));
    assert_eq!(library.active().name, "Il Mio");

    let imported = Profile::from_text(&library.active().to_text()).unwrap();
    assert_eq!(library.add(imported), Err(LibraryError::NameInUse));
    assert_eq!(library.delete("Il Mio"), Ok(()));
    assert_eq!(library.active().name, "Standard");
    assert_eq!(library.custom(), []);
}
