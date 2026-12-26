//! Aspetti scelti dallo scenario `preferenze`: li usano il programma di prova e chi disegna le immagini attese.

/// Contenuto delle due finestre, in punti.
pub const SIZE: (u32, u32) = (760, 540);
pub const TITLES: [&str; 2] = ["Spesa", "Lavori"];

pub const INITIAL: &str = "iniziale";
pub const DARK: &str = "scuro";
pub const READABLE: &str = "leggibile";

/// Nome di ogni aspetto e scelte che lo distinguono da quello iniziale.
pub const STEPS: [(&str, &str); 3] = [
    (INITIAL, ""),
    (DARK, "tema-scuro = deep-blue\naspetto = scuro\n"),
    (
        READABLE,
        "aspetto = chiaro\ncolore = #7a2fb8\ncontrasto = aumentato\ntesto = 125%\n",
    ),
];
