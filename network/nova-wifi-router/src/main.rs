//! Router Wi-Fi di prova: primo programma di una macchina virtuale con Linux, preparata da `cargo nova` (`wifi.rs`).
//!
//! La radio è `mac80211_hwsim`, il modulo con cui il kernel Linux prova il proprio Wi-Fi; le reti le offre `hostapd`, lo
//! stesso programma di molti router. Questo programma porta i messaggi radio fuori dalla macchina, su una porta
//! seriale, e risponde a chi si collega. Nomi e password sono anche in `userland/nova-wifi-test`.

#[cfg(target_os = "linux")]
mod netlink;
#[cfg(target_os = "linux")]
mod router;

#[cfg(target_os = "linux")]
fn main() {
    // Fuori dalla macchina virtuale cambierebbe la configurazione del computer.
    if std::process::id() != 1 {
        eprintln!(
            "Questo programma va avviato da Linux come primo processo di una macchina virtuale."
        );
        std::process::exit(2);
    }
    if let Err(error) = router::run() {
        println!("Router interrotto: {error}");
    }
    // Se il primo processo finisce Linux si ferma: il messaggio deve prima uscire dalla porta seriale.
    std::thread::sleep(std::time::Duration::from_secs(1));
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("Questo programma funziona solo su Linux.");
}
