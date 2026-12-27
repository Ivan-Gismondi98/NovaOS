//! Un programma che non legge non deve far crescere la memoria occupata.

use nova_terminal::{MAX_INPUT, Settings, Terminal};

#[test]
fn unread_lines_have_a_limit() {
    let mut terminal = Terminal::new(Settings::default());
    for _ in 0..2 * MAX_INPUT {
        terminal.type_bytes(b"\n", |_| ());
    }
    assert_eq!(terminal.available(), MAX_INPUT);
    assert_eq!(terminal.read(&mut [0; 8]), Some(1));
    terminal.type_bytes(b"\n", |_| ());
    assert_eq!(terminal.available(), MAX_INPUT);
}
