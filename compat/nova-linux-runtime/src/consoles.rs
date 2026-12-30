//! Terminali che il programma crea per altri, con `/dev/ptmx`: così un editor ha una shell in una propria finestra.
//!
//! Le regole di un terminale le segue un processo a parte, lo stesso programma di RustyTerminal per le finestre: deve
//! rispondere in ogni momento a chi vi si esegue, anche mentre il programma che lo ha creato fa altro. Con quest'ultimo
//! scambia solo tasti e uscita, in due flussi.

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::Cell;

use nova_rt::ipc::{Channel, Handle, wait};
use nova_rt::pipe::{Reader, Writer};
use nova_rt::{CallError, log_format};
use nova_terminal_client::{Size, Terminal};
use nova_terminal_host::Host;

use crate::files::Source;

/// Nome con cui il nuovo processo riceve il canale del terminale di cui si occupa.
pub(crate) const SERVICE: &str = "nova.linux.console";
/// Uscita in attesa che il programma la legga: oltre, chi scrive attende.
const MAX_PENDING: usize = 64 * 1024;

/// Il lato di chi ha creato il terminale.
pub(crate) struct Master {
    /// Numero in `/dev/pts`.
    pub(crate) number: u64,
    pub(crate) terminal: Rc<Terminal>,
    pub(crate) keys: Writer,
    pub(crate) shown: Reader,
    /// Vero se nessuno può aprire l'altro lato.
    pub(crate) is_locked: Cell<bool>,
}

/// Segue il terminale finché chi lo ha creato lo tiene aperto o qualcuno lo usa.
pub(crate) fn run(channel: Channel, [keys, shown, _]: [Source; 3]) -> ! {
    let (Source::Reader(keys), Source::Writer(shown)) = (keys, shown) else {
        nova_rt::exit(1);
    };
    let code = match serve(channel, &keys, &shown) {
        Ok(()) => 0,
        Err(error) => {
            let _ = log_format(format_args!("Terminale interrotto: {error:?}"));
            1
        }
    };
    nova_rt::exit(code)
}

fn serve(channel: Channel, keys: &Reader, shown: &Writer) -> Result<(), CallError> {
    let size = Size {
        rows: 24,
        columns: 80,
        ..Size::default()
    };
    let mut host = Host::new(size)?;
    host.accept(channel)?;
    let mut pending: Vec<u8> = Vec::new();
    loop {
        host.hold_output(pending.len() >= MAX_PENDING);
        host.serve();
        pending.extend(host.take_shown());
        let is_over = !pending.is_empty() && !show(shown, &mut pending)?;
        // Come su Linux, il terminale si chiude con il primo programma. Prima passa ciò che resta nel flusso.
        if host.outcome()?.is_some() && pending.is_empty() {
            host.serve();
            pending.extend(host.take_shown());
            if pending.is_empty() {
                host.hang_up();
                return Ok(());
            }
            continue;
        }
        let mut typed = [0; 1024];
        let room = host.room().min(typed.len());
        let is_closed = is_over
            || room > 0
                && match keys.try_read(&mut typed[..room]) {
                    Ok(0) => true,
                    Ok(count) => {
                        host.type_bytes(&typed[..count]);
                        continue;
                    }
                    Err(CallError::Busy) => false,
                    Err(error) => return Err(error),
                };
        // Chi lo ha creato non c'è più: i programmi ne sono avvisati, come quando si chiude una finestra.
        if is_closed {
            host.hang_up();
            return Ok(());
        }
        let mut handles: Vec<&Handle> = host.handles().collect();
        if host.room() > 0 {
            handles.push(&keys.0);
        }
        if !pending.is_empty() {
            handles.push(&shown.0);
        }
        wait(&handles, None)?;
    }
}

/// Falso se nessuno legge più.
fn show(shown: &Writer, pending: &mut Vec<u8>) -> Result<bool, CallError> {
    match shown.try_write(pending) {
        Ok(count) => {
            pending.drain(..count);
            Ok(true)
        }
        Err(CallError::Busy) => Ok(true),
        Err(CallError::Closed) => Ok(false),
        Err(error) => Err(error),
    }
}
