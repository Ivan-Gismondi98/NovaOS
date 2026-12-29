//! Avvio del router e risposte a chi si collega.

use std::error::Error;
use std::ffi::CStr;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use nova_radio::Envelope;

use crate::netlink::{Air, load_module, terminate, wait};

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
const ADDRESS: &str = "10.0.9.1/24";
const ECHO: u16 = 7;
/// Porta che spegne le reti per poco.
const CONTROL: u16 = 11;
/// Porta che chiede a `cargo nova` di collegare per poco il cavo di rete del computer.
const CABLE: u16 = 12;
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
";
const ADDRESSES: &str = "interface wlan0
start 10.0.9.20
end 10.0.9.30
lease_file /leases
opt subnet 255.255.255.0
opt router 10.0.9.1
opt dns 10.0.9.1
opt lease 600
";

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
    fs::write("/indirizzi.conf", ADDRESSES)?;
    fs::write("/leases", "")?;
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
    serve(CABLE, move |mut stream| {
        stream.read_exact(&mut [0])?;
        // Un messaggio senza contenuto. Breve com'è, non si mescola a quelli della radio.
        let envelope = Envelope {
            channel: 0,
            signal: 0,
        };
        let length = (Envelope::LENGTH as u16).to_be_bytes();
        (&requests).write_all(&[&length[..], &envelope.encode()].concat())
    })?;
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

/// Porta i messaggi tra la radio e la porta seriale. Su quella ogni messaggio segue la propria lunghezza.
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
            let length = (Envelope::LENGTH + sent.frame.len()) as u16;
            let start = [&length.to_be_bytes()[..], &envelope.encode()].concat();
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

/// Tiene accese le reti, tranne quando qualcuno chiede una pausa.
fn offer(paused: &Receiver<()>) -> Result<()> {
    let mut addresses: Option<Child> = None;
    loop {
        let mut networks = Command::new("/bin/hostapd").arg("/reti.conf").spawn()?;
        // Vale solo quando l'interfaccia è accesa.
        thread::sleep(Duration::from_millis(500));
        // Dopo una pausa c'è già.
        let _ = busybox(&["ip", "addr", "add", ADDRESS, "dev", "wlan0"]);
        if addresses.is_none() {
            let mut command = Command::new("/bin/busybox");
            command.args(["udhcpd", "-f", "/indirizzi.conf"]);
            addresses = Some(command.spawn()?);
            println!("Router: reti accese");
        }
        paused.recv()?;
        println!("Router: pausa");
        terminate(&networks)?;
        networks.wait()?;
        thread::sleep(PAUSE);
    }
}
