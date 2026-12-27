//! Fusi orari tra cui si può scegliere.

/// Nome nel database IANA, luogo e Paese per l'utente, in ordine di luogo.
const ZONES: [(&str, &str, &str); 46] = [
    ("America/Anchorage", "Anchorage", "Alaska"),
    ("Europe/Athens", "Atene", "Grecia"),
    ("Pacific/Auckland", "Auckland", "Nuova Zelanda"),
    ("Atlantic/Azores", "Azzorre", "Portogallo"),
    ("Asia/Bangkok", "Bangkok", "Thailandia"),
    ("Europe/Berlin", "Berlino", "Germania"),
    ("America/Bogota", "Bogotá", "Colombia"),
    (
        "America/Argentina/Buenos_Aires",
        "Buenos Aires",
        "Argentina",
    ),
    ("America/Caracas", "Caracas", "Venezuela"),
    ("Africa/Casablanca", "Casablanca", "Marocco"),
    ("America/Chicago", "Chicago", "Stati Uniti"),
    ("America/Mexico_City", "Città del Messico", "Messico"),
    ("Asia/Dhaka", "Dacca", "Bangladesh"),
    ("America/Denver", "Denver", "Stati Uniti"),
    ("Asia/Dubai", "Dubai", "Emirati Arabi Uniti"),
    ("America/Halifax", "Halifax", "Canada"),
    ("Pacific/Honolulu", "Honolulu", "Hawaii"),
    ("Africa/Cairo", "Il Cairo", "Egitto"),
    ("Europe/Istanbul", "Istanbul", "Turchia"),
    ("Africa/Johannesburg", "Johannesburg", "Sudafrica"),
    ("Asia/Karachi", "Karachi", "Pakistan"),
    ("Asia/Kathmandu", "Katmandu", "Nepal"),
    ("Europe/Kyiv", "Kiev", "Ucraina"),
    ("Africa/Lagos", "Lagos", "Nigeria"),
    ("America/Lima", "Lima", "Perù"),
    ("Europe/Lisbon", "Lisbona", "Portogallo"),
    ("Europe/London", "Londra", "Regno Unito"),
    ("America/Los_Angeles", "Los Angeles", "Stati Uniti"),
    ("Europe/Madrid", "Madrid", "Spagna"),
    ("Europe/Moscow", "Mosca", "Russia"),
    ("Africa/Nairobi", "Nairobi", "Kenya"),
    ("America/New_York", "New York", "Stati Uniti"),
    ("Asia/Kolkata", "Nuova Delhi", "India"),
    ("Europe/Paris", "Parigi", "Francia"),
    ("Asia/Shanghai", "Pechino", "Cina"),
    ("Atlantic/Reykjavik", "Reykjavík", "Islanda"),
    ("Europe/Rome", "Roma", "Italia"),
    ("America/Sao_Paulo", "San Paolo", "Brasile"),
    ("America/Santiago", "Santiago del Cile", "Cile"),
    ("Asia/Singapore", "Singapore", "Singapore"),
    ("Australia/Sydney", "Sydney", "Australia"),
    ("Asia/Tehran", "Teheran", "Iran"),
    ("Asia/Tokyo", "Tokyo", "Giappone"),
    ("America/Toronto", "Toronto", "Canada"),
    ("Etc/UTC", "UTC", "Tempo universale"),
    ("Europe/Zurich", "Zurigo", "Svizzera"),
];

/// Luogo di cui si segue l'ora, compresa quella legale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeZone {
    name: &'static str,
    city: &'static str,
    country: &'static str,
}

impl TimeZone {
    /// Come la lingua e la tastiera del sistema.
    pub const INITIAL: Self = Self {
        name: "Europe/Rome",
        city: "Roma",
        country: "Italia",
    };

    #[must_use]
    pub fn find(name: &str) -> Option<Self> {
        Self::all().find(|zone| zone.name == name)
    }

    pub fn all() -> impl Iterator<Item = Self> {
        ZONES.iter().map(|&(name, city, country)| Self {
            name,
            city,
            country,
        })
    }

    /// Nome nel database IANA e nei file.
    #[must_use]
    pub fn name(self) -> &'static str {
        self.name
    }

    /// Luogo per l'utente.
    #[must_use]
    pub fn city(self) -> &'static str {
        self.city
    }

    #[must_use]
    pub fn country(self) -> &'static str {
        self.country
    }
}
