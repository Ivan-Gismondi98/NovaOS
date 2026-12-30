use super::*;
use crate::lists::LIST;
use crate::punycode::decode;

fn rules(kinds: u8) -> Rules {
    Rules {
        kinds,
        ..Rules::default()
    }
}

#[test]
fn only_strangers_in_the_list_are_stopped() {
    let rules = rules(BALANCED);
    let page = "www.giornale.test";
    for (target, expected) in [
        ("www.google-analytics.com", Some(Kind::Statistics)),
        ("ad.doubleclick.net", Some(Kind::Ads)),
        ("bat.bing.com", Some(Kind::Ads)),
        ("www.bing.com", None),
        ("google.com", None),
        ("giornale.test", None),
        ("nondoubleclick.net", None),
        ("doubleclick.net.altro.test", None),
        // Solo con la modalità severa.
        ("connect.facebook.net", None),
        ("www.googletagmanager.com", None),
    ] {
        assert_eq!(rules.judge(page, target), expected, "{target}");
    }
    let strict = self::rules(ALL_KINDS);
    assert_eq!(
        strict.judge(page, "connect.facebook.net"),
        Some(Kind::Social)
    );
    assert_eq!(
        strict.judge(page, "www.googletagmanager.com"),
        Some(Kind::Loaders)
    );
}

#[test]
fn a_service_works_on_its_own_sites() {
    let rules = rules(ALL_KINDS);
    for (page, target) in [
        ("www.facebook.com", "static.facebook.net"),
        ("www.instagram.com", "www.facebook.com"),
        ("m.youtube.com", "googleads.g.doubleclick.net"),
        ("www.criteo.com", "static.criteo.net.criteo.com"),
        ("disqus.com", "a.disqus.com"),
    ] {
        assert_eq!(rules.judge(page, target), None, "{page} {target}");
    }
}

#[test]
fn an_allowed_site_asks_what_it_wants() {
    let mut rules = rules(ALL_KINDS);
    rules.allowed.insert(site("www.giornale.test").into());
    let target = "www.google-analytics.com";
    assert_eq!(rules.judge("giornale.test", target), None);
    assert_eq!(rules.judge("sport.giornale.test", target), None);
    assert!(rules.judge("altrogiornale.test", target).is_some());
    assert_eq!(self::rules(0).judge("altro.test", target), None);
}

#[test]
fn the_list_has_no_mistakes() {
    for (index, entry) in LIST.iter().enumerate() {
        let is_name = entry.name.contains('.') && entry.name == entry.name.to_lowercase();
        assert!(is_name && !entry.name.starts_with("www."), "{}", entry.name);
        let is_again = LIST[..index].iter().any(|other| other.name == entry.name);
        assert!(!is_again, "{}", entry.name);
    }
    let all = Kind::ALL.iter().fold(0, |all, kind| all | kind.bit());
    assert_eq!(all, ALL_KINDS);
}

#[test]
fn names_with_other_letters_can_be_read() {
    for (label, expected) in [
        ("perche-w5a", None),
        ("xn--mnchen-3ya", Some("münchen")),
        ("xn--80ak6aa92e", Some("аррӏе")),
        ("xn--caff-8oa", Some("caffè")),
        ("xn--ihqwcrb4cv8a8dqg056pqjye", Some("他们为什么不说中文")),
        ("xn--a!", None),
    ] {
        let read = decode(label);
        match expected {
            Some(expected) => assert_eq!(read.as_deref(), Some(expected)),
            None if label.starts_with("xn--") => assert_eq!(read, None),
            None => assert_eq!(read.as_deref(), Some(label)),
        }
    }
    // Qualunque cosa scriva un sito, non si ferma.
    for number in 0..5000_u32 {
        let text: String = (0..12)
            .map(|place| {
                let digit = number.wrapping_mul(2_654_435_761).rotate_left(place * 3) % 36;
                char::from_digit(digit, 36).unwrap_or('-')
            })
            .collect();
        let _ = decode(&format!("xn--{text}"));
        let _ = suspect(&format!("xn--{text}.com"), []);
    }
}

#[test]
fn imitations_are_noticed() {
    let resembles = |site: &str| Some(Suspicion::Resembles(site.into()));
    let pretends = |site: &str| Some(Suspicion::Pretends(site.into()));
    for (host, expected) in [
        ("paypa1.com", resembles("paypal.com")),
        ("www.paypai.com", resembles("paypal.com")),
        ("rnicrosoft.com", resembles("microsoft.com")),
        ("arnazon.it", resembles("amazon.it")),
        ("g00gle.com", resembles("google.com")),
        ("xn--80ak6aa92e.com", resembles("apple.com")),
        ("facebok.com", resembles("facebook.com")),
        ("instagarm.com", resembles("instagram.com")),
        ("intesasanpaollo.com", resembles("intesasanpaolo.com")),
        ("poste-accesso.com", pretends("poste.it")),
        ("paypal.com.verifica.ru", pretends("paypal.com")),
        ("login.unicredit.conto24.xyz", pretends("unicredit.it")),
        ("mi0sito.test", resembles("miosito.test")),
        ("93.184.216.34", Some(Suspicion::Number)),
        ("[2606:2800::1]", Some(Suspicion::Number)),
    ] {
        assert_eq!(suspect(host, ["www.miosito.test"]), expected, "{host}");
    }
    // «bаnca» con una lettera cirillica.
    let mixed = suspect("xn--bnca-53d.test", []);
    assert_eq!(mixed, Some(Suspicion::MixedLetters("bаnca.test".into())));
}

#[test]
fn honest_names_are_left_alone() {
    for host in [
        "paypal.com",
        "www.paypal.com",
        "amazon.de",
        "aws.amazon.com",
        "amazone.de",
        "google.co.uk",
        "accounts.google.com",
        "login.microsoftonline.com",
        "poste.it",
        "postepay.poste.it",
        "posti.fi",
        "appunti.it",
        "it.wikipedia.org",
        "www.repubblica.it",
        "nova.test",
        "localhost",
        "192.168.1.1",
        "127.0.0.1",
        "[::1]",
        "xn--mnchen-3ya.de",
        "xn--caff-8oa.it",
        // Un nome tutto russo e uno greco.
        "xn--80aesfpebagmfblc0a.xn--p1ai",
        "xn--hxajbheg2az3al.xn--jxalpdlp",
        "supporto.miosito.test",
        "github.io",
        "ivan.github.io",
        "netflixlife.com",
    ] {
        assert_eq!(suspect(host, ["www.miosito.test"]), None, "{host}");
    }
    // Conosciuto dall'utente.
    assert_eq!(suspect("paypa1.com", ["paypa1.com"]), None);
}

#[test]
fn programs_are_known_by_their_name() {
    for (name, expected) in [
        ("fattura.pdf", None),
        ("fattura.pdf.exe", Some(Program::Disguised)),
        ("Foto.JPG .SCR", Some(Program::Disguised)),
        ("installa.exe", Some(Program::Plain)),
        ("archivio.tar.gz", None),
        ("programma.v2.sh", Some(Program::Plain)),
        ("exe", None),
        ("", None),
    ] {
        assert_eq!(is_program(name), expected, "{name}");
    }
}
