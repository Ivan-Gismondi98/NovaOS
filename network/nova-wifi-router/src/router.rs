//! Avvio del router e risposte a chi si collega.

use std::error::Error;
use std::ffi::CStr;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use nova_radio::Envelope;

use crate::netlink::{Air, fix_rate, load_module, terminate, wait};

/// Nell'ordine in cui servono.
const MODULES: [(&str, &CStr); 6] = [
    ("ccm", c""),
    ("cmac", c""),
    ("libarc4", c""),
    ("cfg80211", c""),
    ("mac80211", c""),
    ("mac80211_hwsim", c"radios=1"),
];
/// Nome della porta seriale verso `cargo nova`.
const PORT: &str = "radio";
/// Interfacce su cui passano dati, con la rete di ognuna.
const INTERFACES: [(&str, &str); 3] = [
    ("wlan0", "10.0.9"),
    ("wlan0_1", "10.0.10"),
    ("wlan0_2", "10.0.11"),
];
const ECHO: u16 = 7;
/// Porta che spegne le reti per poco.
const CONTROL: u16 = 11;
/// Porta che chiede a `cargo nova` di collegare per poco il cavo di rete del computer.
const CABLE: u16 = 12;
/// Porta che chiede a `cargo nova` di inviare al computer una falsa chiusura del collegamento.
const GOODBYE: u16 = 13;
/// Velocità di 802.11n con cui trasmette: 65 Mbit/s, la più alta con un flusso solo.
const RATE: u8 = 7;
/// Una delle velocità di base.
const BASIC: u8 = 0xff;
const PAUSE: Duration = Duration::from_secs(3);
/// Forza del router per NOVA OS.
const STRENGTH: i8 = -45;

const NETWORKS: &str = "interface=wlan0
driver=nl80211
hw_mode=g
channel=6
ieee80211n=1
wmm_enabled=1
ssid=NOVA prova
wpa=2
wpa_key_mgmt=WPA-PSK
rsn_pairwise=CCMP
wpa_passphrase=buongiorno a tutti
bss=wlan0_0
ssid=NOVA aperta
bss=wlan0_1
ssid=NOVA tre
wpa=2
wpa_key_mgmt=SAE
rsn_pairwise=CCMP
ieee80211w=2
sae_password=buonasera a tutti
sae_pwe=0
bss=wlan0_2
ssid=NOVA diretta
wpa=2
wpa_key_mgmt=SAE
rsn_pairwise=CCMP
ieee80211w=2
sae_password=buonasera a tutti
sae_pwe=1
bss=wlan0_3
ssid=NOVA nascosta
ignore_broadcast_ssid=1
wpa=2
wpa_key_mgmt=WPA-PSK
rsn_pairwise=CCMP
wpa_passphrase=buonasera a tutti
";

/// Configurazione del programma che assegna gli indirizzi.
fn addresses(interface: &str, network: &str) -> String {
    format!(
        "interface {interface}
start {network}.20
end {network}.30
lease_file /leases-{interface}
pidfile /pid-{interface}
opt subnet 255.255.255.0
opt router {network}.1
opt dns {network}.1
opt lease 600
"
    )
}

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub(crate) fn run() -> Result<()> {
    for (kind, place) in [("proc", "/proc"), ("sysfs", "/sys"), ("devtmpfs", "/dev")] {
        fs::create_dir_all(place)?;
        busybox(&["mount", "-t", kind, kind, place])?;
    }
    for (name, options) in MODULES {
        let path = format!("/moduli/{name}.ko.zst");
        load_module(Path::new(&path), options).map_err(|error| format!("{name}: {error}"))?;
    }
    fs::write("/reti.conf", NETWORKS)?;
    for (interface, network) in INTERFACES {
        let path = format!("/indirizzi-{interface}.conf");
        fs::write(path, addresses(interface, network))?;
        fs::write(format!("/leases-{interface}"), "")?;
    }
    busybox(&["ip", "link", "set", "lo", "up"])?;

    let air = Air::open()?;
    let port = open_port()?;
    let requests = port.try_clone()?;
    thread::spawn(move || {
        if let Err(error) = relay(air, port) {
            println!("Radio interrotta: {error}");
        }
    });

    let (pause, paused) = channel();
    serve(ECHO, |mut stream| {
        let mut other = stream.try_clone()?;
        io::copy(&mut stream, &mut other).map(drop)
    })?;
    serve(CONTROL, move |mut stream| {
        stream.read_exact(&mut [0])?;
        let _ = Sender::send(&pause, ());
        Ok(())
    })?;
    let requests = Arc::new(requests);
    for (port, signal) in [(CABLE, 0), (GOODBYE, 1)] {
        let requests = requests.clone();
        serve(port, move |mut stream| {
            stream.read_exact(&mut [0])?;
            // Un messaggio senza contenuto. Breve com'è, non si mescola a quelli della radio.
            let envelope = Envelope { channel: 0, signal };
            let length = (Envelope::LENGTH as u16 + 1).to_be_bytes();
            (&*requests).write_all(&[&length[..], &[BASIC], &envelope.encode()].concat())
        })?;
    }
    offer(&paused)
}

fn busybox(arguments: &[&str]) -> Result<()> {
    let status = Command::new("/bin/busybox").args(arguments).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{arguments:?}: {status}").into())
    }
}

/// La porta seriale con il nome atteso.
fn open_port() -> Result<File> {
    for entry in fs::read_dir("/sys/class/virtio-ports")? {
        let entry = entry?;
        let name = fs::read_to_string(entry.path().join("name")).unwrap_or_default();
        if name.trim() == PORT {
            let path = Path::new("/dev").join(entry.file_name());
            return Ok(File::options().read(true).write(true).open(path)?);
        }
    }
    Err("porta seriale assente".into())
}

/// Porta i messaggi tra la radio e la porta seriale. Su quella ogni messaggio segue la propria lunghezza; quelli del
/// router anche la velocità: il numero di 802.11n, con il bit alto se la pausa tra i simboli è breve, oppure [`BASIC`].
fn relay(mut air: Air, mut port: File) -> Result<()> {
    let mut buffer = vec![0; 1 << 16];
    println!("Router: radio pronta");
    loop {
        let [has_sent, has_arrived] = wait([air.socket(), &port])?;
        if has_sent && let Some(sent) = air.receive(&mut buffer)? {
            let envelope = Envelope {
                channel: sent.channel,
                signal: STRENGTH,
            };
            let rate = sent
                .rate
                .map_or(BASIC, |(index, is_short)| index | u8::from(is_short) << 7);
            let length = (1 + Envelope::LENGTH + sent.frame.len()) as u16;
            let start = [&length.to_be_bytes()[..], &[rate], &envelope.encode()].concat();
            port.write_all(&[&start, &sent.frame[..]].concat())?;
        }
        if has_arrived {
            let mut length = [0; 2];
            port.read_exact(&mut length)?;
            let message = &mut buffer[..u16::from_be_bytes(length).into()];
            port.read_exact(message)?;
            if let Some((envelope, frame)) = Envelope::decode(message) {
                air.send(envelope.channel, frame)?;
            }
        }
    }
}

/// Risponde a ogni connessione in un thread.
fn serve(
    port: u16,
    answer: impl Fn(TcpStream) -> io::Result<()> + Send + Sync + 'static,
) -> io::Result<()> {
    let listener = TcpListener::bind(("0.0.0.0", port))?;
    let answer = Arc::new(answer);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let answer = answer.clone();
            thread::spawn(move || {
                if let Err(error) = answer(stream) {
                    println!("Router: porta {port}: {error}");
                }
            });
        }
    });
    Ok(())
}

/// Quanti dati di TCP Linux ha dovuto ripetere: se NOVA OS non rimettesse in ordine i gruppi, ne perderebbe.
fn repeated_segments() -> String {
    let text = fs::read_to_string("/proc/net/snmp").unwrap_or_default();
    let mut lines = text.lines().filter(|line| line.starts_with("Tcp:"));
    let (Some(names), Some(values)) = (lines.next(), lines.next()) else {
        return String::new();
    };
    let mut pairs = names.split(' ').zip(values.split(' '));
    let mut find = |wanted| pairs.find_map(|(name, value)| (name == wanted).then_some(value));
    let [sent, repeated] = ["OutSegs", "RetransSegs"]
        .map(&mut find)
        .map(Option::unwrap_or_default);
    format!("TCP: {sent} segmenti, {repeated} ripetuti")
}

/// Tiene accese le reti, tranne quando qualcuno chiede una pausa.
fn offer(paused: &Receiver<()>) -> Result<()> {
    loop {
        let mut networks = Command::new("/bin/hostapd").arg("/reti.conf").spawn()?;
        // L'ultima interfaccia: l'indirizzo si può dare solo quando ci sono tutte, e accese.
        while !Path::new("/sys/class/net/wlan0_3").exists() {
            thread::sleep(Duration::from_millis(50));
        }
        thread::sleep(Duration::from_millis(500));
        for (interface, network) in INTERFACES {
            // Dopo una pausa la prima interfaccia lo ha ancora.
            let address = format!("{network}.1/24");
            let _ = busybox(&["ip", "addr", "add", &address, "dev", interface]);
        }
        for interface in ["wlan0", "wlan0_0", "wlan0_1", "wlan0_2", "wlan0_3"] {
            fix_rate(interface, RATE).map_err(|error| format!("{interface}: {error}"))?;
        }
        // Le altre interfacce sono nuove a ogni accensione, e così chi vi assegna gli indirizzi.
        let mut addresses = Vec::new();
        for (interface, _) in INTERFACES {
            let path = format!("/indirizzi-{interface}.conf");
            let mut command = Command::new("/bin/busybox");
            addresses.push(command.args(["udhcpd", "-f", &path]).spawn()?);
        }
        println!("Router: reti accese");
        paused.recv()?;
        println!("Router: pausa. {}", repeated_segments());
        terminate(&networks)?;
        networks.wait()?;
        for mut program in addresses {
            program.kill()?;
            program.wait()?;
        }
        thread::sleep(PAUSE);
    }
}
