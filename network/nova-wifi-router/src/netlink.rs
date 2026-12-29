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
const HEADER: usize = 20;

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

/// Un messaggio trasmesso dal router.
pub(crate) struct Sent {
    pub(crate) channel: u8,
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
        let socket = unsafe { File::from_raw_fd(socket) };
        let mut air = Self {
            socket,
            family: CONTROL,
            radio: None,
            channel: 0,
        };
        let mut question = Vec::new();
        field(&mut question, FAMILY_NAME, b"MAC80211_HWSIM\0");
        air.write(GET_FAMILY, &question)?;
        let mut buffer = vec![0; 1 << 16];
        let length = air.socket.read(&mut buffer)?;
        let family = fields(buffer.get(HEADER..length).unwrap_or_default())
            .into_iter()
            .find_map(|(kind, content)| (kind == FAMILY_ID).then_some(content));
        let family = family.and_then(|content| content.try_into().ok());
        air.family = u16::from_ne_bytes(family.ok_or(io::ErrorKind::NotFound)?);
        air.write(REGISTER, &[])?;
        Ok(air)
    }

    pub(crate) fn socket(&self) -> &File {
        &self.socket
    }

    fn write(&mut self, command: u8, content: &[u8]) -> io::Result<()> {
        let mut message = Vec::new();
        message.extend((HEADER as u32 + content.len() as u32).to_ne_bytes());
        message.extend(self.family.to_ne_bytes());
        message.extend(IS_REQUEST.to_ne_bytes());
        message.extend([0; 8]);
        message.extend([command, 1, 0, 0]);
        message.extend(content);
        self.socket.write_all(&message)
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
