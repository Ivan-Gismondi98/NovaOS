//! Chiamate a Linux: moduli del kernel e messaggi radio di `mac80211_hwsim`.

use std::ffi::c_long;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::path::Path;

/// Tipo delle famiglie di messaggi, e domanda del numero di una famiglia.
const CONTROL: u16 = 16;
const GET_FAMILY: u8 = 3;
const FAMILY_ID: u16 = 1;
const FAMILY_NAME: u16 = 2;
const IS_REQUEST: u16 = 1;
const WANTS_ANSWER: u16 = 4;
const IS_NESTED: u16 = 0x8000;
const HEADER: usize = 20;

/// Comando e campi di `nl80211`, con cui Linux configura il Wi-Fi.
const SET_SENDING_RATES: u8 = 57;
const INTERFACE: u16 = 3;
const SENDING_RATES: u16 = 90;
const BAND_2_4: u16 = 0;
const HIGH_RATES: u16 = 2;

/// Comandi e campi di `mac80211_hwsim`.
const REGISTER: u8 = 1;
const FRAME: u8 = 2;
const DELIVERED: u8 = 3;
const RECEIVER: u16 = 1;
const TRANSMITTER: u16 = 2;
const CONTENT: u16 = 3;
const FLAGS: u16 = 4;
const RATE: u16 = 5;
const SIGNAL: u16 = 6;
const RATES: u16 = 7;
const COOKIE: u16 = 8;
const FREQUENCY: u16 = 19;
const RATE_FLAGS: u16 = 21;
/// La velocità è una di 802.11n, e la pausa tra i simboli è quella breve.
const IS_HIGH: u16 = 1 << 3;
const IS_SHORT: u16 = 1 << 7;
/// L'altra parte ha confermato il messaggio.
const IS_CONFIRMED: u32 = 4;

/// Forza dei messaggi di NOVA OS per il router.
const STRENGTH: i32 = -40;

fn check(result: c_long) -> io::Result<c_long> {
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(result)
    }
}

/// Carica un modulo del kernel, compresso come lo distribuisce Ubuntu.
pub(crate) fn load_module(path: &Path, options: &std::ffi::CStr) -> io::Result<()> {
    const IS_COMPRESSED: c_long = 4;
    let file = File::open(path)?;
    let file = c_long::from(file.as_raw_fd());
    // SAFETY: il file è aperto e le opzioni finiscono con uno zero, per tutta la durata della chiamata.
    let result = unsafe {
        libc::syscall(
            libc::SYS_finit_module,
            file,
            options.as_ptr(),
            IS_COMPRESSED,
        )
    };
    check(result).map(drop)
}

fn field(target: &mut Vec<u8>, kind: u16, content: &[u8]) {
    target.extend((4 + content.len() as u16).to_ne_bytes());
    target.extend(kind.to_ne_bytes());
    target.extend(content);
    target.resize(target.len().next_multiple_of(4), 0);
}

fn fields(mut data: &[u8]) -> Vec<(u16, &[u8])> {
    let mut list = Vec::new();
    while let Some((&[low, high, kind, flags], _)) = data.split_first_chunk() {
        let length = usize::from(u16::from_ne_bytes([low, high]));
        let Some(content) = data.get(4..length) else {
            break;
        };
        list.push((u16::from_ne_bytes([kind, flags & 0x3f]), content));
        data = data.get(length.next_multiple_of(4)..).unwrap_or_default();
    }
    list
}

/// Un canale verso una famiglia di messaggi, e il suo numero.
fn connect(name: &[u8]) -> io::Result<(File, u16)> {
    // SAFETY: la chiamata non usa memoria di questo programma.
    let socket = unsafe {
        libc::socket(
            libc::AF_NETLINK,
            libc::SOCK_RAW | libc::SOCK_CLOEXEC,
            libc::NETLINK_GENERIC,
        )
    };
    let socket = check(socket.into())? as i32;
    // SAFETY: il descrittore è appena stato creato e nessun altro lo usa.
    let mut socket = unsafe { File::from_raw_fd(socket) };
    let mut question = Vec::new();
    field(&mut question, FAMILY_NAME, name);
    write(&mut socket, CONTROL, IS_REQUEST, GET_FAMILY, &question)?;
    let mut buffer = vec![0; 1 << 16];
    let length = socket.read(&mut buffer)?;
    let family = fields(buffer.get(HEADER..length).unwrap_or_default())
        .into_iter()
        .find_map(|(kind, content)| (kind == FAMILY_ID).then_some(content));
    let family = family.and_then(|content| content.try_into().ok());
    let family = u16::from_ne_bytes(family.ok_or(io::ErrorKind::NotFound)?);
    Ok((socket, family))
}

fn write(
    socket: &mut File,
    family: u16,
    flags: u16,
    command: u8,
    content: &[u8],
) -> io::Result<()> {
    let mut message = Vec::new();
    message.extend((HEADER as u32 + content.len() as u32).to_ne_bytes());
    message.extend(family.to_ne_bytes());
    message.extend(flags.to_ne_bytes());
    message.extend([0; 8]);
    message.extend([command, 1, 0, 0]);
    message.extend(content);
    socket.write_all(&message)
}

/// Fissa una velocità di 802.11n per ciò che un'interfaccia trasmette, come `iw set bitrates`. Linux la usa solo verso chi
/// ha dichiarato di saperla ricevere: agli altri continua a inviare con quelle di base.
///
/// Da solo Linux proverebbe le velocità e ne misurerebbe l'esito, ma dei messaggi a gruppi `mac80211_hwsim` non lo
/// riferisce: resterebbe alla più lenta.
pub(crate) fn fix_rate(interface: &str, rate: u8) -> io::Result<()> {
    let (mut socket, family) = connect(b"nl80211\0")?;
    let index = std::fs::read_to_string(format!("/sys/class/net/{interface}/ifindex"))?;
    let index: u32 = index.trim().parse().map_err(io::Error::other)?;
    let mut rates = Vec::new();
    field(&mut rates, HIGH_RATES, &[rate]);
    let mut band = Vec::new();
    field(&mut band, BAND_2_4 | IS_NESTED, &rates);
    let mut content = Vec::new();
    field(&mut content, INTERFACE, &index.to_ne_bytes());
    field(&mut content, SENDING_RATES | IS_NESTED, &band);
    write(
        &mut socket,
        family,
        IS_REQUEST | WANTS_ANSWER,
        SET_SENDING_RATES,
        &content,
    )?;
    // Dopo l'intestazione c'è l'esito: zero, o un errore con il segno meno.
    let mut answer = [0; 1 << 12];
    let length = socket.read(&mut answer)?;
    match answer[..length].get(16..20) {
        Some(&[a, b, c, d]) => match i32::from_ne_bytes([a, b, c, d]) {
            0 => Ok(()),
            error => Err(io::Error::from_raw_os_error(-error)),
        },
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

/// Un messaggio trasmesso dal router.
pub(crate) struct Sent {
    pub(crate) channel: u8,
    /// Velocità di 802.11n scelta da Linux e pausa breve, se ne ha usata una.
    pub(crate) rate: Option<(u8, bool)>,
    pub(crate) frame: Vec<u8>,
}

/// L'aria intorno alla radio simulata del router.
pub(crate) struct Air {
    socket: File,
    family: u16,
    /// Indirizzo della radio, noto dopo il primo messaggio.
    radio: Option<Vec<u8>>,
    channel: u8,
}

impl Air {
    pub(crate) fn open() -> io::Result<Self> {
        let (socket, family) = connect(b"MAC80211_HWSIM\0")?;
        let mut air = Self {
            socket,
            family,
            radio: None,
            channel: 0,
        };
        air.write(REGISTER, &[])?;
        Ok(air)
    }

    pub(crate) fn socket(&self) -> &File {
        &self.socket
    }

    fn write(&mut self, command: u8, content: &[u8]) -> io::Result<()> {
        write(&mut self.socket, self.family, IS_REQUEST, command, content)
    }

    /// Attende un messaggio del router e gli conferma che è arrivato. `None` se era altro.
    pub(crate) fn receive(&mut self, buffer: &mut [u8]) -> io::Result<Option<Sent>> {
        let length = self.socket.read(buffer)?;
        let Some((header, content)) = buffer[..length].split_first_chunk::<HEADER>() else {
            return Ok(None);
        };
        if u16::from_ne_bytes([header[4], header[5]]) != self.family || header[16] != FRAME {
            return Ok(None);
        }
        let list = fields(content);
        let find = |kind| {
            list.iter()
                .find(|field| field.0 == kind)
                .map(|field| field.1)
        };
        let number = |kind| Some(u32::from_ne_bytes(find(kind)?.try_into().ok()?));
        let (Some(radio), Some(frame), Some(cookie), Some(rates)) =
            (find(TRANSMITTER), find(CONTENT), find(COOKIE), find(RATES))
        else {
            return Ok(None);
        };
        let (Some(flags), Some(frequency)) = (number(FLAGS), number(FREQUENCY)) else {
            return Ok(None);
        };
        // Per ogni tentativo un numero e due byte di indicazioni. Conta il primo.
        let rate = find(RATE_FLAGS).and_then(<[u8]>::first_chunk);
        let rate = rate.and_then(|&[index, low, high]| {
            let flags = u16::from_ne_bytes([low, high]);
            (flags & IS_HIGH != 0).then_some((index, flags & IS_SHORT != 0))
        });
        let mut rates = rates.to_vec();
        // Trasmesso una volta sola, alla prima velocità.
        if let Some(count) = rates.get_mut(1) {
            *count = 1;
        }
        let mut answer = Vec::new();
        field(&mut answer, TRANSMITTER, radio);
        field(&mut answer, FLAGS, &(flags | IS_CONFIRMED).to_ne_bytes());
        field(&mut answer, SIGNAL, &STRENGTH.to_ne_bytes());
        field(&mut answer, RATES, &rates);
        field(&mut answer, COOKIE, cookie);
        self.radio = Some(radio.to_vec());
        self.channel = (frequency.saturating_sub(2407) / 5) as u8;
        self.write(DELIVERED, &answer)?;
        Ok(Some(Sent {
            channel: self.channel,
            rate,
            frame: frame.to_vec(),
        }))
    }

    /// Fa arrivare un messaggio al router, se è sul suo canale.
    pub(crate) fn send(&mut self, channel: u8, frame: &[u8]) -> io::Result<()> {
        let Some(radio) = self.radio.as_ref().filter(|_| channel == self.channel) else {
            return Ok(());
        };
        let mut message = Vec::new();
        field(&mut message, RECEIVER, radio);
        field(&mut message, CONTENT, frame);
        field(&mut message, RATE, &0_u32.to_ne_bytes());
        field(&mut message, SIGNAL, &STRENGTH.to_ne_bytes());
        let frequency = 2407 + 5 * u32::from(channel);
        field(&mut message, FREQUENCY, &frequency.to_ne_bytes());
        self.write(FRAME, &message)
    }
}

/// Attende che si possa leggere da uno dei due file, e dice da quali.
pub(crate) fn wait(files: [&File; 2]) -> io::Result<[bool; 2]> {
    let mut list = files.map(|file| libc::pollfd {
        fd: file.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    });
    // SAFETY: l'elenco è valido per tutta la chiamata, e i file restano aperti.
    let result = unsafe { libc::poll(list.as_mut_ptr(), list.len() as libc::nfds_t, -1) };
    check(result.into())?;
    Ok(list.map(|entry| entry.revents != 0))
}

/// Chiede a un programma di finire, e gli lascia il tempo di salutare.
pub(crate) fn terminate(process: &std::process::Child) -> io::Result<()> {
    // SAFETY: la chiamata non usa memoria di questo programma.
    check(unsafe { libc::kill(process.id() as libc::pid_t, libc::SIGTERM) }.into()).map(drop)
}
