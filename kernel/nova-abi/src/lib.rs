//! Chiamate al kernel: numeri ed errori condivisi tra kernel e programmi.
//!
//! **Interfaccia provvisoria:** può cambiare in ogni versione. I programmi usano la libreria
//! `nova-rt`, mai direttamente questi numeri.
//!
//! Su x86-64 una chiamata passa il numero in `rax` e fino a tre argomenti in `rdi`, `rsi`, `rdx`, poi usa
//! l'interrupt [`VECTOR`]. Il risultato torna in `rax`. Su ARM64 il numero va in `x8` e gli argomenti in `x0`, `x1`,
//! `x2`, l'istruzione è `svc` con [`VECTOR`] e il risultato torna in `x0`. Gli altri registri non cambiano.

#![no_std]
#![forbid(unsafe_code)]

mod message;
mod process;
mod record;
mod rights;
mod thread;
mod usage;

pub use message::{MAX_DATA, MAX_HANDLES, MESSAGE_VERSION, MessageHeader};
pub use process::{
    DEFAULT_STACK_PAGES, Limits, MANY_THREADS, MAX_STACK_PAGES, Outcome, PROCESS_THREADS, Priority,
    Profile, START_VERSION, StartHeader, WITH_DESCENDANTS,
};
pub use record::{
    MAX_NOTE, MAX_RECORD, MAX_RECORD_HANDLES, MAX_RECORDS, QUEUE_CAPACITY, RECORD_VERSION,
    RecordHeader,
};
pub use rights::Rights;
pub use thread::{THREAD_VERSION, ThreadHeader};
pub use usage::Usage;

pub const VECTOR: u8 = 0x80;

/// Numero dell'istruzione `svc` che, su ARM64, riprende il programma da un punto qualsiasi. In cima allo stack ci sono
/// istruzione, stack e flag, come li scrive [`Call::GetInterrupted`]; tutti gli altri registri restano come sono. Se non
/// si possono leggere il programma termina.
pub const RESUME: u16 = 0x81;

/// Attesa senza scadenza, per le chiamate che ne accettano una in nanosecondi.
pub const FOREVER: u64 = u64::MAX;

/// Numero massimo di handle in una [`Call::Wait`].
pub const MAX_WAIT: usize = 512;

/// Lunghezza massima di un messaggio di [`Call::Log`].
pub const MAX_LOG: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u64)]
pub enum Call {
    /// Termina il processo con tutti i suoi thread. Argomento: codice di uscita, di cui contano 32 bit.
    Exit = 0,
    /// Scrive un messaggio UTF-8 nel registro del kernel. Argomenti: indirizzo e lunghezza.
    Log = 1,
    /// Cede il processore.
    Yield = 2,
    /// Sospende il thread. Argomento: nanosecondi.
    Sleep = 3,
    /// Restituisce i nanosecondi dall'avvio.
    Now = 4,
    /// Aggiunge memoria azzerata, leggibile e scrivibile. Argomento: byte, multiplo di una pagina.
    /// Restituisce l'indirizzo.
    Map = 5,
    /// Restituisce memoria ottenuta con [`Call::Map`]. Argomenti: indirizzo e byte.
    Unmap = 6,
    /// Chiude un handle. Argomento: handle.
    Close = 7,
    /// Crea un handle derivato, con diritti uguali o minori. Argomenti: handle e [`Rights`].
    Duplicate = 8,
    /// Toglie valore a tutti gli handle derivati da questo, in ogni processo. Argomento: handle.
    Revoke = 9,
    /// Crea un evento e ne restituisce l'handle.
    CreateEvent = 10,
    /// Segnala un evento. Resta segnalato finché un'attesa non lo consuma. Argomento: handle.
    Signal = 11,
    /// Attende che uno degli oggetti sia pronto e ne restituisce la posizione. Argomenti: indirizzo
    /// di un elenco di handle, numero di handle e nanosecondi.
    Wait = 12,
    /// Crea un canale. Argomento: indirizzo a cui scrivere i due handle.
    CreateChannel = 13,
    /// Invia un messaggio, attendendo se la coda è piena. Argomenti: handle, indirizzo di un
    /// [`MessageHeader`] e nanosecondi. Gli handle inviati passano al destinatario.
    Send = 14,
    /// Riceve un messaggio, attendendo se non ce ne sono. Argomenti come per [`Call::Send`].
    Receive = 15,
    /// Avvia un programma e restituisce l'handle del processo. Argomenti: handle del programma e
    /// indirizzo di una [`StartHeader`].
    Start = 16,
    /// Ferma un processo. Argomenti: handle, e zero oppure [`WITH_DESCENDANTS`].
    Stop = 17,
    /// Restituisce l'esito di un processo terminato, vedere [`Outcome`]. Se è ancora attivo l'errore
    /// è [`CallError::Busy`]. Argomento: handle.
    GetOutcome = 18,
    /// Inizia l'uso esclusivo di un dispositivo e ne restituisce l'handle. Finisce quando l'handle è
    /// chiuso e il processo non ne vede più registri e memoria. Argomento: handle del dispositivo.
    OpenDevice = 19,
    /// Legge 32 bit di configurazione PCI. Argomenti: handle del dispositivo o del suo uso, e
    /// posizione in byte, multipla di 4.
    ReadConfiguration = 20,
    /// Rende accessibili i registri di una regione e ne restituisce l'indirizzo. Argomenti: handle
    /// dell'uso, numero della regione e indirizzo a cui scrivere la lunghezza su 8 byte.
    ///
    /// Le pagine con la tabella degli interrupt mancano: accedervi termina il programma.
    MapRegisters = 21,
    /// Crea un evento segnalato da un interrupt del dispositivo e ne restituisce l'handle. Argomenti:
    /// handle dell'uso e numero dell'interrupt.
    ConnectInterrupt = 22,
    /// Aggiunge memoria azzerata e contigua, condivisa con il dispositivo, e ne restituisce
    /// l'indirizzo. Argomenti: handle dell'uso, byte e indirizzo a cui scrivere, su 8 byte,
    /// l'indirizzo da comunicare al dispositivo.
    MapDeviceMemory = 23,
    /// Crea memoria azzerata da condividere e ne restituisce l'handle. Conta tra le pagine di chi la
    /// crea finché qualcuno la usa. Argomento: byte, multiplo di una pagina, al massimo
    /// [`MAX_SHARED_MEMORY`].
    CreateMemory = 24,
    /// Rende accessibile tutta la memoria condivisa e ne restituisce l'indirizzo. Argomenti: handle,
    /// uno per poterla anche scrivere oppure zero, e indirizzo a cui scrivere la lunghezza su 8 byte.
    ///
    /// Gli altri possono modificarla in ogni momento, perciò il kernel non accetta indirizzi in
    /// questa memoria. [`Call::Unmap`] la toglie solo per intero.
    MapMemory = 25,
    /// Consente a un dispositivo di accedere a memoria condivisa e restituisce l'indirizzo da
    /// comunicargli. Il dispositivo la può scrivere solo se l'handle lo permette. Argomenti: handle
    /// dell'uso e handle della memoria.
    AttachMemory = 26,
    /// Toglie a un dispositivo la memoria ottenuta con [`Call::AttachMemory`]. Argomenti: handle
    /// dell'uso e indirizzo per il dispositivo.
    DetachMemory = 27,
    /// Avvia un altro thread di questo processo e ne restituisce l'handle, pronto quando il thread è
    /// finito. Argomento: indirizzo di un [`ThreadHeader`].
    CreateThread = 28,
    /// Termina il thread e ne restituisce lo stack. Il processo finisce con l'ultimo thread, con
    /// codice zero.
    ExitThread = 29,
    /// Attende che un altro thread del processo chiami [`Call::WakeAddress`], ma solo se la memoria
    /// contiene il valore indicato. Può finire anche senza motivo. Argomenti: indirizzo, multiplo di
    /// 4, valore su 32 bit e nanosecondi.
    WaitAddress = 30,
    /// Risveglia i thread in attesa a un indirizzo e ne restituisce il numero. Sono quelli del processo o, nella memoria di
    /// [`Call::PlacePages`], di tutti quelli che la usano. Argomenti: indirizzo e numero massimo di
    /// thread, zero per tutti.
    WakeAddress = 31,
    /// Stabilisce la base del registro `fs` per questo thread, che la usa per i propri dati.
    /// Argomento: indirizzo.
    SetThreadPointer = 32,
    /// Crea un flusso di byte. Argomento: indirizzo a cui scrivere l'handle per leggere e quello per
    /// scrivere, che si possono duplicare.
    CreatePipe = 33,
    /// Legge da un flusso senza attendere e restituisce i byte letti, almeno uno. Se per ora non ce ne
    /// sono l'errore è [`CallError::Busy`]; se nessuno può più scriverne, [`CallError::Closed`].
    /// Argomenti: handle, indirizzo e byte.
    ReadPipe = 34,
    /// Scrive in un flusso senza attendere e restituisce i byte accettati, almeno uno. Se non c'è posto
    /// l'errore è [`CallError::Busy`]; se nessuno può più leggerli, [`CallError::Closed`]. Argomenti:
    /// handle, indirizzo e byte.
    WritePipe = 35,
    /// Crea un programma da una copia del suo file e ne restituisce l'handle. Conta tra le pagine di
    /// chi lo crea finché qualcuno ne ha un handle. Argomenti: indirizzo e byte.
    CreateProgram = 36,
    /// Restituisce i nanosecondi dal 1970, con la precisione di un secondo. L'errore è
    /// [`CallError::Unavailable`] se la macchina non conosce la data.
    Date = 37,
    /// Restituisce l'indirizzo per il dispositivo di un byte della memoria ottenuta con
    /// [`Call::AttachMemory`]. Vale fino al successivo multiplo di [`MEMORY_BLOCK`] byte dall'inizio
    /// della memoria. Argomenti: handle dell'uso, indirizzo per il dispositivo del primo byte e posizione.
    GetMemoryAddress = 38,
    /// Rende accessibile l'immagine lasciata sullo schermo dal firmware e ne restituisce l'indirizzo.
    /// Funziona finché nessuno ha ripristinato la scheda. L'errore è [`CallError::Unavailable`] se il
    /// dispositivo non ha quell'immagine. Da quel momento il kernel non vi scrive più i suoi messaggi: chi
    /// vuole sapere solo la forma passa 1 come ultimo argomento, e ottiene 0 come indirizzo. Argomenti: handle
    /// dell'uso, indirizzo a cui scrivere un [`ScreenMode`] e 0 oppure 1.
    MapScreen = 39,
    /// Aggiunge memoria azzerata a un indirizzo scelto dal programma, tra [`PLACED_START`] e
    /// [`PLACED_END`], dove non c'è già altra memoria. Solo per i processi avviati con
    /// [`StartHeader::CAN_PLACE`]. Argomenti: indirizzo e byte, multipli di una pagina, e permessi da
    /// [`PlacedAccess`]. La toglie [`Call::Unmap`]. Ogni pagina si occupa al primo uso, che termina il
    /// programma se ha finito le proprie.
    PlaceMemory = 40,
    /// Cambia i permessi di memoria ottenuta con [`Call::PlaceMemory`], conservandone il contenuto.
    /// Argomenti come sopra.
    ProtectMemory = 41,
    /// Porta le chiamate di questo thread al kernel di Linux, che questo non gestisce, a una funzione dello
    /// stesso programma: le istruzioni `syscall` su x86-64, `svc #0` su ARM64. Argomenti: indirizzo della funzione e
    /// fine dello stack su cui parte. Con un indirizzo nullo tornano a essere un errore.
    ///
    /// Su x86-64 la funzione trova in `rcx` l'istruzione successiva e in `r11` lo stack precedente; gli altri
    /// registri non cambiano. Su ARM64 non ne cambia nessuno: istruzione successiva e stack si leggono con
    /// [`Self::GetInterrupted`], e si torna al programma con [`RESUME`].
    RedirectCalls = 42,
    /// Porta questo thread a una funzione dello stesso programma quando arriva un evento mentre esegue la memoria di
    /// [`Self::PlaceMemory`]. Altrove l'evento resta segnalato. Argomenti: indirizzo della funzione e di
    /// [`INTERRUPTION`] numeri: due eventi, zero se mancano, e un istante, `u64::MAX` se manca, che vale una volta
    /// sola. Con un indirizzo nullo non accade più. Lo stack è quello di [`Self::RedirectCalls`], che va
    /// quindi chiamata prima.
    ///
    /// La funzione trova tutti gli altri registri come erano, vedere [`Self::GetInterrupted`].
    InterruptProgram = 43,
    /// Scrive all'indirizzo indicato dove si trovava il programma nell'ultima interruzione di questo thread, o nell'ultima
    /// chiamata portata altrove da [`Self::RedirectCalls`]: istruzione, stack e flag.
    GetInterrupted = 44,
    /// Scrive le risorse usate da un processo, oppure dall'intero computer. L'errore è [`CallError::Closed`] se il
    /// processo è finito. Argomenti: handle, con il diritto [`Rights::READ`], o zero per il processo che chiama, e
    /// indirizzo a cui scrivere
    /// [`Usage::LENGTH`] byte, vedere [`Usage`].
    GetUsage = 45,
    /// Corregge la data letta all'avvio, che da allora vale per tutti. La correzione prende il posto di quella
    /// precedente, e non modifica l'orologio del computer. L'errore è [`CallError::Unavailable`] se la data è ignota.
    /// Argomenti: handle dell'intero computer, con il diritto [`Rights::WRITE`], e secondi da aggiungere, in complemento
    /// a due.
    CorrectDate = 46,
    /// Legge da una porta di un dispositivo che non ha registri in memoria: il controller PS/2 o un controller USB di
    /// tipo UHCI. L'errore è [`CallError::Unavailable`] per gli altri. Argomenti: handle dell'uso e [`DevicePort`] per
    /// il primo, [`PortRegister`] per il secondo.
    ReadPort = 47,
    /// Scrive in una porta, come [`Self::ReadPort`]. L'errore è [`CallError::Rights`] per i comandi con cui il
    /// controller PS/2 può riavviare il computer. Argomenti: handle dell'uso, porta e valore.
    WritePort = 48,
    /// Scrive numeri casuali adatti anche alla sicurezza, per i processori che non ne offrono. La prima volta può
    /// impiegare decine di millisecondi. L'errore è [`CallError::Unavailable`] se il kernel non riesce a raccogliere
    /// abbastanza valori imprevedibili. Argomenti: indirizzo e byte, da 1 a [`MAX_RANDOM`].
    Random = 49,
    /// Segnala un evento, una volta sola, appena le pagine in uso di questo processo e dei suoi discendenti sono meno del
    /// primo numero o più del secondo: anche subito, se lo sono già. Prende il posto della richiesta precedente; con zero
    /// come handle la toglie soltanto. Argomenti: handle dell'evento, con il diritto [`Rights::SIGNAL`], e i due numeri di
    /// pagine, da confrontare con [`Usage::pages`].
    WatchMemory = 50,
    /// Cambia il profilo di sistema, da subito e per tutti. All'avvio è [`Profile::Balanced`]. Argomenti: handle
    /// dell'intero computer, con il diritto [`Rights::WRITE`], e un [`Profile`].
    SetProfile = 51,
    /// Sospende il computer conservando la memoria, e ritorna dopo il risveglio. Gli errori sono
    /// [`CallError::Unavailable`] se il computer non lo prevede e [`CallError::Busy`] se un dispositivo è in uso: in
    /// entrambi i casi non è successo nulla. Argomenti: handle dell'intero computer, con il diritto [`Rights::WRITE`], e
    /// uno, oppure zero per sapere soltanto se il computer lo prevede.
    Suspend = 52,
    /// Crea una coda di pacchetti: byte con i loro confini, e handle. Argomento: indirizzo a cui scrivere l'handle per
    /// ricevere e quello per inviare, che si possono duplicare. Con le attese di [`Call::Wait`] il primo è pronto se
    /// c'è un pacchetto, il secondo se c'è posto per uno di [`MAX_RECORD`] byte; entrambi se l'altro capo è chiuso.
    CreateQueue = 53,
    /// Aggiunge un pacchetto senza attendere. Se non c'è posto l'errore è [`CallError::Busy`]; se nessuno può più
    /// riceverlo, [`CallError::Closed`]. Con un errore gli handle restano a chi invia. Si accettano eventi, memoria,
    /// flussi e capi di altre code. Un capo che riceve si rifiuta, con [`CallError::Busy`], finché ne ha altri nei
    /// propri pacchetti, o finché quello di questa coda è in viaggio. Argomenti: handle e indirizzo di un
    /// [`RecordHeader`].
    SendRecord = 54,
    /// Prende il primo pacchetto senza attendere e scrive nel [`RecordHeader`] ciò che è arrivato. Restituisce i byte
    /// che il pacchetto conteneva, anche oltre lo spazio indicato. Se per ora non ce ne sono l'errore è
    /// [`CallError::Busy`]; se nessuno può più inviarne, [`CallError::Closed`]; se nota o handle non entrano nello
    /// spazio indicato, [`CallError::Size`], e il pacchetto resta in coda. Argomenti: handle e indirizzo di un
    /// [`RecordHeader`].
    TakeRecord = 55,
    /// Crea memoria da condividere che cresce con l'uso: [`Call::PlacePages`] ne sceglie le pagine, e ognuna si occupa la
    /// prima volta che qualcuno la usa. Conta tra le pagine di chi la crea. Senza argomenti; restituisce l'handle.
    CreatePages = 56,
    /// Aggiunge una parte della memoria di [`Call::CreatePages`] a un indirizzo scelto dal programma, con le regole di
    /// [`Call::PlaceMemory`]. Chi la usa vede ciò che scrivono gli altri; la copia di un processo la condivide con
    /// l'originale. Argomento: indirizzo di un [`PagesHeader`].
    PlacePages = 57,
    /// Rende definitivo il contenuto della memoria di [`Call::CreatePages`]. Da allora nessuno può più ottenerne la
    /// scrittura, nemmeno chi ne ha il diritto, e si può eseguire. L'errore è [`CallError::Busy`] finché qualcuno ne ha tra
    /// i propri indirizzi una parte che potrebbe modificare. Argomento: handle, con il diritto [`Rights::WRITE`].
    SealPages = 58,
    /// Chiude il processo in un recinto, per sempre e con tutti i suoi thread. Perde gli handle di canali, processi,
    /// programmi, dispositivi, memoria di [`Call::CreateMemory`] e dell'intero computer, e non può più averne: gli restano
    /// eventi, thread, flussi, code e pagine da condividere. Le chiamate escluse da [`Call::is_open_to_confined`] danno
    /// [`CallError::Rights`]. Quelle già iniziate da altri thread finiscono, e la memoria che il processo ha già tra i
    /// propri indirizzi resta. L'errore è [`CallError::Busy`], e non cambia nulla, se ha l'handle dell'uso di un
    /// dispositivo. Senza argomenti.
    Confine = 59,
    /// Indica l'applicazione che l'utente sta usando, al posto della precedente: conta con [`Profile::Gaming`]. Un processo
    /// che non ha limiti propri fa parte di chi lo ha avviato, e vale come nessuna applicazione; così uno già finito.
    /// Restituisce uno se da allora un'applicazione è in uso, altrimenti zero. Argomenti: handle dell'intero computer, con il diritto [`Rights::FOCUS`], e handle del processo con qualunque
    /// diritto, oppure zero per nessuna.
    SetFocus = 60,
}

/// Argomento di [`Call::PlacePages`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PagesHeader {
    pub handle: u64,
    /// Indirizzo e byte, multipli di una pagina.
    pub address: u64,
    pub length: u64,
    /// Prima pagina della memoria condivisa, contando da zero.
    pub first: u64,
    /// Permessi da [`PlacedAccess`]. La scrittura richiede il diritto [`Rights::WRITE`], anche se arriva dopo con
    /// [`Call::ProtectMemory`]. L'esecuzione richiede [`Call::SealPages`].
    pub access: u64,
}

impl PagesHeader {
    pub const SIZE: usize = 40;

    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::SIZE] {
        let numbers = [
            self.handle,
            self.address,
            self.length,
            self.first,
            self.access,
        ];
        let mut bytes = [0; Self::SIZE];
        bytes.copy_from_slice(numbers.map(u64::to_le_bytes).as_flattened());
        bytes
    }

    #[must_use]
    pub fn from_bytes(bytes: &[u8; Self::SIZE]) -> Self {
        let mut numbers = [0; 5];
        for (number, source) in numbers.iter_mut().zip(bytes.as_chunks::<8>().0) {
            *number = u64::from_le_bytes(*source);
        }
        let [handle, address, length, first, access] = numbers;
        Self {
            handle,
            address,
            length,
            first,
            access,
        }
    }
}

/// Pagine che può avere la memoria di [`Call::CreatePages`]: 64 GiB.
pub const MAX_SHARED_PAGES: u64 = 1 << 24;

/// Byte che si possono chiedere insieme a [`Call::Random`].
pub const MAX_RANDOM: usize = 256;

/// Porte del controller PS/2, per [`Call::ReadPort`] e [`Call::WritePort`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevicePort {
    /// Dati della tastiera e del mouse.
    Data = 0,
    /// In lettura lo stato del controller, in scrittura i suoi comandi.
    Command = 1,
}

impl DevicePort {
    #[must_use]
    pub fn from_number(number: u64) -> Option<Self> {
        [Self::Data, Self::Command]
            .into_iter()
            .find(|port| *port as u64 == number)
    }
}

/// Registro di un dispositivo PCI che si raggiunge con le porte, per [`Call::ReadPort`] e [`Call::WritePort`]. La
/// posizione parte dall'inizio della regione: un programma non può indicare porte di altri.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortRegister {
    /// Regione del dispositivo, da 0 a 5.
    pub region: u8,
    /// Posizione nella regione, multiplo di `width`.
    pub offset: u16,
    /// Byte: 1, 2 o 4.
    pub width: u8,
}

impl PortRegister {
    #[must_use]
    pub fn number(self) -> u64 {
        u64::from(self.offset) | u64::from(self.region) << 16 | u64::from(self.width) << 24
    }

    #[must_use]
    pub fn from_number(number: u64) -> Option<Self> {
        let [low, high, region, width] = u32::try_from(number).ok()?.to_le_bytes();
        let offset = u16::from_le_bytes([low, high]);
        (region < 6 && matches!(width, 1 | 2 | 4)).then_some(Self {
            region,
            offset,
            width,
        })
    }
}

/// Identità, produttore e modello, con cui il kernel presenta il controller PS/2: non è un dispositivo PCI, e nessun
/// produttore ha il numero zero.
pub const KEYBOARD_CONTROLLER: [u16; 2] = [0, 0x8042];

/// Numeri letti da [`Call::InterruptProgram`].
pub const INTERRUPTION: usize = 3;

/// Primo indirizzo per [`Call::PlaceMemory`]: un puntatore nullo resta sempre un errore.
pub const PLACED_START: u64 = 0x1_0000;
/// Fine degli indirizzi per [`Call::PlaceMemory`]. Il kernel non vi mette mai nulla.
pub const PLACED_END: u64 = 0x100_0000_0000;

/// Permessi di [`Call::PlaceMemory`]. Senza alcun permesso il contenuto resta, ma nessuno lo raggiunge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlacedAccess {
    pub read: bool,
    /// Comprende la lettura.
    pub write: bool,
    /// Comprende la lettura. Escluso insieme alla scrittura.
    pub execute: bool,
}

impl PlacedAccess {
    #[must_use]
    pub fn encode(self) -> u64 {
        u64::from(self.read) | u64::from(self.write) << 1 | u64::from(self.execute) << 2
    }

    /// `None` se il valore non è valido.
    #[must_use]
    pub fn decode(value: u64) -> Option<Self> {
        let has = |bit: u64| value & bit != 0;
        let access = Self {
            read: has(1),
            write: has(2),
            execute: has(4),
        };
        (value < 8 && !(access.write && access.execute)).then_some(access)
    }
}

/// Forma dell'immagine di [`Call::MapScreen`]. Ogni punto occupa 32 bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenMode {
    pub width: u32,
    pub height: u32,
    /// Byte tra l'inizio di una riga e la successiva.
    pub pitch: u32,
    /// Bit di rosso, verde e blu, e posizione del primo.
    pub colors: [ColorBits; 3],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ColorBits {
    pub size: u8,
    pub shift: u8,
}

impl ScreenMode {
    pub const LENGTH: usize = 18;

    #[must_use]
    pub fn encode(&self) -> [u8; Self::LENGTH] {
        let mut data = [0; Self::LENGTH];
        let (sides, colors) = data.split_at_mut(12);
        let numbers = [self.width, self.height, self.pitch].map(u32::to_le_bytes);
        sides.copy_from_slice(numbers.as_flattened());
        let numbers = self.colors.map(|color| [color.size, color.shift]);
        colors.copy_from_slice(numbers.as_flattened());
        data
    }

    #[must_use]
    pub fn decode(data: &[u8; Self::LENGTH]) -> Self {
        let number = |start| {
            u32::from_le_bytes([
                data[start],
                data[start + 1],
                data[start + 2],
                data[start + 3],
            ])
        };
        Self {
            width: number(0),
            height: number(4),
            pitch: number(8),
            colors: [12, 14, 16].map(|start| ColorBits {
                size: data[start],
                shift: data[start + 1],
            }),
        }
    }
}

/// Dimensione massima del file di un programma. Il kernel ne conserva una copia nel proprio heap, dove tutte insieme non
/// superano 32 MiB.
pub const MAX_PROGRAM: u64 = 10 * 1024 * 1024;
/// Dimensione massima della memoria condivisa: tre immagini 4K.
pub const MAX_SHARED_MEMORY: u64 = 128 * 1024 * 1024;
/// Fino a questa dimensione la memoria condivisa è tutta contigua per i dispositivi.
pub const CONTIGUOUS_MEMORY: u64 = 4 * 1024 * 1024;
/// Quella più grande è divisa in blocchi contigui di questa dimensione.
pub const MEMORY_BLOCK: u64 = 2 * 1024 * 1024;

impl Call {
    #[must_use]
    pub fn from_number(number: u64) -> Option<Self> {
        [
            Self::Exit,
            Self::Log,
            Self::Yield,
            Self::Sleep,
            Self::Now,
            Self::Map,
            Self::Unmap,
            Self::Close,
            Self::Duplicate,
            Self::Revoke,
            Self::CreateEvent,
            Self::Signal,
            Self::Wait,
            Self::CreateChannel,
            Self::Send,
            Self::Receive,
            Self::Start,
            Self::Stop,
            Self::GetOutcome,
            Self::OpenDevice,
            Self::ReadConfiguration,
            Self::MapRegisters,
            Self::ConnectInterrupt,
            Self::MapDeviceMemory,
            Self::CreateMemory,
            Self::MapMemory,
            Self::AttachMemory,
            Self::DetachMemory,
            Self::GetMemoryAddress,
            Self::MapScreen,
            Self::PlaceMemory,
            Self::ProtectMemory,
            Self::RedirectCalls,
            Self::InterruptProgram,
            Self::GetInterrupted,
            Self::CreateThread,
            Self::ExitThread,
            Self::WaitAddress,
            Self::WakeAddress,
            Self::SetThreadPointer,
            Self::CreatePipe,
            Self::ReadPipe,
            Self::WritePipe,
            Self::CreateProgram,
            Self::Date,
            Self::GetUsage,
            Self::CorrectDate,
            Self::ReadPort,
            Self::WritePort,
            Self::Random,
            Self::WatchMemory,
            Self::SetProfile,
            Self::Suspend,
            Self::CreateQueue,
            Self::SendRecord,
            Self::TakeRecord,
            Self::CreatePages,
            Self::PlacePages,
            Self::SealPages,
            Self::Confine,
            Self::SetFocus,
        ]
        .into_iter()
        .find(|call| *call as u64 == number)
    }

    /// Vero se la può usare anche un processo chiuso da [`Call::Confine`]: riguarda solo il processo stesso, oppure ciò
    /// che altri gli hanno consegnato di proposito.
    #[must_use]
    pub fn is_open_to_confined(self) -> bool {
        // Senza caso generale: chi aggiunge una chiamata deve scegliere.
        match self {
            Self::Exit
            | Self::Log
            | Self::Yield
            | Self::Sleep
            | Self::Now
            | Self::Map
            | Self::Unmap
            | Self::Close
            | Self::Duplicate
            | Self::Revoke
            | Self::CreateEvent
            | Self::Signal
            | Self::Wait
            | Self::PlaceMemory
            | Self::ProtectMemory
            | Self::RedirectCalls
            | Self::InterruptProgram
            | Self::GetInterrupted
            | Self::CreateThread
            | Self::ExitThread
            | Self::WaitAddress
            | Self::WakeAddress
            | Self::SetThreadPointer
            | Self::CreatePipe
            | Self::ReadPipe
            | Self::WritePipe
            | Self::Date
            | Self::GetUsage
            | Self::Random
            | Self::WatchMemory
            | Self::CreateQueue
            | Self::SendRecord
            | Self::TakeRecord
            | Self::CreatePages
            | Self::PlacePages
            | Self::SealPages
            | Self::Confine => true,
            Self::CreateChannel
            | Self::Send
            | Self::Receive
            | Self::Start
            | Self::Stop
            | Self::GetOutcome
            | Self::CreateProgram
            | Self::OpenDevice
            | Self::ReadConfiguration
            | Self::MapRegisters
            | Self::ConnectInterrupt
            | Self::MapDeviceMemory
            | Self::CreateMemory
            | Self::MapMemory
            | Self::AttachMemory
            | Self::DetachMemory
            | Self::GetMemoryAddress
            | Self::MapScreen
            | Self::ReadPort
            | Self::WritePort
            | Self::CorrectDate
            | Self::SetProfile
            | Self::SetFocus
            | Self::Suspend => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub enum CallError {
    UnknownCall = 1,
    /// Un argomento non è valido.
    Argument = 2,
    /// L'indirizzo non appartiene al processo o non consente l'accesso.
    Address = 3,
    /// Limite del processo raggiunto o memoria esaurita.
    Memory = 4,
    /// Risorsa temporaneamente esaurita o operazione ancora in corso.
    Busy = 5,
    /// L'handle non esiste, o non è del tipo previsto.
    Handle = 6,
    /// L'handle non ha i diritti necessari.
    Rights = 7,
    /// L'accesso è stato revocato.
    Revoked = 8,
    /// Troppi handle, oggetti o derivazioni.
    Limit = 9,
    /// L'altro capo del canale è chiuso.
    Closed = 10,
    /// Il tempo è scaduto.
    TimedOut = 11,
    /// Il messaggio non entra nello spazio indicato.
    Size = 12,
    /// Versione della struttura non supportata.
    Version = 13,
    /// Il programma non è valido.
    Program = 14,
    /// La macchina non dispone di ciò che è richiesto.
    Unavailable = 15,
}

impl CallError {
    const ALL: [Self; 15] = [
        Self::UnknownCall,
        Self::Argument,
        Self::Address,
        Self::Memory,
        Self::Busy,
        Self::Handle,
        Self::Rights,
        Self::Revoked,
        Self::Limit,
        Self::Closed,
        Self::TimedOut,
        Self::Size,
        Self::Version,
        Self::Program,
        Self::Unavailable,
    ];
}

/// Gli errori occupano gli ultimi valori rappresentabili, che non sono mai risultati validi.
const FIRST_ERROR: u64 = u64::MAX - 0xffff;

#[must_use]
pub fn encode(result: Result<u64, CallError>) -> u64 {
    match result {
        Ok(value) => value,
        Err(error) => FIRST_ERROR + u64::from(error as u16),
    }
}

pub fn decode(value: u64) -> Result<u64, CallError> {
    match value.checked_sub(FIRST_ERROR) {
        None => Ok(value),
        // Un errore più recente del programma viene trattato come generico.
        Some(code) => Err(CallError::ALL
            .into_iter()
            .find(|error| u64::from(*error as u16) == code)
            .unwrap_or(CallError::Argument)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placed_access_is_never_writable_and_executable() {
        let valid = (0..16).filter_map(PlacedAccess::decode);
        assert!(
            valid
                .clone()
                .all(|access| !(access.write && access.execute))
        );
        assert!(valid.map(PlacedAccess::encode).eq(0..6));
        assert_eq!(PlacedAccess::decode(1 << 32), None);
    }

    #[test]
    fn screen_modes_survive_the_round_trip() {
        let mode = ScreenMode {
            width: 3840,
            height: 2160,
            pitch: 16_384,
            colors: [(10, 20), (10, 10), (9, 1)].map(|(size, shift)| ColorBits { size, shift }),
        };
        assert_eq!(ScreenMode::decode(&mode.encode()), mode);
    }

    #[test]
    fn pages_headers_survive_the_round_trip() {
        let header = PagesHeader {
            handle: 1,
            address: 2 << 40,
            length: 3,
            first: 4,
            access: u64::MAX,
        };
        assert_eq!(PagesHeader::from_bytes(&header.to_bytes()), header);
    }

    #[test]
    fn numbers_and_errors_survive_the_round_trip() {
        for number in 0..61 {
            assert_eq!(Call::from_number(number).unwrap() as u64, number);
        }
        assert_eq!(Call::from_number(61), None);
        for error in CallError::ALL {
            assert_eq!(decode(encode(Err(error))), Err(error));
        }
        for value in [0, 1, FIRST_ERROR - 1] {
            assert_eq!(decode(encode(Ok(value))), Ok(value));
        }
        assert_eq!(decode(u64::MAX), Err(CallError::Argument));
    }
}
