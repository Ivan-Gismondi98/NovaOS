//! Connessioni di Servo, che passano tutte dal browser. Vedere `third_party/servo-net/nova.rs`.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::mem;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker, ready};

use net::nova::{Stream, Target, set_failed, set_open};
use nova_engine_protocol::{Event, MAX_ADDRESS, MAX_PART, Reply, Request, WINDOW};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use crate::output::Output;
use crate::page::shorten;

/// Byte letti prima di dirlo al browser: farlo ogni volta costerebbe un messaggio per ogni lettura.
const STEP: u32 = WINDOW / 4;

#[derive(Default)]
struct State {
    /// Il browser ha risposto, e il server può aver scelto HTTP/2.
    opened: Option<bool>,
    incoming: VecDeque<Vec<u8>>,
    /// Byte già letti della prima parte.
    start: usize,
    /// Byte letti di cui il browser non sa ancora nulla.
    read: u32,
    /// Byte che si possono ancora inviare.
    room: u32,
    has_ended: bool,
    /// Perché si è interrotta.
    broken: Option<io::ErrorKind>,
    /// Chi attende di aprire o di leggere, e chi di inviare.
    reader: Option<Waker>,
    writer: Option<Waker>,
}

#[derive(Default)]
struct Links {
    last: u32,
    open: HashMap<u32, State>,
}

#[derive(Clone)]
pub(crate) struct Network {
    output: Output,
    links: Arc<Mutex<Links>>,
}

impl Network {
    /// Da creare una volta sola, prima di Servo.
    pub(crate) fn new(output: Output) -> Self {
        let network = Self {
            output,
            links: Arc::default(),
        };
        let opener = network.clone();
        let is_first = set_open(Box::new(move |target| {
            let link = opener.connect(target);
            Box::pin(async move {
                let is_multiplexed =
                    std::future::poll_fn(|context| link.poll_open(context)).await?;
                Ok(Stream {
                    channel: Box::new(link),
                    is_multiplexed,
                })
            })
        }));
        let output = network.output.clone();
        let is_first = is_first
            && set_failed(Box::new(move |address| {
                let address = shorten(address.to_string(), MAX_ADDRESS);
                output.send(&Event::Failed(address));
            }));
        assert!(is_first, "la rete si prepara una volta sola");
        network
    }

    fn links(&self) -> MutexGuard<'_, Links> {
        self.links.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn connect(&self, target: Target) -> Link {
        let mut links = self.links();
        links.last = links.last.wrapping_add(1);
        let number = links.last;
        let state = State {
            room: WINDOW,
            ..State::default()
        };
        links.open.insert(number, state);
        drop(links);
        let request = Request::Connect {
            host: target.host,
            port: target.port,
            is_encrypted: target.is_encrypted,
            can_multiplex: target.can_multiplex,
        };
        self.output.send(&Event::Link(number, request));
        Link {
            network: self.clone(),
            number,
            has_finished: false,
        }
    }

    /// Una risposta del browser. Può riguardare una connessione già chiusa qui.
    pub(crate) fn receive(&self, number: u32, reply: Reply) {
        let mut links = self.links();
        let Some(state) = links.open.get_mut(&number) else {
            return;
        };
        let waker = match reply {
            Reply::Connected { is_multiplexed } => {
                state.opened = Some(is_multiplexed);
                state.reader.take()
            }
            Reply::Data(data) => {
                state.incoming.push_back(data);
                state.reader.take()
            }
            Reply::Sent(count) => {
                state.room = state.room.saturating_add(count);
                state.writer.take()
            }
            Reply::Ended => {
                state.has_ended = true;
                state.reader.take()
            }
            Reply::Broken | Reply::Stopped | Reply::Useless => {
                // Con `ConnectionAborted` le richieste non si ripetono, con `Interrupted` sempre: vedere `third_party/servo-net/nova.rs`.
                state.broken = Some(match reply {
                    Reply::Stopped => io::ErrorKind::ConnectionAborted,
                    Reply::Useless => io::ErrorKind::Interrupted,
                    _ => io::ErrorKind::ConnectionReset,
                });
                if let Some(waker) = state.writer.take() {
                    waker.wake();
                }
                state.reader.take()
            }
        };
        drop(links);
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

/// Una connessione, chiesta o aperta. Si chiude quando Servo la butta via.
struct Link {
    network: Network,
    number: u32,
    has_finished: bool,
}

impl Link {
    /// Esegue `action` sullo stato, che esiste quanto questo valore.
    fn with<T>(
        &self,
        action: impl FnOnce(&mut State) -> Poll<io::Result<T>>,
    ) -> Poll<io::Result<T>> {
        match self.network.links().open.get_mut(&self.number) {
            Some(state) => action(state),
            None => Poll::Ready(Err(io::ErrorKind::ConnectionReset.into())),
        }
    }

    fn send(&self, request: Request) {
        self.network.output.send(&Event::Link(self.number, request));
    }

    fn poll_open(&self, context: &mut Context<'_>) -> Poll<io::Result<bool>> {
        self.with(|state| {
            match state.broken {
                Some(io::ErrorKind::Interrupted) => {
                    return Poll::Ready(Err(io::ErrorKind::Interrupted.into()));
                }
                Some(_) => return Poll::Ready(Err(io::ErrorKind::ConnectionRefused.into())),
                None => {}
            }
            if let Some(is_multiplexed) = state.opened {
                return Poll::Ready(Ok(is_multiplexed));
            }
            state.reader = Some(context.waker().clone());
            Poll::Pending
        })
    }
}

impl AsyncRead for Link {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        target: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let read = ready!(self.with(|state| {
            let Some(part) = state.incoming.front() else {
                // Ciò che è arrivato prima dell'interruzione vale ancora.
                if let Some(kind) = state.broken {
                    return Poll::Ready(Err(kind.into()));
                }
                if state.has_ended {
                    return Poll::Ready(Ok(0));
                }
                state.reader = Some(context.waker().clone());
                return Poll::Pending;
            };
            let rest = &part[state.start..];
            let count = rest.len().min(target.remaining());
            target.put_slice(&rest[..count]);
            state.start += count;
            if state.start == part.len() {
                state.start = 0;
                state.incoming.pop_front();
            }
            // Una parte non supera mai `MAX_PART`.
            state.read += count as u32;
            Poll::Ready(Ok(if state.read >= STEP {
                mem::take(&mut state.read)
            } else {
                0
            }))
        }))?;
        if read > 0 {
            self.send(Request::Read(read));
        }
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Link {
    fn poll_write(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        if data.is_empty() {
            return Poll::Ready(Ok(0));
        }
        let count = ready!(self.with(|state| {
            if let Some(kind) = state.broken {
                // Un errore qui farebbe perdere ciò che è arrivato prima dell'interruzione.
                return Poll::Ready(if state.incoming.is_empty() {
                    Err(kind.into())
                } else {
                    Ok(None)
                });
            }
            if state.room == 0 {
                state.writer = Some(context.waker().clone());
                return Poll::Pending;
            }
            let count = data.len().min(MAX_PART).min(state.room as usize);
            state.room -= count as u32;
            Poll::Ready(Ok(Some(count)))
        }))?;
        let Some(count) = count else {
            return Poll::Ready(Ok(data.len()));
        };
        self.send(Request::Data(data[..count].to_vec()));
        Poll::Ready(Ok(count))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        if !mem::replace(&mut self.has_finished, true) {
            self.send(Request::Finish);
        }
        Poll::Ready(Ok(()))
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.network.links().open.remove(&self.number);
        self.send(Request::Close);
    }
}
