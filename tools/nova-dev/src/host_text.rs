//! Appunti in comune tra NOVA OS e questo computer. Le righe che passano sulla porta seriale sono descritte in
//! `nova-host-text`.
//!
//! In WSL gli appunti sono quelli di Windows, letti e scritti da un PowerShell che resta aperto. Si leggono solo quando
//! l'utente incolla in NOVA OS. Se quel PowerShell si ferma, se ne avvia un altro.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use nova_host_text::{COPY, END, MAX_TEXT, escape};

use crate::Error;
use crate::check::POLL_INTERVAL;
use crate::vm::option_value;

const POWERSHELL: &str = "/mnt/c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe";
/// Legge un comando per riga e risponde con una riga. Il testo passa in base64, così non dipende dalla codifica della
/// console. Il numero di Windows cambia a ogni copia, e dice se c'è qualcosa che NOVA OS non conosce: ogni risposta
/// comincia con l'ultimo visto, così un altro PowerShell può continuare da lì.
const PROGRAM: &str = r#"
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
Add-Type -AssemblyName System.Windows.Forms
$user = Add-Type -PassThru -Namespace Nova -Name User -MemberDefinition '[DllImport("user32.dll")] public static extern uint GetClipboardSequenceNumber();'
$board = [System.Windows.Forms.Clipboard]
$utf8 = New-Object System.Text.UTF8Encoding $false
$seen = VISTO
[Console]::Out.WriteLine('pronto')
while ($null -ne ($line = [Console]::In.ReadLine())) {
    $answer = 'fatto'
    try {
        if ($line.StartsWith('copia ')) {
            $text = $utf8.GetString([Convert]::FromBase64String($line.Substring(6)))
            $seen = $user::GetClipboardSequenceNumber()
            $board::SetDataObject($text, $true, 10, 50)
            $seen = $user::GetClipboardSequenceNumber()
        } elseif ($line -eq 'visto') {
            $seen = $user::GetClipboardSequenceNumber()
        } else {
            $answer = 'uguale'
            $now = $user::GetClipboardSequenceNumber()
            if ($now -ne $seen) {
                $text = $board::GetText('UnicodeText')
                $seen = $now
                if ($text.Length -gt 0 -and $text.Length -le LIMITE) {
                    $answer = 'testo ' + [Convert]::ToBase64String($utf8.GetBytes($text))
                }
            }
        }
    } catch {
        $answer = 'errore'
    }
    [Console]::Out.WriteLine("$seen $answer")
}
"#;

/// Risposta a un comando non riuscito.
const FAILED: &str = "errore";
/// Un programma può tenere occupati gli appunti, e PowerShell impiega qualche secondo a partire.
const PATIENCE: Duration = Duration::from_secs(15);

/// Gli appunti di un computer.
pub(crate) trait Clipboard {
    fn copy(&mut self, text: &str) -> Result<(), Error>;
    /// Ciò che contiene è più vecchio di ciò che l'utente ha copiato in NOVA OS.
    fn mark_seen(&mut self) -> Result<(), Error>;
    /// Il testo, se NOVA OS non lo conosce.
    fn new_text(&mut self) -> Result<Option<String>, Error>;
}

/// Presa a cui è collegata la porta seriale.
pub(crate) fn path(directory: &Path) -> PathBuf {
    directory.join("appunti.sock")
}

/// Opzioni di QEMU per la porta seriale.
pub(crate) fn devices(path: &Path) -> Result<[(&'static str, String); 4], Error> {
    let path = option_value(path)?;
    let card = "virtio-serial-pci,id=appunti,disable-legacy=on,iommu_platform=on,bus=port15,\
                max_ports=1,vectors=4";
    Ok([
        (
            "-chardev",
            format!("socket,id=appunti0,path={path},server=on,wait=off"),
        ),
        (
            "-device",
            "pcie-root-port,id=port15,chassis=16,hotplug=off".into(),
        ),
        ("-device", card.into()),
        (
            "-device",
            "virtconsole,bus=appunti.0,chardev=appunti0".into(),
        ),
    ])
}

/// Risponde a NOVA OS finché QEMU non chiude la presa.
pub(crate) fn share(
    path: &Path,
    mut clipboard: impl Clipboard + Send + 'static,
) -> Result<(), Error> {
    let stream = connect(path)?;
    thread::spawn(move || {
        if let Err(error) = serve(&stream, &stream, &mut clipboard) {
            eprintln!("Appunti non più condivisi con NOVA OS: {error}");
        }
    });
    Ok(())
}

/// QEMU crea la presa poco dopo essere partito.
fn connect(path: &Path) -> Result<UnixStream, Error> {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        match UnixStream::connect(path) {
            Ok(stream) => return Ok(stream),
            Err(error) if Instant::now() >= end => {
                return Err(format!("appunti non condivisi con NOVA OS: {error}").into());
            }
            Err(_) => thread::sleep(POLL_INTERVAL),
        }
    }
}

fn serve(
    input: impl Read,
    mut output: impl Write,
    clipboard: &mut impl Clipboard,
) -> Result<(), Error> {
    // Ogni byte può occuparne due.
    const LONGEST: u64 = (MAX_TEXT * 2 + 64) as u64;
    let mut input = BufReader::new(input);
    let mut line = Vec::new();
    loop {
        line.clear();
        if (&mut input).take(LONGEST).read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        // Le righe errate o incomplete non hanno effetto: le può lasciare un driver che si interrompe.
        if let Some(text) = line.strip_prefix(COPY) {
            let text = text.strip_suffix(END).and_then(unescape);
            if let Some(text) = text {
                clipboard.copy(&text)?;
            }
        } else if line == b"visto\n" {
            clipboard.mark_seen()?;
        } else if let Some(number) = question(&line) {
            let mut answer = format!("uguale {number}\n").into_bytes();
            if let Some(text) = clipboard.new_text()? {
                let text = text.replace("\r\n", "\n");
                if text.len() <= MAX_TEXT {
                    answer = format!("testo {number} ").into_bytes();
                    for byte in text.bytes() {
                        let (bytes, length) = escape(byte);
                        answer.extend(&bytes[..length]);
                    }
                    answer.push(b'\n');
                }
            }
            output.write_all(&answer)?;
        }
    }
}

fn question(line: &[u8]) -> Option<u32> {
    let line = str::from_utf8(line).ok()?;
    line.strip_prefix("chiedi ")?
        .strip_suffix('\n')?
        .parse()
        .ok()
}

fn unescape(text: &[u8]) -> Option<String> {
    let mut plain = Vec::with_capacity(text.len());
    let mut bytes = text.iter();
    while let Some(byte) = bytes.next() {
        plain.push(match byte {
            b'\\' => match bytes.next()? {
                b'n' => b'\n',
                b'\\' => b'\\',
                _ => return None,
            },
            byte => *byte,
        });
    }
    String::from_utf8(plain).ok()
}

/// Un PowerShell in attesa di comandi.
struct Session {
    process: Child,
    input: ChildStdin,
    /// Le righe che scrive. Le legge un altro thread, così non si aspettano per sempre.
    lines: Receiver<String>,
    is_ready: bool,
}

impl Session {
    fn start(mut command: Command) -> Option<Self> {
        let mut process = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let input = process.stdin.take()?;
        let output = BufReader::new(process.stdout.take()?);
        let (sender, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Some(Self {
            process,
            input,
            lines,
            is_ready: false,
        })
    }

    fn ask(&mut self, request: &str) -> Result<String, Error> {
        if !self.is_ready {
            if self.read()? != "pronto" {
                return Err("PowerShell non è partito".into());
            }
            self.is_ready = true;
        }
        writeln!(self.input, "{request}")?;
        self.read()
    }

    fn read(&mut self) -> Result<String, Error> {
        match self.lines.recv_timeout(PATIENCE) {
            Ok(line) => Ok(line.trim_end().into()),
            Err(RecvTimeoutError::Timeout) => Err("PowerShell non risponde".into()),
            Err(RecvTimeoutError::Disconnected) => {
                let status = self.process.wait()?;
                Err(format!("PowerShell è terminato: {status}").into())
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// Gli appunti di Windows, visti da WSL.
pub(crate) struct Windows {
    /// Assente se si è fermato: ne parte un altro alla prossima richiesta.
    session: Option<Session>,
    /// Ultimo numero visto degli appunti di Windows.
    seen: Option<u32>,
    /// Comando che avvia PowerShell, dopo questo numero.
    command: fn(Option<u32>) -> Command,
}

impl Windows {
    /// Assente fuori da WSL, o se l'utente ha tolto a Linux i programmi di Windows.
    pub(crate) fn start() -> Option<Self> {
        Self::with(powershell)
    }

    fn with(command: fn(Option<u32>) -> Command) -> Option<Self> {
        Some(Self {
            session: Some(Session::start(command(None))?),
            seen: None,
            command,
        })
    }

    /// Se PowerShell si è fermato riprova una volta con un altro. Un guasto non toglie gli appunti alle volte successive.
    fn ask(&mut self, request: &str) -> String {
        for _ in 0..2 {
            if self.session.is_none() {
                self.session = Session::start((self.command)(self.seen));
            }
            let Some(session) = &mut self.session else {
                eprintln!("Appunti di Windows: PowerShell non parte.");
                break;
            };
            let answer = session.ask(request).and_then(|answer| {
                let (seen, answer) = answer.split_once(' ').ok_or("risposta errata")?;
                Ok((seen.parse().ok(), answer.to_owned()))
            });
            match answer {
                Ok((seen, answer)) => {
                    self.seen = seen;
                    return answer;
                }
                Err(error) => {
                    eprintln!("Appunti di Windows: {error}. Ne avvio un altro.");
                    self.session = None;
                }
            }
        }
        FAILED.into()
    }
}

fn powershell(seen: Option<u32>) -> Command {
    let seen = seen.map_or("$null".into(), |seen| seen.to_string());
    let program = PROGRAM
        .replace("LIMITE", &MAX_TEXT.to_string())
        .replace("VISTO", &seen);
    let program: Vec<u8> = program.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut command = Command::new(POWERSHELL);
    command
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-STA"])
        .args(["-EncodedCommand", &encode(&program)])
        // Una cartella di Linux non è valida per Windows.
        .current_dir("/mnt/c");
    command
}

impl Clipboard for Windows {
    fn copy(&mut self, text: &str) -> Result<(), Error> {
        let text = text.replace('\n', "\r\n");
        let answer = self.ask(&format!("copia {}", encode(text.as_bytes())));
        // Un altro programma può tenere occupati gli appunti a lungo: il testo resta quello di prima.
        if answer == FAILED {
            eprintln!("Windows non ha accettato il testo copiato in NOVA OS: copialo di nuovo.");
        }
        Ok(())
    }

    fn mark_seen(&mut self) -> Result<(), Error> {
        self.ask("visto");
        Ok(())
    }

    fn new_text(&mut self) -> Result<Option<String>, Error> {
        let answer = self.ask("chiedi");
        if answer == FAILED {
            eprintln!("Windows non ha consegnato i suoi appunti a NOVA OS: incolla di nuovo.");
        }
        let Some(text) = answer.strip_prefix("testo ") else {
            return Ok(None);
        };
        let text = decode(text).and_then(|text| String::from_utf8(text).ok());
        Ok(Some(text.ok_or("PowerShell ha risposto in modo errato")?))
    }
}

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Base64.
fn encode(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for part in bytes.chunks(3) {
        let byte = |index| u32::from(part.get(index).copied().unwrap_or(0));
        let value = byte(0) << 16 | byte(1) << 8 | byte(2);
        for digit in 0..4 {
            text.push(if digit <= part.len() {
                char::from(DIGITS[(value >> (18 - 6 * digit)) as usize & 63])
            } else {
                '='
            });
        }
    }
    text
}

fn decode(text: &str) -> Option<Vec<u8>> {
    let digits = text.trim_end_matches('=').as_bytes();
    let mut bytes = Vec::with_capacity(digits.len() * 3 / 4);
    for part in digits.chunks(4) {
        let mut value = 0;
        for index in 0..4 {
            let digit = match part.get(index) {
                Some(byte) => DIGITS.iter().position(|digit| digit == byte)? as u32,
                None => 0,
            };
            value = value << 6 | digit;
        }
        bytes.extend(&value.to_be_bytes()[1..part.len()]);
    }
    Some(bytes)
}

/// L'altro computer, nelle prove.
pub(crate) struct Simulated(Arc<Mutex<Board>>);

#[derive(Default)]
struct Board {
    text: String,
    is_new: bool,
    /// Le domande restano senza risposta.
    is_stuck: bool,
}

struct Shared(Arc<Mutex<Board>>);

impl Simulated {
    pub(crate) fn connect(directory: &Path) -> Result<Self, Error> {
        let board = Arc::default();
        share(&path(directory), Shared(Arc::clone(&board)))?;
        Ok(Self(board))
    }

    /// Esegue un'azione della prova. Il testo è scritto come sulla porta seriale.
    pub(crate) fn act(&self, line: &str, end: Instant) -> Result<(), Error> {
        let line = line.strip_prefix("altro-computer ").unwrap_or(line);
        let (action, text) = line.split_once(' ').unwrap_or((line, ""));
        let text = unescape(text.as_bytes()).ok_or("testo errato")?;
        match action {
            "copia" => {
                let mut board = lock(&self.0);
                board.text = text;
                board.is_new = true;
                Ok(())
            }
            "tace" => {
                lock(&self.0).is_stuck = true;
                Ok(())
            }
            "riceve" => loop {
                let found = lock(&self.0).text.clone();
                if found == text {
                    return Ok(());
                }
                if Instant::now() >= end {
                    return Err(format!("l'altro computer ha \"{found}\"").into());
                }
                thread::sleep(POLL_INTERVAL);
            },
            _ => Err("azione sconosciuta".into()),
        }
    }
}

fn lock(board: &Mutex<Board>) -> MutexGuard<'_, Board> {
    board.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Clipboard for Shared {
    fn copy(&mut self, text: &str) -> Result<(), Error> {
        let mut board = lock(&self.0);
        board.text = text.into();
        board.is_new = false;
        Ok(())
    }

    fn mark_seen(&mut self) -> Result<(), Error> {
        lock(&self.0).is_new = false;
        Ok(())
    }

    fn new_text(&mut self) -> Result<Option<String>, Error> {
        while lock(&self.0).is_stuck {
            thread::sleep(POLL_INTERVAL);
        }
        let mut board = lock(&self.0);
        let is_new = std::mem::take(&mut board.is_new);
        Ok(is_new.then(|| board.text.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ciò che NOVA OS riceve inviando `sent`.
    fn exchange(board: &Arc<Mutex<Board>>, sent: &[u8]) -> String {
        let mut received = Vec::new();
        serve(sent, &mut received, &mut Shared(Arc::clone(board))).unwrap();
        String::from_utf8(received).unwrap()
    }

    #[test]
    fn the_latest_copy_wins() {
        let host = Simulated(Arc::default());
        let act = |line| host.act(line, Instant::now());
        assert_eq!(exchange(&host.0, b"\nchiedi 1\n"), "uguale 1\n");
        act("altro-computer copia da\\nqui").unwrap();
        // Solo la prima volta è nuovo.
        let answer = exchange(&host.0, b"\nchiedi 2\n\nchiedi 3\n");
        assert_eq!(answer, "testo 2 da\\nqui\nuguale 3\n");
        // Una password copiata in NOVA OS è più recente, e non esce.
        act("altro-computer copia vecchio").unwrap();
        let answer = exchange(&host.0, b"\nvisto\n\nchiedi 4\n");
        assert_eq!(answer, "uguale 4\n");
        let sent = b"\ncopia C:\\\\\xc3\xa8\\nfine\\.\n\nchiedi 5\n";
        assert_eq!(exchange(&host.0, sent), "uguale 5\n");
        assert_eq!(lock(&host.0).text, "C:\\è\nfine");
        act("altro-computer riceve C:\\\\è\\nfine").unwrap();
        assert!(act("altro-computer riceve altro").is_err());
    }

    #[test]
    fn wrong_lines_change_nothing() {
        let host = Simulated(Arc::default());
        host.act("altro-computer copia prima", Instant::now())
            .unwrap();
        let sent = b"copia a met\ncopia \\x\\.\ncopia \xff\\.\ncopia\nchiedi\nchiedi -1\n\
                     chiedi 99999999999\naltro\n\0\xff\nchiedi 7";
        assert_eq!(exchange(&host.0, sent), "");
        assert_eq!(lock(&host.0).text, "prima");
    }

    #[test]
    fn a_long_or_windows_text_is_handled() {
        let host = Simulated(Arc::default());
        let copy = |text: String| {
            let mut board = lock(&host.0);
            board.text = text;
            board.is_new = true;
        };
        copy("uno\r\ndue".into());
        assert_eq!(exchange(&host.0, b"chiedi 1\n"), "testo 1 uno\\ndue\n");
        copy("a".repeat(MAX_TEXT + 1));
        assert_eq!(exchange(&host.0, b"chiedi 2\n"), "uguale 2\n");
        // Una riga più lunga del consentito si legge a pezzi, e nessuno è valido.
        let mut sent = [COPY, &vec![b'n'; 3 * MAX_TEXT], END].concat();
        sent.extend(b"chiedi 3\n");
        assert_eq!(exchange(&host.0, &sent), "uguale 3\n");
        assert_eq!(lock(&host.0).text.len(), MAX_TEXT + 1);
    }

    #[test]
    fn base64_is_the_usual_one() {
        for (text, expected) in [
            ("", ""),
            ("è", "w6g="),
            ("foobar", "Zm9vYmFy"),
            ("fooba", "Zm9vYmE="),
            ("foob", "Zm9vYg=="),
        ] {
            assert_eq!(encode(text.as_bytes()), expected);
            assert_eq!(decode(expected).unwrap(), text.as_bytes());
        }
        assert_eq!(decode("Zm9*"), None);
    }

    /// Un PowerShell finto, che si ferma dopo ogni risposta e riparte dal numero che riceve.
    fn brief(seen: Option<u32>) -> Command {
        let mut command = Command::new("sh");
        let number = seen.unwrap_or(0) + 1;
        command.args(["-c", "echo pronto; read line; echo \"$0 testo YQ==\""]);
        command.arg(number.to_string());
        command
    }

    #[test]
    fn a_stopped_powershell_is_replaced() {
        let mut windows = Windows::with(brief).unwrap();
        for number in 1..=3 {
            assert_eq!(windows.new_text().unwrap().as_deref(), Some("a"));
            assert_eq!(windows.seen, Some(number));
        }
    }

    #[test]
    fn a_powershell_that_never_starts_does_not_end_the_sharing() {
        let mut windows = Windows::with(|_| Command::new("true")).unwrap();
        let mut received = Vec::new();
        serve(
            &b"chiedi 1\nvisto\nchiedi 2\n"[..],
            &mut received,
            &mut windows,
        )
        .unwrap();
        assert_eq!(received, b"uguale 1\nuguale 2\n");
    }

    /// Da eseguire a mano in WSL. Non cambia gli appunti di Windows.
    #[test]
    #[ignore = "richiede Windows"]
    fn windows_is_ready() {
        let started = Instant::now();
        let mut windows = Windows::start().unwrap();
        // Ci può essere di tutto, anche un'immagine.
        assert_ne!(windows.ask("chiedi"), FAILED);
        println!("pronto dopo {:?}", started.elapsed());
        let started = Instant::now();
        assert_eq!(windows.new_text().unwrap(), None);
        println!("domanda: {:?}", started.elapsed());
        windows.mark_seen().unwrap();
        assert_eq!(windows.new_text().unwrap(), None);
    }

    /// Da eseguire a mano in WSL: cambia gli appunti di Windows, e alla fine rimette il testo che c'era.
    #[test]
    #[ignore = "usa gli appunti di Windows"]
    fn windows_answers() {
        let started = Instant::now();
        let mut windows = Windows::start().unwrap();
        let before = windows.new_text().unwrap().unwrap_or_default();
        println!("pronto dopo {:?}", started.elapsed());
        let text = "però: C:\\NOVA\n\"virgolette\" 'e' $variabile 😀";
        windows.copy(text).unwrap();
        let started = Instant::now();
        assert_eq!(windows.new_text().unwrap(), None);
        println!("domanda: {:?}", started.elapsed());
        // Un altro programma vede lo stesso testo, e ciò che copia è nuovo.
        let mut other = Windows::start().unwrap();
        let found = other.new_text().unwrap().unwrap();
        assert_eq!(found, text.replace('\n', "\r\n"));
        other.copy("altro").unwrap();
        assert_eq!(windows.new_text().unwrap().as_deref(), Some("altro"));
        other.copy("vecchio").unwrap();
        windows.mark_seen().unwrap();
        assert_eq!(windows.new_text().unwrap(), None);
        if !before.is_empty() {
            windows.copy(&before.replace("\r\n", "\n")).unwrap();
        }
    }
}
