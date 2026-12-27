//! Confronto con un terminale di Linux 6.18, registrato da `scripts/registra-terminale.py`.

use nova_terminal::{Settings, Terminal, local};

fn bytes(text: &str) -> Vec<u8> {
    let digit = |digit: u8| match digit {
        b'0'..=b'9' => digit - b'0',
        _ => digit - b'a' + 10,
    };
    let pairs = text.as_bytes().as_chunks().0.iter();
    pairs
        .map(|[high, low]| digit(*high) << 4 | digit(*low))
        .collect()
}

#[test]
fn behaves_like_linux() {
    for (number, case) in include_str!("linux.txt").lines().enumerate() {
        let mut parts = case.split(' ');
        let settings = bytes(parts.next().unwrap()).try_into().unwrap();
        let mut terminal = Terminal::new(Settings::decode(&settings));
        for (step, part) in parts.enumerate() {
            let place = format!("caso {}, passo {step}: {case}", number + 1);
            let [written, typed, shown, available, reads] =
                part.split(':').collect::<Vec<_>>().try_into().unwrap();
            terminal.write(&bytes(written));
            let mut found = terminal.take_shown();
            terminal.type_bytes(&bytes(typed), |_| {});
            found.extend(terminal.take_shown());
            assert_eq!(
                found.escape_ascii().to_string(),
                bytes(shown).escape_ascii().to_string(),
                "mostrato, {place}"
            );
            assert_eq!(
                terminal.available().to_string(),
                available,
                "da leggere, {place}"
            );
            for read in reads.split(',').filter(|read| !read.is_empty()) {
                let Some((size, expected)) = read.split_once('=') else {
                    let mut settings = *terminal.settings();
                    settings.options[3] ^= local::CANONICAL;
                    terminal.set(settings);
                    continue;
                };
                let mut target = vec![0; size.parse().unwrap()];
                let result = terminal.read(&mut target).map(|count| &target[..count]);
                let expected = (expected != "-").then(|| bytes(expected));
                assert_eq!(result, expected.as_deref(), "letto, {place}");
            }
        }
    }
}
