use super::*;

/// Chiavi del capitolo 6.1 di RFC 7748: pubbliche, solo per le prove.
const PRIVATE: &str = "dwdtCnMYpX08FsFyUbJmRd9ML4frwJkqsXf7pR25LCo=";
const PUBLIC: &str = "hSDwCYkwp1R0i33ctD73Wg2/Og0mOBr066SpjqqbTmo=";
const PEER: &str = "3p7bfXt9wbTTW2HC7OQ1Nz+DQ8hbeGdNrfx+FG+IK08=";

fn text() -> String {
    format!(
        "# Da un fornitore: «prova»\r\n\
         [Interface]\r\n\
         PrivateKey = {PRIVATE}\r\n\
         Address = 10.8.0.2/32, fd00::2/128\r\n\
         DNS = 10.8.0.1, fd00::1, casa.example\r\n\
         MTU = 1380\r\n\
         PostUp = iptables -A FORWARD -i %i -j ACCEPT; echo a=b\r\n\
         \r\n\
         [Peer]\r\n\
         PublicKey = {PEER}\r\n\
         PresharedKey = {PUBLIC}\r\n\
         AllowedIPs = 0.0.0.0/0, ::/0\r\n\
         Endpoint = vpn.example.com:51820 # server\r\n\
         PersistentKeepalive = 25\r\n"
    )
}

fn problem(text: &str) -> (Option<usize>, Problem) {
    let error = Configuration::parse(text.as_bytes()).unwrap_err();
    (error.line, error.problem)
}

#[test]
fn reads_a_provider_file() {
    let file = Configuration::parse(text().as_bytes()).unwrap();
    assert_eq!(file.private_key.public().to_string(), PUBLIC);
    assert_eq!(file.addresses[0].to_string(), "10.8.0.2/32");
    assert_eq!(file.addresses[1].to_string(), "fd00::2/128");
    assert_eq!(
        file.dns,
        ["10.8.0.1", "fd00::1"].map(|a| a.parse::<IpAddr>().unwrap())
    );
    assert_eq!((file.mtu, file.listen_port), (Some(1380), None));
    assert_eq!(file.peer.public_key.to_string(), PEER);
    assert!(file.peer.preshared_key.is_some());
    assert_eq!(file.peer.endpoint.to_string(), "vpn.example.com:51820");
    assert_eq!(file.peer.keepalive, Some(25));
    assert!(file.carries_everything());
    let ignored: Vec<_> = file.ignored.iter().map(|i| (i.line, i.setting)).collect();
    assert_eq!(ignored, [(5, "DNS"), (7, "PostUp")]);
}

#[test]
fn accepts_a_byte_order_mark_and_other_encodings_in_comments() {
    let mut file = b"\xef\xbb\xbf".to_vec();
    file.extend_from_slice(text().as_bytes());
    file.extend_from_slice(b"# perch\xe8\n");
    assert!(Configuration::parse(&file).is_ok());
    file.extend_from_slice(b"perch\xe8 = 1\n");
    let error = Configuration::parse(&file).unwrap_err();
    assert_eq!(error.problem, Problem::NotText);
}

#[test]
fn points_to_the_wrong_line() {
    let changed = |from: &str, to: &str| problem(&text().replace(from, to));
    assert_eq!(changed("MTU", "Mtuu"), (Some(6), Problem::UnknownSetting));
    assert_eq!(
        changed("= 1380", "= +1380"),
        (Some(6), Problem::InvalidNumber)
    );
    assert_eq!(
        changed("= 1380", "= 100"),
        (Some(6), Problem::InvalidNumber)
    );
    assert_eq!(changed("= 1380", "1380"), (Some(6), Problem::Syntax));
    assert_eq!(
        changed("[Peer]", "[Server]"),
        (Some(9), Problem::UnknownSection)
    );
    assert_eq!(
        changed("[Peer]", "[Interface]"),
        (Some(9), Problem::Repeated)
    );
    assert_eq!(
        changed("[Interface]", ""),
        (Some(3), Problem::UnknownSetting)
    );
    assert_eq!(
        changed("PresharedKey", "PublicKey"),
        (Some(11), Problem::Repeated)
    );
    assert_eq!(
        changed("::/0", "::/129"),
        (Some(12), Problem::InvalidAddress)
    );
    assert_eq!(changed("::/0", ""), (Some(12), Problem::InvalidAddress));
    assert_eq!(
        changed(":51820", ":0"),
        (Some(13), Problem::InvalidEndpoint)
    );
    assert_eq!(changed(":51820", ""), (Some(13), Problem::InvalidEndpoint));
    assert_eq!(
        changed("vpn.example.com", "300.1.1.1"),
        (Some(13), Problem::InvalidEndpoint)
    );
    assert_eq!(
        changed("vpn.example.com", "a b"),
        (Some(13), Problem::InvalidEndpoint)
    );
    let several = text() + "[Peer]\n";
    assert_eq!(problem(&several), (Some(15), Problem::SeveralPeers));
}

#[test]
fn requires_what_a_connection_needs() {
    for name in [
        "PrivateKey",
        "Address",
        "PublicKey",
        "AllowedIPs",
        "Endpoint",
    ] {
        let text: String = text()
            .lines()
            .filter(|line| !line.starts_with(name))
            .map(|line| format!("{line}\n"))
            .collect();
        assert_eq!(problem(&text), (None, Problem::Missing(name)));
    }
    assert_eq!(problem(&"#".repeat(MAX_LEN + 1)), (None, Problem::TooLong));
}

#[test]
fn refuses_unsafe_keys() {
    let zero = format!("{}=", "A".repeat(43));
    let one = format!("AQ{}=", "A".repeat(41));
    for wrong in ["", "abc", &PRIVATE[1..], &PRIVATE.replace('=', ""), &zero] {
        let (line, problem) = problem(&text().replace(PRIVATE, wrong));
        assert_eq!((line, problem), (Some(3), Problem::InvalidKey), "{wrong}");
    }
    // Con queste chiavi pubbliche il segreto comune sarebbe zero per chiunque.
    for wrong in [&zero, &one] {
        assert_eq!(
            problem(&text().replace(PEER, wrong)),
            (None, Problem::InvalidKey)
        );
    }
}

#[test]
fn never_shows_secrets() {
    let file = Configuration::parse(text().as_bytes()).unwrap();
    let shown = format!("{file:?}");
    assert!(shown.contains(PEER));
    // La chiave aggiuntiva di questo file è la pubblica di prova.
    assert!(!shown.contains(PRIVATE) && !shown.contains(PUBLIC));
    let wrong = text().replace(PRIVATE, &PRIVATE[1..]);
    let error = Configuration::parse(wrong.as_bytes()).unwrap_err();
    assert_eq!(error.to_string(), "riga 3: chiave non valida");
}

#[test]
fn reads_every_form_of_endpoint() {
    let endpoint = |value: &str| {
        let text = text().replace("vpn.example.com:51820", value);
        Configuration::parse(text.as_bytes()).map(|file| file.peer.endpoint.to_string())
    };
    assert_eq!(endpoint("192.0.2.1:1").unwrap(), "192.0.2.1:1");
    assert_eq!(endpoint("[2001:db8::1]:2").unwrap(), "[2001:db8::1]:2");
    assert!(endpoint("2001:db8::1:2").is_err());
}

#[test]
fn keepalive_can_be_off() {
    for off in ["off", "0"] {
        let text = text().replace("= 25", &format!("= {off}"));
        let file = Configuration::parse(text.as_bytes()).unwrap();
        assert_eq!(file.peer.keepalive, None);
    }
}

#[test]
fn recognizes_all_the_traffic_even_in_parts() {
    let everything = |allowed: &str| {
        let text = text().replace("0.0.0.0/0, ::/0", allowed);
        let file = Configuration::parse(text.as_bytes()).unwrap();
        file.carries_everything()
    };
    assert!(everything("0.0.0.0/0"));
    assert!(everything("::/0"));
    assert!(everything("128.0.0.0/1, 10.0.0.0/8, 0.0.0.0/1"));
    assert!(everything("8000::/1, ::/1"));
    assert!(!everything("0.0.0.0/1, 128.0.0.0/2"));
    assert!(!everything("10.0.0.0/8, fd00::/8"));
    assert!(!everything("0.0.0.1/32"));
}
