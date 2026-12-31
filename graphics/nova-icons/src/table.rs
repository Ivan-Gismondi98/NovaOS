//! Icone di sistema, applicazioni e luoghi, contenute nei programmi. L'elenco segue le cartelle di `docs/design`: lo
//! controlla una prova.

/// Nome e disegno SVG.
pub(crate) type Table = &'static [(&'static str, &'static str)];

macro_rules! table {
    ($folder:literal: $($name:literal)*) => {
        &[$((
            $name,
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"), "/../../docs/design/", $folder, "/", $name, ".svg"
            )),
        )),*]
    };
}

pub(crate) const SYSTEM: Table = table! { "icons/sistema":
    "airplane"
    "arrow-left"
    "arrow-right"
    "arrow-up"
    "battery"
    "bell"
    "bluetooth"
    "bluetooth-off"
    "brightness"
    "calendar"
    "card"
    "check"
    "chevron-down"
    "chevron-right"
    "clock"
    "close"
    "display"
    "document"
    "download"
    "drive"
    "grid"
    "help"
    "home"
    "image"
    "info"
    "intelligence"
    "key"
    "keyboard"
    "leaf"
    "lock"
    "maximize"
    "microphone"
    "minimize"
    "moon"
    "music"
    "network"
    "palette"
    "pin"
    "pointer"
    "power"
    "refresh"
    "search"
    "settings"
    "shield"
    "shield-check"
    "sliders"
    "star"
    "terminal"
    "trash"
    "user"
    "video"
    "volume"
    "volume-off"
    "vpn"
    "wifi"
    "wifi-off"
};
pub(crate) const SMALL_SYSTEM: Table = table! { "icons/sistema-16":
    "airplane"
    "bluetooth"
    "bluetooth-off"
    "brightness"
    "calendar"
    "document"
    "drive"
    "help"
    "image"
    "lock"
    "network"
    "palette"
    "refresh"
    "settings"
    "shield-check"
    "terminal"
    "trash"
    "volume"
    "volume-off"
    "vpn"
    "wifi"
    "wifi-off"
};
pub(crate) const APPLICATIONS: Table = table! { "icons/applicazioni":
    "application"
    "applications"
    "assistant"
    "browser"
    "computer"
    "disks"
    "files"
    "music"
    "photos"
    "screenshot"
    "security"
    "settings"
    "store"
    "system-monitor"
    "terminal"
    "text-editor"
    "trash"
    "trash-full"
    "vault"
    "video"
};
pub(crate) const SMALL_APPLICATIONS: Table = table! { "icons/applicazioni-24":
    "browser"
    "store"
    "text-editor"
    "trash"
};
pub(crate) const PLACES: Table = table! { "icons/luoghi":
    "archive"
    "file"
    "file-image"
    "file-text"
    "folder"
    "folder-desktop"
    "folder-documents"
    "folder-downloads"
    "folder-images"
    "folder-music"
    "folder-projects"
    "folder-video"
};
/// Il logo non è un'icona, ma si disegna allo stesso modo.
pub(crate) const LOGO: Table = table! { "branding/logo": "simbolo" "simbolo-semplificato" };
