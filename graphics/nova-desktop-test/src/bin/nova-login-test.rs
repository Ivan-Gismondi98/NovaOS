//! La vera schermata di accesso, con il disegno uguale su ogni processore e un guasto a comando.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use nova_desktop_test::CRASH;
    use nova_login::{Options, Request};

    println!("Schermata di accesso pronta");
    nova_login::run(&Options {
        portable: true,
        asked: |request| {
            if let Request::LogIn { password, .. } = request {
                assert_ne!(password, CRASH, "interruzione chiesta dalla prova");
            }
        },
    })
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
