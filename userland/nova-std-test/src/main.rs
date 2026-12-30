//! Prova della libreria standard di Rust su NOVA OS.
//!
//! Usa soltanto `std`: nessuna chiamata al kernel e nessun crate del progetto. Lo avvia
//! `nova-test-program` con due cartelle, `/dati` completa e `/programmi` in sola lettura, e ne scrive
//! l'uscita nel registro.

#![forbid(unsafe_code)]

mod files;
mod processes;
mod threads;

use std::error::Error;
use std::process::ExitCode;
use std::time::{Duration, Instant, SystemTime};
use std::{env, io, thread};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    if let Some(role) = arguments.first() {
        return processes::play(role, &arguments[1..]);
    }
    match run() {
        Ok(()) => {
            println!("Libreria standard provata");
            ExitCode::SUCCESS
        }
        Err(error) => {
            println!("Prova non riuscita: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result {
    check_environment()?;
    println!("Ambiente e tempo provati");
    files::check()?;
    println!("File provati");
    files::check_limits()?;
    println!("Accessi non autorizzati rifiutati");
    threads::check()?;
    println!("Thread provati");
    processes::check()?;
    println!("Processi provati");
    Ok(())
}

fn check_environment() -> Result {
    assert_eq!(env::args().next().as_deref(), Some("prova"));
    assert_eq!(env::var("LINGUA")?, "italiano");
    assert!(env::var_os("ASSENTE").is_none());
    assert_eq!(env::current_dir()?.to_str(), Some("/dati"));
    assert_eq!(env::consts::OS, "nova");

    let start = Instant::now();
    thread::sleep(Duration::from_millis(20));
    assert!(start.elapsed() >= Duration::from_millis(20));
    // Il primo gennaio 2026.
    let limit = SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_225_600);
    assert!(SystemTime::now() > limit, "data errata");

    // Su x86-64 il kernel salva i registri SSE, non quelli AVX, che quindi non devono risultare disponibili.
    #[cfg(target_arch = "x86_64")]
    assert!(cfg!(target_feature = "sse2") && !is_x86_feature_detected!("avx"));
    #[cfg(target_arch = "aarch64")]
    assert!(cfg!(target_feature = "neon"));
    let root = std::hint::black_box(2.0_f64).sqrt();
    assert_eq!(format!("{root:.6} {:.6}", root.sin()), "1.414214 0.987766");

    // Ciò che manca si deve riconoscere: questo programma non ha la rete.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map(drop);
    let denied = listener.map_err(|error| error.kind());
    assert_eq!(denied, Err(io::ErrorKind::PermissionDenied));
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").map(drop);
    let denied = socket.map_err(|error| error.kind());
    assert_eq!(denied, Err(io::ErrorKind::PermissionDenied));
    Ok(())
}
