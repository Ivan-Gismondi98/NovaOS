//! Prova dei permessi. Lo stesso programma fa da accesso, da sessione e da applicazione.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
mod application;
#[cfg(target_os = "nova")]
mod audio;
#[cfg(target_os = "nova")]
mod connections;
#[cfg(target_os = "nova")]
mod firewall;
#[cfg(target_os = "nova")]
mod secrets;
#[cfg(target_os = "nova")]
mod session;
#[cfg(target_os = "nova")]
mod sounds;
#[cfg(target_os = "nova")]
mod tls;
#[cfg(target_os = "nova")]
mod vpn;

#[cfg(target_os = "nova")]
fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match arguments[..] {
        ["accesso"] => session::log_in(),
        ["sessione"] => session::run(),
        [_, "applicazione", documents, network, microphone, sounds] => {
            application::run(documents, network, microphone, sounds);
        }
        _ => panic!("ruolo sconosciuto: {arguments:?}"),
    }
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
