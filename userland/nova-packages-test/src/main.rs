//! Prova dei pacchetti. Lo stesso programma fa da accesso, da sessione e da applicazione installata.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
mod session;

#[cfg(target_os = "nova")]
fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match arguments[..] {
        ["accesso"] => session::log_in(),
        ["sessione"] => session::run(),
        [_, "applicazione", version] => println!("Applicazione installata avviata: {version}"),
        _ => panic!("ruolo sconosciuto: {arguments:?}"),
    }
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
