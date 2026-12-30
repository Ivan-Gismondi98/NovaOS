//! Creazione e controllo di pacchetti interi.

use nova_app_manifest::Kind;
use nova_package::{
    Error, FONT, FONT_LICENSE, File, Fingerprint, MAGIC, MAX_FONT, MAX_VOCABULARY, MODEL,
    MODEL_LICENSE, PREFIX, Package, PublicKey, SIGNATURE, SecretKey, VOCABULARY, build, hand_over,
    head_length, is_successor,
};

const MANIFEST: &str = "identificativo = editor\nnome = Editor\nversione = 1.0.0\neditore = Anna\n";

fn file(path: &str, content: &[u8]) -> File {
    let mut fingerprint = Fingerprint::default();
    fingerprint.update(content);
    File {
        path: path.into(),
        length: content.len() as u64,
        fingerprint: fingerprint.finish(),
    }
}

#[expect(clippy::unwrap_used, reason = "funzione delle prove")]
fn head() -> Vec<u8> {
    let mut files = [file("programma", b"codice"), file("aiuto/it.txt", b"")];
    build(MANIFEST, &mut files, &SecretKey::new(&[1; 32])).unwrap()
}

#[test]
fn a_package_is_read_as_it_was_written() {
    let head = head();
    let length = head_length(head.first_chunk().unwrap()).unwrap();
    assert_eq!(length, head.len());
    let package = Package::parse(&head).unwrap();
    assert_eq!(package.key, SecretKey::new(&[1; 32]).public());
    assert_eq!(
        PublicKey::parse(&package.key.to_string()),
        Some(package.key)
    );
    assert_eq!(PublicKey::parse(&"0".repeat(63)), None);
    assert_eq!(PublicKey::parse(&"0G".repeat(32)), None);
    assert_eq!(package.manifest_text, MANIFEST);
    assert_eq!(package.manifest.name, "editor");
    let files = [file("aiuto/it.txt", b""), file("programma", b"codice")];
    assert_eq!(package.files, files);
    assert_eq!(package.content_length(), 6);
}

#[test]
fn fingerprints_are_sha_256() {
    // Esempio "abc" dello standard FIPS 180-4.
    let fingerprint = file("a", b"abc").fingerprint;
    assert_eq!(fingerprint[..4], [0xba, 0x78, 0x16, 0xbf]);
    assert_eq!(fingerprint[28..], [0xf2, 0x00, 0x15, 0xad]);
}

#[test]
fn every_altered_bit_is_noticed() {
    let head = head();
    for bit in 0..head.len() * 8 {
        let mut altered = head.clone();
        altered[bit / 8] ^= 1 << (bit % 8);
        assert!(Package::parse(&altered).is_err(), "bit {bit}");
    }
    for length in 0..head.len() {
        assert!(Package::parse(&head[..length]).is_err(), "{length} byte");
    }
    assert_eq!(
        Package::parse(&[&head[..], &[0]].concat()),
        Err(Error::Length)
    );
}

#[test]
fn another_key_cannot_sign_in_place_of_the_first() {
    let mut head = head();
    let other = SecretKey::new(&[2; 32]);
    head[PREFIX..PREFIX + 32].copy_from_slice(&other.public().0);
    assert_eq!(Package::parse(&head), Err(Error::Signature));
    // Punto di ordine piccolo: con un controllo meno severo varrebbe per firme di chiunque.
    head[PREFIX..PREFIX + 32].fill(0);
    assert_eq!(Package::parse(&head), Err(Error::Signature));
}

#[test]
fn sizes_are_limited_before_the_signature() {
    let mut prefix = [0; PREFIX];
    assert_eq!(head_length(&prefix), Err(Error::Format));
    prefix[..8].copy_from_slice(&MAGIC);
    assert_eq!(head_length(&prefix), Ok(16 + 32 + 64));
    prefix[12..].fill(0xff);
    assert_eq!(head_length(&prefix), Err(Error::Length));
    prefix[7] = 2;
    assert_eq!(head_length(&prefix), Err(Error::Format));
}

#[test]
fn a_signed_package_can_still_be_wrong() {
    let key = SecretKey::new(&[1; 32]);
    assert!(matches!(
        build("nome = Editor", &mut [], &key),
        Err(Error::Manifest(_))
    ));
    let mut files = [file("../accesso", b"")];
    assert_eq!(build(MANIFEST, &mut files, &key), Err(Error::Files));
}

#[test]
fn a_new_key_needs_the_signature_of_the_previous_one() {
    let key = |byte| SecretKey::new(&[byte; 32]);
    let line = |name, old, new| hand_over(name, &key(old), &key(new).public()) + "\n";
    let build = |lines: &str, signer| {
        let manifest = format!("{MANIFEST}{lines}");
        build(&manifest, &mut [file("programma", b"codice")], &key(signer))
    };
    let both = line("editor", 1, 2) + &line("editor", 2, 3);
    let package = Package::parse(&build(&both, 3).unwrap()).unwrap();
    let is_successor = |old: u8| is_successor(&package.manifest, &package.key, &key(old).public());
    assert!(is_successor(1) && is_successor(2));
    // Nemmeno la chiave attuale succede a sé stessa.
    assert!(!is_successor(3) && !is_successor(4));

    let reversed = line("editor", 2, 3) + &line("editor", 1, 2);
    let returned = line("editor", 1, 2) + &line("editor", 2, 1);
    let altered = line("editor", 1, 2).replacen("e = 8", "e = 9", 1);
    let other = line("motore", 1, 2);
    for (lines, signer) in [
        (&both, 2),
        (&reversed, 3),
        (&returned, 1),
        (&altered, 2),
        (&other, 2),
        (&line("editor", 1, 1), 1),
    ] {
        assert_eq!(build(lines, signer), Err(Error::Succession), "{lines}");
    }
}

#[test]
fn a_model_comes_with_its_words_and_its_license_only() {
    let key = SecretKey::new(&[1; 32]);
    let manifest = format!("{MANIFEST}tipo = modello\n");
    let license = file(MODEL_LICENSE, b"libera");
    let model = file(MODEL, b"pesi");
    let words = file(VOCABULARY, b"{}");
    let mut whole = [license.clone(), model.clone(), words.clone()];
    let head = build(&manifest, &mut whole, &key).unwrap();
    assert_eq!(Package::parse(&head).unwrap().manifest.kind, Kind::Model);
    let mut large = whole.clone();
    large[2].length = MAX_VOCABULARY + 1;
    let mut empty = whole.clone();
    empty[1].length = 0;
    let program = file("programma", b"codice");
    for files in [
        &mut [model.clone(), words.clone()][..],
        &mut [license.clone(), model.clone()],
        &mut [license, model, program, words],
        &mut large,
        &mut empty,
    ] {
        assert_eq!(build(&manifest, files, &key), Err(Error::Files));
    }
}

/// Un pacchetto di caratteri con un programma: `build` non lo crea, quindi si firma a mano.
#[test]
fn fonts_with_a_program_are_refused() {
    let key = SecretKey::new(&[1; 32]);
    let sign = |files: &mut [File]| {
        let manifest = format!("{MANIFEST}#ipo = caratteri\n");
        let mut head = build(&manifest, files, &key).unwrap();
        let at = head.iter().position(|byte| *byte == b'#').unwrap();
        head[at] = b't';
        let end = head.len() - SIGNATURE;
        let signature = key.sign(&head[..end]);
        head[end..].copy_from_slice(&signature);
        Package::parse(&head).map(|package| package.manifest.kind)
    };
    let font = file(FONT, b"caratteri");
    let license = file(FONT_LICENSE, b"libera");
    let program = file("programma", b"codice");
    let mut fonts = [font.clone(), license.clone()];
    assert_eq!(sign(&mut fonts), Ok(Kind::Fonts));
    let mut large = [font.clone(), license.clone()];
    large[0].length = MAX_FONT + 1;
    for files in [
        &mut [font, license, program.clone()][..],
        &mut [program],
        &mut large,
    ] {
        assert_eq!(sign(files), Err(Error::Files));
    }
}
