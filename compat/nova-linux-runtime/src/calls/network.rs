//! Prese: collegamento, messaggi e opzioni.

use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::OnceCell;
use core::net::SocketAddr;
use core::time::Duration;

use nova_linux_abi::{Errno, IPV4, IPV6, MAX_ADDRESS, address_family, read_address, write_address};
use nova_rt::queue::MAX_RECORD;

use super::signals::PIPE;
use super::{HERE, Linux, MAX_PARTS, USER};
use crate::files::{Files, INPUT, OUTPUT, Open, Source, flags};
use crate::link::{Carried, LinkKind, PART, Received};
use crate::local::Local;
use crate::sockets::Socket;
use crate::threads::{Event, Pause};

const LOCAL: u64 = 1;
const STREAM: u64 = 1;
const MESSAGES: u64 = 2;

/// Opzioni di invio e ricezione.
const PEEK: u64 = 2;
const TRUNCATED: u64 = 0x20;
const NO_WAIT: u64 = 0x40;
const NO_SIGNAL: u64 = 0x4000;
/// Riguarda i descrittori ricevuti.
const CLOSE_ON_EXEC: u64 = 0x4000_0000;

/// Livello e tipo dei dati di controllo che consegnano file.
const FILES: u64 = 1 << 32 | 1;
/// Processo e utente di chi invia.
const CREDENTIALS: u64 = 2 << 32 | 1;

/// Livelli delle opzioni.
const SOCKET: u64 = 1;
const TCP: u64 = 6;
/// Opzione: ogni messaggio porta con sé il processo che lo invia.
const WANTS_SENDER: u64 = 16;

/// `msghdr`: indirizzo e lunghezza del nome, delle parti e dei dati di controllo, poi le opzioni.
type Header = [u64; 7];

impl Linux {
    pub(super) fn create_socket(
        &mut self,
        family: u64,
        options: u64,
        protocol: u64,
    ) -> Result<u64, Errno> {
        const UDP: u64 = 17;
        if family == LOCAL && options & 0xf == STREAM {
            return self
                .files
                .add(Source::Local(OnceCell::new()), options & !0xf);
        }
        let is_ipv6 = match u16::try_from(family) {
            Ok(IPV4) => false,
            Ok(IPV6) => true,
            _ => return Err(Errno::NoFamily),
        };
        // Le altre opzioni hanno gli stessi valori di quelle dei file.
        let is_stream = match (options & 0xf, protocol) {
            (STREAM, 0 | TCP) => true,
            (MESSAGES, 0 | UDP) => false,
            _ => return Err(Errno::NoProtocol),
        };
        self.files.network()?;
        let socket = Source::Socket(Socket::new(is_ipv6, is_stream));
        self.files.add(socket, options & !0xf)
    }

    /// Prese collegate tra loro.
    pub(super) fn pair(&mut self, family: u64, options: u64, address: u64) -> Result<u64, Errno> {
        if family != LOCAL {
            return Err(Errno::NoFamily);
        }
        let kind = LinkKind::from_number(options & 0xf).ok_or(Errno::NoSocketKind)?;
        let options = options & !0xf;
        if options & !(flags::NO_WAIT | flags::CLOSE_ON_EXEC) != 0 {
            return Err(Errno::Invalid);
        }
        let files = self.files.pair(kind, self.processes.number, options)?;
        self.write_files(address, files)
    }

    fn address(&self, address: u64, length: u64) -> Result<SocketAddr, Errno> {
        let data = self.memory.read(address, length.min(MAX_ADDRESS as u64))?;
        read_address(data).ok_or(match address_family(data) {
            Some(IPV4 | IPV6) | None => Errno::Invalid,
            Some(_) => Errno::NoFamily,
        })
    }

    /// Scrive un indirizzo, se il programma lo vuole, e la sua lunghezza intera.
    fn write_socket_address(
        &mut self,
        address: SocketAddr,
        is_ipv6: bool,
        target: u64,
        length: u64,
    ) -> Result<(), Errno> {
        if target == 0 {
            return Ok(());
        }
        let mut data = [0; MAX_ADDRESS];
        let count = write_address(address, is_ipv6, &mut data);
        let room = self.read_number(length)?;
        let written = count.min(room as usize);
        self.memory
            .write(target, written as u64)?
            .copy_from_slice(&data[..written]);
        self.write_number(length, count as u32)
    }

    fn read_number(&self, address: u64) -> Result<u32, Errno> {
        let bytes = self.memory.read(address, 4)?;
        bytes
            .first_chunk()
            .map(|bytes| u32::from_le_bytes(*bytes))
            .ok_or(Errno::Fault)
    }

    fn write_number(&mut self, address: u64, value: u32) -> Result<(), Errno> {
        let target = self.memory.write(address, 4)?;
        target.copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    fn is_ipv6(&self, file: u64) -> Result<bool, Errno> {
        self.files
            .with_socket(file, 0, |socket, _, _| Ok(socket.is_ipv6))
    }

    pub(super) fn connect(&mut self, file: u64, address: u64, length: u64) -> Result<u64, Errno> {
        /// Al posto di un indirizzo annulla il collegamento.
        const NONE: u16 = 0;
        let open = self.files.get(file)?;
        if let Source::Local(_) = &open.source {
            return self.connect_local(&open, address, length);
        }
        let family = address_family(self.memory.read(address, length.min(2))?);
        let remote = match family {
            Some(NONE) => None,
            _ => Some(self.address(address, length)?),
        };
        let result = (self.files).with_socket(file, 1, |socket, network, changed| {
            socket.connect(network, remote, changed)
        });
        match result {
            Err(Errno::InProgress | Errno::Already) if self.files.get(file)?.waits() => {
                self.pause_for(file, OUTPUT, None)
            }
            result => result.map(|()| 0),
        }
    }

    /// Nome di una presa locale: un percorso, o uno zero seguito da altri byte. Può essere vuoto.
    fn local_name(&self, address: u64, length: u64) -> Result<Vec<u8>, Errno> {
        /// `sockaddr_un`.
        const LONGEST: u64 = 110;
        let data = self.memory.read(address, length.min(LONGEST))?;
        let (family, path) = data.split_first_chunk().ok_or(Errno::Invalid)?;
        if u64::from(u16::from_le_bytes(*family)) != LOCAL {
            return Err(Errno::NoFamily);
        }
        if path.first() == Some(&0) {
            return Ok(path.to_vec());
        }
        let path = path.split(|byte| *byte == 0).next();
        Ok(path.unwrap_or_default().to_vec())
    }

    /// Raggiunge le prese di finestre, suono e portale, e quelle offerte da questo processo o da chi lo ha avviato.
    fn connect_local(&mut self, open: &Rc<Open>, address: u64, length: u64) -> Result<u64, Errno> {
        let Source::Local(local) = &open.source else {
            return Err(Errno::NotSocket);
        };
        let mut path = self.local_name(address, length)?;
        if local.get().is_some() {
            return Err(Errno::AlreadyConnected);
        }
        let new = match Local::open(&path, &self.files) {
            Err(Errno::NotFound) if !path.is_empty() => {
                if path[0] != 0 {
                    path = self.files.resolve(HERE, &path)?;
                    let file = self.files.open(path.clone(), flags::READ_ONLY)?;
                    self.files.close(file)?;
                }
                let number = self.processes.number;
                return self.files.reach(open, &path, number).map(|()| 0);
            }
            new => new?,
        };
        local.get_or_init(|| new);
        Ok(0)
    }

    /// Un programma può offrire una presa ai processi che avvia. Le altre applicazioni non la vedono. Il suo file esiste,
    /// perché può volerne cambiare i permessi.
    fn bind_local(&mut self, open: &Rc<Open>, address: u64, length: u64) -> Result<u64, Errno> {
        let Source::Local(local) = &open.source else {
            return Err(Errno::NotSocket);
        };
        let mut path = self.local_name(address, length)?;
        if local.get().is_some() {
            return Err(Errno::Invalid);
        }
        if path.first().is_some_and(|first| *first != 0) {
            path = self.files.resolve(HERE, &path)?;
            let options = flags::WRITE_ONLY | flags::CREATE | flags::NEW;
            let file = self
                .files
                .open(path.clone(), options)
                .map_err(|error| match error {
                    Errno::Exists => Errno::AddressInUse,
                    error => error,
                })?;
            self.files.close(file)?;
        }
        let number = self.processes.number;
        self.files.offer(open, path, number).map(|()| 0)
    }

    /// Invia byte e file a una presa locale, che prende sempre tutto.
    pub(super) fn send_local(
        &self,
        open: &Open,
        data: &[u8],
        files: Vec<Rc<Open>>,
    ) -> Result<u64, Errno> {
        let Source::Local(local) = &open.source else {
            return Err(Errno::NotSocket);
        };
        self.files.count(open, 1);
        let local = local.get().ok_or(Errno::NotConnected)?;
        let count = local.send(data, files)?;
        // Un altro thread può attendere la risposta.
        self.files.count(open, 0);
        self.files.moved.borrow_mut().push(open);
        Ok(count as u64)
    }

    /// File indicati dai dati di controllo di un messaggio.
    fn attached(&self, address: u64, length: u64) -> Result<Vec<Rc<Open>>, Errno> {
        /// Lunghezza, livello e tipo.
        const HEAD: usize = 16;
        const LONGEST: u64 = 4096;
        if length > LONGEST {
            return Err(Errno::Invalid);
        }
        let mut files = Vec::new();
        let mut rest = self.memory.read(address, length)?;
        while let Some((head, _)) = rest.split_first_chunk::<HEAD>() {
            let words = head.as_chunks::<8>().0;
            let [size, kind] = [words[0], words[1]].map(u64::from_le_bytes);
            let size = usize::try_from(size).map_err(|_| Errno::Invalid)?;
            let part = rest.get(HEAD..size).ok_or(Errno::Invalid)?;
            match kind {
                FILES => {}
                // Chi invia lo si conosce già.
                CREDENTIALS => {
                    rest = rest.get(size.next_multiple_of(8)..).unwrap_or_default();
                    continue;
                }
                _ => return Err(Errno::Invalid),
            }
            for number in part.as_chunks().0 {
                let open = self.files.get(u32::from_le_bytes(*number).into())?;
                files.push(open);
            }
            rest = rest.get(size.next_multiple_of(8)..).unwrap_or_default();
        }
        Ok(files)
    }

    fn receive_local(
        &mut self,
        file: u64,
        address: u64,
        mut header: Header,
        options: u64,
    ) -> Result<u64, Errno> {
        let open = self.files.get(file)?;
        let Source::Local(local) = &open.source else {
            return Err(Errno::NotSocket);
        };
        let [_, _, list, count, ..] = header;
        let parts = self.parts(list, count)?;
        let mut limit = 0;
        for [start, length] in &parts {
            self.memory.write(*start, *length)?;
            limit += *length as usize;
        }
        self.files.count(&open, 0);
        let local = local.get().ok_or(Errno::NotConnected)?;
        let (data, files) = match local.receive(limit, &self.files.changed) {
            Err(Errno::TryAgain) if options & NO_WAIT == 0 && open.waits() => {
                return self.pause_for(file, INPUT, None);
            }
            result => result?,
        };
        self.scatter(&parts, &data)?;
        header[1] = 0;
        self.write_control(&mut header, None, files, options)?;
        self.memory.write_words(address, &header)?;
        Ok(data.len() as u64)
    }

    /// Divide i byte ricevuti tra le parti scelte dal programma. Restituisce quanti non hanno trovato posto.
    fn scatter(&mut self, parts: &[[u64; 2]], data: &[u8]) -> Result<usize, Errno> {
        let mut rest = data;
        for [start, length] in parts {
            let part;
            (part, rest) = rest.split_at(rest.len().min(*length as usize));
            self.memory
                .write(*start, part.len() as u64)?
                .copy_from_slice(part);
        }
        Ok(rest.len())
    }

    /// Consegna file aperti e processo che li ha inviati, per quanto c'è posto.
    fn write_control(
        &mut self,
        header: &mut Header,
        sender: Option<u64>,
        files: Vec<Rc<Open>>,
        options: u64,
    ) -> Result<(), Errno> {
        /// Mancava lo spazio.
        const LOST: u64 = 8;
        let [_, _, _, _, control, room, _] = *header;
        let mut used = 0;
        header[6] = 0;
        if let Some(sender) = sender {
            /// Processo, utente e gruppo, dopo lunghezza e tipo.
            const LENGTH: u64 = 16 + 12;
            if room >= LENGTH {
                self.memory.write_words(control, &[LENGTH, CREDENTIALS])?;
                for (index, value) in [sender, USER, USER].into_iter().enumerate() {
                    self.write_number(control + 16 + 4 * index as u64, value as u32)?;
                }
                used = LENGTH.next_multiple_of(8).min(room);
            } else {
                header[6] = LOST;
            }
        }
        if !files.is_empty() {
            let fitting = (room - used).saturating_sub(16) as usize / 4;
            if fitting < files.len() {
                header[6] = LOST;
            }
            let closes = options & CLOSE_ON_EXEC != 0;
            let mut numbers = Vec::new();
            for file in files.into_iter().take(fitting) {
                let number = self.files.accept_file(file, closes)?;
                numbers.extend((number as u32).to_le_bytes());
            }
            if !numbers.is_empty() {
                let length = 16 + numbers.len() as u64;
                let start = control + used;
                self.memory.write_words(start, &[length, FILES])?;
                self.memory
                    .write(start + 16, numbers.len() as u64)?
                    .copy_from_slice(&numbers);
                used = (used + length.next_multiple_of(8)).min(room);
            }
        }
        header[5] = used;
        Ok(())
    }

    /// Invia un messaggio e i suoi file a una presa collegata.
    fn send_link(
        &mut self,
        file: u64,
        data: &[u8],
        files: &[Rc<Open>],
        options: u64,
    ) -> Result<u64, Errno> {
        /// Pausa prima di riprovare, quando il kernel per ora non accetta proprio quei file.
        const RETRY: Duration = Duration::from_millis(2);
        let open = self.files.get(file)?;
        let Source::Link(link) = &open.source else {
            return Err(Errno::NotSocket);
        };
        self.files.count(&open, 1);
        let files = files.iter().map(|file| self.files.export(file));
        let files = files.collect::<Result<Vec<Carried>, _>>()?;
        let has_files = !files.is_empty();
        match link.send(data, files, self.processes.number) {
            Err(Errno::TryAgain) if options & NO_WAIT == 0 && open.waits() => {
                let result = self.pause_for(file, OUTPUT, open.timeout(true));
                if has_files
                    && link.has_room()
                    && let Some(pause) = &mut self.pause
                {
                    // Il posto c'è, quindi attenderlo non servirebbe.
                    *pause = Pause::new(Event::Nothing, Some(nova_rt::now() + RETRY));
                }
                result
            }
            Err(Errno::Pipe) if options & NO_SIGNAL == 0 => {
                self.raise(PIPE);
                Err(Errno::Pipe)
            }
            result => result.map(|count| count as u64),
        }
    }

    /// Riceve da una presa collegata. `None` se deve attendere.
    fn receive_link(
        &mut self,
        file: u64,
        parts: &[[u64; 2]],
        options: u64,
    ) -> Result<Option<Received>, Errno> {
        let open = self.files.get(file)?;
        let Source::Link(link) = &open.source else {
            return Err(Errno::NotSocket);
        };
        let mut limit = 0;
        for [start, length] in parts {
            self.memory.write(*start, *length)?;
            limit = (limit + *length as usize).min(MAX_RECORD);
        }
        self.files.count(&open, 0);
        let mut data = vec![0; limit];
        match link.receive(&mut data, options & PEEK != 0) {
            Err(Errno::TryAgain) if options & NO_WAIT == 0 && open.waits() => self
                .pause_for(file, INPUT, open.timeout(false))
                .map(|_| None),
            Err(error) => Err(error),
            Ok(received) => {
                self.scatter(parts, &data[..received.length])?;
                Ok(Some(received))
            }
        }
    }

    /// Come `recvmsg`, per una presa collegata.
    fn receive_link_header(
        &mut self,
        file: u64,
        address: u64,
        mut header: Header,
        options: u64,
    ) -> Result<u64, Errno> {
        let parts = self.parts(header[2], header[3])?;
        let Some(received) = self.receive_link(file, &parts, options)? else {
            return Ok(0);
        };
        let open = self.files.get(file)?;
        let Source::Link(link) = &open.source else {
            return Err(Errno::NotSocket);
        };
        let mut files = Vec::new();
        for file in received.files {
            let open = self.files.import(file).ok_or(Errno::Io)?;
            // Un file intanto scomparso non ha più contenuto.
            files.push(open.unwrap_or_else(Open::empty));
        }
        let is_real = received.sender != 0;
        let sender = (is_real && link.wants_sender.get()).then_some(received.sender);
        header[1] = 0;
        self.write_control(&mut header, sender, files, options)?;
        let is_cut = link.kind != LinkKind::Stream && received.whole > received.length;
        if is_cut {
            header[6] |= TRUNCATED;
        }
        self.memory.write_words(address, &header)?;
        let is_whole = is_cut && options & TRUNCATED != 0;
        Ok(if is_whole {
            received.whole
        } else {
            received.length
        } as u64)
    }

    /// Ripete la chiamata quando il file è pronto, o alla scadenza.
    fn pause_for(
        &mut self,
        file: u64,
        event: u16,
        timeout: Option<Duration>,
    ) -> Result<u64, Errno> {
        let deadline = self.thread.progress.deadline(|| Ok(timeout))?;
        if crate::threads::is_past(deadline) {
            return Err(Errno::TryAgain);
        }
        let open = self.files.get(file)?;
        self.pause = Some(Files::pause(vec![(open, event)], deadline));
        Ok(0)
    }

    pub(super) fn bind(&mut self, file: u64, address: u64, length: u64) -> Result<u64, Errno> {
        let open = self.files.get(file)?;
        if let Source::Local(_) = &open.source {
            return self.bind_local(&open, address, length);
        }
        let local = self.address(address, length)?;
        self.files
            .with_socket(file, 0, |socket, network, _| socket.bind(network, local))
            .map(|()| 0)
    }

    pub(super) fn listen_on(&mut self, file: u64) -> Result<u64, Errno> {
        match &self.files.get(file)?.source {
            Source::Door(_) => return Ok(0),
            Source::Local(_) => return Err(Errno::Invalid),
            _ => {}
        }
        self.files
            .with_socket(file, 0, |socket, network, _| socket.listen(network))
            .map(|()| 0)
    }

    pub(super) fn accept(
        &mut self,
        file: u64,
        target: u64,
        length: u64,
        options: u64,
    ) -> Result<u64, Errno> {
        let open = self.files.get(file)?;
        if let Source::Door(_) | Source::Local(_) = &open.source {
            return match self.files.accept_link(&open, options) {
                Err(Errno::TryAgain) if open.waits() => self.pause_for(file, INPUT, None),
                Err(error) => Err(error),
                Ok(new) => {
                    // Chi si collega non ha un nome: solo la famiglia.
                    let result = match target {
                        0 => Ok(0),
                        _ => self.socket_name(new, target, length, true),
                    };
                    if result.is_err() {
                        self.files.close(new)?;
                    }
                    result.map(|_| new)
                }
            };
        }
        let (new, remote) = match self.files.accept(file, options) {
            Err(Errno::TryAgain) if open.waits() => {
                return self.pause_for(file, INPUT, open.timeout(false));
            }
            result => result?,
        };
        let is_ipv6 = self.is_ipv6(new)?;
        if let Err(error) = self.write_socket_address(remote, is_ipv6, target, length) {
            self.files.close(new)?;
            return Err(error);
        }
        Ok(new)
    }

    /// Indirizzo locale o dell'altra parte.
    pub(super) fn socket_name(
        &mut self,
        file: u64,
        target: u64,
        length: u64,
        is_remote: bool,
    ) -> Result<u64, Errno> {
        if let Source::Link(_) | Source::Door(_) = &self.files.get(file)?.source {
            // Il nome non si riporta: solo la famiglia.
            let count = self.read_number(length)?.min(2);
            self.memory
                .write(target, count.into())?
                .copy_from_slice(&(LOCAL as u16).to_le_bytes()[..count as usize]);
            return self.write_number(length, 2).map(|()| 0);
        }
        let (address, is_ipv6) = self.files.with_socket(file, 0, |socket, network, _| {
            let address = if is_remote {
                socket.remote()
            } else {
                socket.local(network)
            };
            Ok((address?, socket.is_ipv6))
        })?;
        self.write_socket_address(address, is_ipv6, target, length)
            .map(|()| 0)
    }

    pub(super) fn shut_down(&mut self, file: u64, how: u64) -> Result<u64, Errno> {
        let (receives, sends) = match how {
            0 => (true, false),
            1 => (false, true),
            2 => (true, true),
            _ => return Err(Errno::Invalid),
        };
        let open = self.files.get(file)?;
        if let Source::Link(link) = &open.source {
            self.files.count(&open, 1);
            self.files.changed.set(true);
            return match link.shut_down(receives, sends, self.processes.number) {
                Err(Errno::TryAgain) => self.pause_for(file, OUTPUT, None),
                result => result.map(|()| 0),
            };
        }
        self.files
            .with_socket(file, 1, |socket, _, _| socket.shut_down(receives, sends))
            .map(|()| 0)
    }

    /// Vero se la presa scambia messaggi e non un flusso di byte.
    fn has_messages(&self, file: u64) -> Result<bool, Errno> {
        let open = self.files.get(file)?;
        match &open.source {
            Source::Socket(socket) => Ok(!socket.is_stream),
            Source::Link(_) | Source::Local(_) | Source::Door(_) => Ok(false),
            _ => Err(Errno::NotSocket),
        }
    }

    pub(super) fn send_to(&mut self, arguments: [u64; 6]) -> Result<u64, Errno> {
        let [file, address, length, options, name, name_length] = arguments;
        if options & !(NO_WAIT | NO_SIGNAL) != 0 {
            return Err(Errno::Invalid);
        }
        let waits = options & NO_WAIT == 0;
        if self.has_messages(file)? {
            let remote = match name {
                0 => None,
                _ => Some(self.address(name, name_length)?),
            };
            let data = self.memory.read(address, length)?.to_vec();
            return self.send_message(file, &data, remote, waits);
        }
        self.send_bytes(file, address, length, options)
    }

    /// Un indirizzo, se c'è, si ignora: la presa è già collegata.
    fn send_bytes(
        &mut self,
        file: u64,
        address: u64,
        length: u64,
        options: u64,
    ) -> Result<u64, Errno> {
        let result = self.write_file(file, address, length, options & NO_WAIT == 0);
        if result == Err(Errno::Pipe) && options & NO_SIGNAL == 0 {
            self.raise(PIPE);
        }
        result
    }

    fn send_message(
        &mut self,
        file: u64,
        data: &[u8],
        remote: Option<SocketAddr>,
        waits: bool,
    ) -> Result<u64, Errno> {
        let result = (self.files).with_socket(file, 1, |socket, network, changed| {
            socket.send(network, data, remote, changed)
        });
        let open = self.files.get(file)?;
        match result {
            Err(Errno::TryAgain) if waits && open.waits() => {
                self.pause_for(file, OUTPUT, open.timeout(true))
            }
            result => result.map(|count| count as u64),
        }
    }

    pub(super) fn receive_from(&mut self, arguments: [u64; 6]) -> Result<u64, Errno> {
        let [file, address, length, options, name, name_length] = arguments;
        if options & !(PEEK | TRUNCATED | NO_WAIT | NO_SIGNAL | CLOSE_ON_EXEC) != 0 {
            return Err(Errno::Invalid);
        }
        if let Source::Link(link) = &self.files.get(file)?.source {
            let Some(received) = self.receive_link(file, &[[address, length]], options)? else {
                return Ok(0);
            };
            if name_length != 0 {
                self.write_number(name_length, 0)?;
            }
            let is_whole = options & TRUNCATED != 0 && link.kind != LinkKind::Stream;
            return Ok(if is_whole {
                received.whole
            } else {
                received.length
            } as u64);
        }
        if !self.has_messages(file)? {
            let count = self.receive_bytes(file, address, length, options)?;
            if name_length != 0 && self.pause.is_none() {
                self.write_number(name_length, 0)?;
            }
            return Ok(count);
        }
        self.memory.write(address, length)?;
        let Some((data, remote)) = self.receive_message(file, options)? else {
            return Ok(0);
        };
        let count = data.len().min(length as usize);
        self.memory
            .write(address, count as u64)?
            .copy_from_slice(&data[..count]);
        let is_ipv6 = self.is_ipv6(file)?;
        self.write_socket_address(remote, is_ipv6, name, name_length)?;
        let is_whole = options & TRUNCATED != 0;
        Ok(if is_whole { data.len() } else { count } as u64)
    }

    fn receive_bytes(
        &mut self,
        file: u64,
        address: u64,
        length: u64,
        options: u64,
    ) -> Result<u64, Errno> {
        let waits = options & NO_WAIT == 0;
        if options & PEEK == 0 {
            return self.read_file(file, address, length, waits);
        }
        let open = self.files.get(file)?;
        let target = self.memory.write(address, length)?;
        let result = (self.files).with_socket(file, 0, |socket, network, changed| {
            socket.receive(network, target, true, changed)
        });
        match result {
            Err(Errno::TryAgain) if waits && open.waits() => {
                self.pause_for(file, INPUT, open.timeout(false))
            }
            result => result.map(|count| count as u64),
        }
    }

    /// `None` se deve attendere.
    fn receive_message(
        &mut self,
        file: u64,
        options: u64,
    ) -> Result<Option<(Vec<u8>, SocketAddr)>, Errno> {
        let peeks = options & PEEK != 0;
        let result = (self.files).with_socket(file, 0, |socket, network, changed| {
            socket.receive_message(network, peeks, changed)
        });
        let open = self.files.get(file)?;
        match result {
            Err(Errno::TryAgain) if options & NO_WAIT == 0 && open.waits() => self
                .pause_for(file, INPUT, open.timeout(false))
                .map(|_| None),
            result => result.map(Some),
        }
    }

    /// Parti di memoria indicate da un elenco.
    fn parts(&self, list: u64, count: u64) -> Result<Vec<[u64; 2]>, Errno> {
        if count > MAX_PARTS {
            return Err(Errno::MessageSize);
        }
        (0..count)
            .map(|index| self.memory.read_words(list.wrapping_add(index * 16)))
            .collect()
    }

    pub(super) fn send_header(
        &mut self,
        file: u64,
        address: u64,
        options: u64,
    ) -> Result<u64, Errno> {
        /// Più del messaggio più lungo: chi supera il limite della rete riceve l'errore da lei.
        const LONGEST: usize = 1 << 16;
        if options & !(NO_WAIT | NO_SIGNAL) != 0 {
            return Err(Errno::Invalid);
        }
        let header: Header = self.memory.read_words(address)?;
        let [name, name_length, list, count, files, control, _] = header;
        let open = self.files.get(file)?;
        if let Source::Local(_) = &open.source {
            let files = self.attached(files, control)?;
            // Per la presa delle finestre gli altri non hanno senso.
            let is_useful =
                |open: &Rc<Open>| matches!(open.source, Source::Memory(..) | Source::Writer(_));
            if !files.iter().all(is_useful) {
                return Err(Errno::NotSupported);
            }
            let mut data = Vec::new();
            for [start, length] in self.parts(list, count)? {
                // Ciò che non trova posto si invia con la prossima chiamata.
                let room = (LONGEST - data.len()) as u64;
                data.extend_from_slice(self.memory.read(start, length.min(room))?);
            }
            return self.send_local(&open, &data, files);
        }
        if let Source::Link(link) = &open.source {
            let files = self.attached(files, control)?;
            let mut data = Vec::new();
            for [start, length] in self.parts(list, count)? {
                let length = if link.kind == LinkKind::Stream {
                    // Il resto si invia con la prossima chiamata.
                    length.min((PART - data.len()) as u64)
                } else if data.len() as u64 + length <= MAX_RECORD as u64 {
                    length
                } else {
                    return Err(Errno::MessageSize);
                };
                data.extend_from_slice(self.memory.read(start, length)?);
            }
            return self.send_link(file, &data, &files, options);
        }
        if !self.has_messages(file)? {
            // File da consegnare all'altra parte: nessuno potrebbe riceverli.
            if control != 0 {
                return Err(Errno::Invalid);
            }
            return self.first_part(list, count, |linux, address, length| {
                linux.send_bytes(file, address, length, options)
            });
        }
        let mut data = Vec::new();
        for [start, length] in self.parts(list, count)? {
            if data.len() as u64 + length > LONGEST as u64 {
                return Err(Errno::MessageSize);
            }
            data.extend_from_slice(self.memory.read(start, length)?);
        }
        let remote = match name {
            0 => None,
            _ => Some(self.address(name, name_length & 0xffff_ffff)?),
        };
        self.send_message(file, &data, remote, options & NO_WAIT == 0)
    }

    pub(super) fn receive_header(
        &mut self,
        file: u64,
        address: u64,
        options: u64,
    ) -> Result<u64, Errno> {
        if options & !(PEEK | TRUNCATED | NO_WAIT | NO_SIGNAL | CLOSE_ON_EXEC) != 0 {
            return Err(Errno::Invalid);
        }
        let mut header: Header = self.memory.read_words(address)?;
        if let Source::Local(_) = &self.files.get(file)?.source {
            return self.receive_local(file, address, header, options);
        }
        if let Source::Link(_) = &self.files.get(file)?.source {
            return self.receive_link_header(file, address, header, options);
        }
        let [name, _, list, count, ..] = header;
        // Nessun dato di controllo.
        (header[5], header[6]) = (0, 0);
        let result = if self.has_messages(file)? {
            let parts = self.parts(list, count)?;
            for [start, length] in &parts {
                self.memory.write(*start, *length)?;
            }
            let Some((data, remote)) = self.receive_message(file, options)? else {
                return Ok(0);
            };
            let lost = self.scatter(&parts, &data)?;
            if name != 0 {
                let is_ipv6 = self.is_ipv6(file)?;
                self.write_socket_address(remote, is_ipv6, name, address + 8)?;
                [_, header[1]] = self.memory.read_words(address)?;
            }
            let is_whole = options & TRUNCATED != 0;
            header[6] = if lost == 0 { 0 } else { TRUNCATED };
            data.len() - if is_whole { 0 } else { lost }
        } else {
            header[1] = 0;
            let count = self.first_part(list, count, |linux, address, length| {
                linux.receive_bytes(file, address, length, options)
            })?;
            if self.pause.is_some() {
                return Ok(0);
            }
            count as usize
        };
        self.memory.write_words(address, &header)?;
        Ok(result as u64)
    }

    /// Invia più messaggi. Un errore dopo il primo si vede solo alla chiamata successiva.
    pub(super) fn send_headers(
        &mut self,
        file: u64,
        list: u64,
        count: u64,
        options: u64,
    ) -> Result<u64, Errno> {
        /// Un `msghdr` e i byte inviati.
        const LENGTH: u64 = 64;
        let mut sent = 0;
        for index in 0..count.min(MAX_PARTS) {
            let address = list.wrapping_add(index * LENGTH);
            let result = self.send_header(file, address, options);
            if result.is_err() || self.pause.is_some() {
                if sent > 0 {
                    self.pause = None;
                    return Ok(sent);
                }
                return result;
            }
            self.write_number(address + LENGTH - 8, result? as u32)?;
            sent += 1;
        }
        Ok(sent)
    }

    pub(super) fn set_socket_option(
        &mut self,
        file: u64,
        [level, name]: [u64; 2],
        value: u64,
        length: u64,
    ) -> Result<u64, Errno> {
        const RECEIVE_TIMEOUT: u64 = 20;
        const SEND_TIMEOUT: u64 = 21;
        const PROMPT: u64 = 1;
        self.has_messages(file)?;
        match (level, name) {
            (SOCKET, RECEIVE_TIMEOUT | SEND_TIMEOUT) => {
                let [seconds, microseconds] = self.memory.read_words(value)?;
                let time = super::duration([seconds, microseconds.saturating_mul(1000)])?;
                let time = (!time.is_zero()).then_some(time);
                if let Source::Link(link) = &self.files.get(file)?.source {
                    link.timeouts[usize::from(name == SEND_TIMEOUT)].set(time);
                    return Ok(0);
                }
                self.files.with_socket(file, 0, |socket, _, _| {
                    socket.timeouts[usize::from(name == SEND_TIMEOUT)].set(time);
                    Ok(0)
                })
            }
            (TCP, PROMPT) => {
                let is_prompt = length >= 4 && self.read_number(value)? != 0;
                self.files
                    .with_socket(file, 0, |socket, _, _| socket.set_prompt(is_prompt))
                    .map(|()| 0)
            }
            (SOCKET, WANTS_SENDER) => {
                let wants = length >= 4 && self.read_number(value)? != 0;
                match &self.files.get(file)?.source {
                    Source::Link(link) => link.wants_sender.set(wants),
                    _ if wants => return Err(Errno::NoOption),
                    _ => {}
                }
                Ok(0)
            }
            // Riguardano tempi e spazio, che decide il servizio di rete.
            _ if is_harmless(level, name) => Ok(0),
            _ => Err(Errno::NoOption),
        }
    }

    pub(super) fn socket_option(
        &mut self,
        file: u64,
        [level, name]: [u64; 2],
        target: u64,
        length: u64,
    ) -> Result<u64, Errno> {
        const KIND: u64 = 3;
        const ERROR: u64 = 4;
        const SEND_SPACE: u64 = 7;
        const RECEIVE_SPACE: u64 = 8;
        const LISTENS: u64 = 30;
        const PEER: u64 = 17;
        const PROTOCOL: u64 = 38;
        const FAMILY: u64 = 39;
        let open = self.files.get(file)?;
        if let (SOCKET, PEER, Source::Link(link)) = (level, name, &open.source) {
            // Processo, utente e gruppo di chi ha creato la coppia.
            let values = [link.peer, USER, USER].map(|value| (value as u32).to_le_bytes());
            let count = self.read_number(length)?.min(12);
            self.memory
                .write(target, count.into())?
                .copy_from_slice(&values.as_flattened()[..count as usize]);
            return self.write_number(length, count).map(|()| 0);
        }
        let (kind, family, listens) = match &open.source {
            Source::Socket(socket) => (
                if socket.is_stream { STREAM } else { MESSAGES },
                if socket.is_ipv6 { IPV6 } else { IPV4 }.into(),
                socket.is_listening(),
            ),
            Source::Link(link) => (link.kind as u64, LOCAL, false),
            Source::Local(_) => (STREAM, LOCAL, false),
            Source::Door(_) => (STREAM, LOCAL, true),
            _ => return Err(Errno::NotSocket),
        };
        let value = match (level, name) {
            (SOCKET, KIND) => kind,
            (SOCKET, FAMILY) => family,
            (SOCKET, WANTS_SENDER) => match &open.source {
                Source::Link(link) => link.wants_sender.get().into(),
                _ => 0,
            },
            (SOCKET, PROTOCOL) if family == LOCAL => 0,
            (SOCKET, LISTENS) => listens.into(),
            (SOCKET, SEND_SPACE | RECEIVE_SPACE) => 32 * 1024,
            (SOCKET, ERROR) => match &open.source {
                Source::Socket(socket) => {
                    // Un errore si scopre solo controllando.
                    self.files.events(&open, 0);
                    socket.take_error().map_or(0, |error| error as u64)
                }
                _ => 0,
            },
            _ if is_harmless(level, name) => 0,
            _ => return Err(Errno::NoOption),
        };
        let count = self.read_number(length)?.min(4);
        self.memory
            .write(target, count.into())?
            .copy_from_slice(&(value as u32).to_le_bytes()[..count as usize]);
        self.write_number(length, count).map(|()| 0)
    }
}

/// Opzioni accettate senza effetto: non cambiano ciò che il programma invia o riceve.
fn is_harmless(level: u64, name: u64) -> bool {
    const IP: u64 = 0;
    const VERSION_6: u64 = 41;
    match level {
        // Riuso dell'indirizzo, trasmissione a tutti, spazi, controllo della connessione, priorità, chiusura,
        // riuso della porta.
        SOCKET => matches!(name, 2 | 6 | 7 | 8 | 9 | 12 | 13 | 15),
        // Immediatezza, dimensioni e tempi dei controlli.
        TCP => matches!(name, 1..=6 | 9 | 12 | 13 | 18 | 23 | 30),
        // Tipo di servizio, durata, dimensione dei pacchetti ed errori.
        IP => matches!(name, 1 | 2 | 10 | 11),
        // Le stesse, e solo IPv6.
        VERSION_6 => matches!(name, 16 | 23 | 25 | 26 | 67),
        _ => false,
    }
}
