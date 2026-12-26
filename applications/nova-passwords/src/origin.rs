//! Sito a cui appartiene una password.

use alloc::string::String;
use core::fmt;

/// Origine di una pagina: protocollo, nome del computer e porta, come nella RFC 6454.
///
/// Una password si propone solo se l'origine è identica: un nome che somiglia, un sottodominio o una pagina non
/// cifrata dello stesso sito non bastano.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Origin {
    is_secure: bool,
    host: String,
    port: u16,
}

impl Origin {
    /// Legge la forma `https://nome` o `https://nome:porta`, quella con cui un browser indica l'origine. Rifiuta
    /// ogni altra parte di un indirizzo, invece di ignorarla. I nomi con altri alfabeti devono essere già nella
    /// forma `xn--`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        const MAX_HOST: usize = 253;
        let (scheme, rest) = text.split_once("://")?;
        let is_secure = match scheme {
            "https" => true,
            "http" => false,
            _ => return None,
        };
        // Un indirizzo IPv6 contiene altri due punti.
        let end = rest.find(']').map_or(0, |end| end + 1);
        let split = rest[end..].find(':').map(|colon| end + colon);
        let (host, port) = match split {
            Some(colon) => (&rest[..colon], Some(&rest[colon + 1..])),
            None => (rest, None),
        };
        let port = match port {
            Some(port) if port.bytes().all(|byte| byte.is_ascii_digit()) => port.parse().ok()?,
            Some(_) => return None,
            None if is_secure => 443,
            None => 80,
        };
        let is_valid = match host.strip_prefix('[') {
            Some(address) => address
                .strip_suffix(']')
                .is_some_and(|address| address.parse::<core::net::Ipv6Addr>().is_ok()),
            None => host.split('.').all(is_label),
        };
        (is_valid && host.len() <= MAX_HOST && port != 0).then(|| Self {
            is_secure,
            host: host.to_ascii_lowercase(),
            port,
        })
    }

    /// La pagina arriva da una connessione cifrata. Altrimenti chiunque lungo la rete può leggere la password:
    /// va proposta solo dopo un avviso.
    #[must_use]
    pub fn is_secure(&self) -> bool {
        self.is_secure
    }

    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }
}

fn is_label(label: &str) -> bool {
    let is_allowed = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
    !label.is_empty() && label.len() <= 63 && label.bytes().all(is_allowed)
}

impl fmt::Display for Origin {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (scheme, usual) = if self.is_secure {
            ("https", 443)
        } else {
            ("http", 80)
        };
        write!(formatter, "{scheme}://{}", self.host)?;
        if self.port == usual {
            return Ok(());
        }
        write!(formatter, ":{}", self.port)
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;

    #[test]
    fn only_the_same_origin_matches() {
        let saved = Origin::parse("https://banca.example").unwrap();
        assert_eq!(saved.to_string(), "https://banca.example");
        for same in ["https://BANCA.example", "https://banca.example:443"] {
            assert_eq!(Origin::parse(same).unwrap(), saved);
        }
        for other in [
            "http://banca.example",
            "https://banca.example:8443",
            "https://www.banca.example",
            "https://banca.example.truffa.example",
            "https://banca-example",
            "https://xn--bnca-6na.example",
        ] {
            let other = Origin::parse(other).unwrap();
            assert_ne!(other, saved);
            assert_eq!(Origin::parse(&other.to_string()), Some(other));
        }
    }

    #[test]
    fn anything_else_is_refused() {
        for text in [
            "",
            "banca.example",
            "ftp://banca.example",
            "HTTPS://banca.example",
            "https://",
            "https://banca.example/",
            "https://banca.example/accesso",
            "https://banca.example@truffa.example",
            "https://banca..example",
            "https://banca.example.",
            "https://banca.example:",
            "https://banca.example:0",
            "https://banca.example:+1",
            "https://banca.example:65536",
            "https://bаnca.example",
            "https://banca.example\n",
            "https://[::1",
            "https://[banca]",
            "https://[::1]x",
        ] {
            assert_eq!(Origin::parse(text), None, "{text:?}");
        }
        let local = Origin::parse("http://[::1]:8080").unwrap();
        assert_eq!((local.host(), local.is_secure()), ("[::1]", false));
    }
}
