//! Ciò che il programma iniziale riceve: dal kernel, tramite il primo canale, e dal programma che
//! chiede nome e password.

/// Identifica il protocollo; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x5359_0001;

/// Parametri di avvio. Dati: testo, vuoto se il kernel non ha potuto leggerli.
pub const OPTIONS: u32 = 1;
/// Programma caricato insieme al kernel. Dati: nome. Handle: il programma.
pub const PROGRAM: u32 = 2;
/// Dispositivo trovato dal kernel, anche dopo [`START`] se viene collegato a computer acceso. Handle: il dispositivo,
/// che smette di far attendere quando va lasciato perché viene tolto. Dati: il numero dell'alloggiamento in cui si può
/// collegare e togliere a computer acceso, zero se è fisso, e un byte diverso da zero se il computer può limitare la
/// memoria che raggiunge.
pub const DEVICE: u32 = 3;
/// Non c'è altro, per ora. Dati: pagine a disposizione del programma, su 8 byte, e un byte diverso da zero se possono
/// arrivare altri dispositivi.
pub const START: u32 = 4;
/// Partizione da cui viene il kernel, se è nota. Dati: identificatore GPT, 16 byte.
pub const BOOT_PARTITION: u32 = 5;
/// Permette di sapere quante risorse del computer sono in uso, con [`nova_abi::Call::GetUsage`]. Handle: il computer.
pub const MACHINE: u32 = 6;
/// Il firmware impone Secure Boot, se si sa. Dati: un byte, zero se non lo fa.
pub const SECURE_BOOT: u32 = 7;
/// Il computer è partito con il firmware tradizionale, precedente all'UEFI. Senza dati.
pub const WITHOUT_UEFI: u32 = 8;

/// Codice con cui il programma iniziale chiede al kernel di riavviare il computer.
pub const RESTART_CODE: u32 = 2;

/// Byte dei parametri di avvio; oltre questa lunghezza il kernel non li consegna.
pub const MAX_OPTIONS: usize = 1024;
/// Nome del modulo che contiene il programma iniziale.
pub const MODULE: &str = "sistema";

/// Apre la sessione di un accesso riuscito. Dati: il biglietto del servizio di identità. Lo invia il
/// programma di accesso, sul canale con nome [`SERVICE`], prima di terminare. Se termina senza, il
/// sistema si chiude.
pub const OPEN_SESSION: u32 = 10;
/// Chiede di riavviare il computer, al posto di [`OPEN_SESSION`].
pub const RESTART: u32 = 11;
/// Primo messaggio per il programma di accesso, che può non leggerlo. Dati: il nome di chi ha bloccato lo schermo e deve
/// sbloccarlo, vuoto se chiunque può entrare. Anche per sbloccarlo il programma risponde con [`OPEN_SESSION`]; se il
/// biglietto è di un altro utente, o se termina senza, lo schermo resta bloccato.
pub const LOG_IN: u32 = 12;
/// Byte del nome in [`LOG_IN`], al massimo.
pub const MAX_USER: usize = 64;
/// Primo messaggio per il programma di accesso, al posto di [`LOG_IN`]: i dati del computer sono cifrati e va chiesta la
/// frase che li apre. Il programma può anche chiedere [`RESTART`], o terminare per spegnere.
pub const ASK_PHRASE: u32 = 13;
/// La frase, o la chiave di recupero. Dati: testo, al massimo [`MAX_PHRASE`] byte. Risposta: [`PHRASE_CHECKED`].
pub const PHRASE: u32 = 14;
/// Dati: un byte, zero se i dati sono aperti e il programma deve terminare, altrimenti
/// `nova_file_protocol::owner::Locked`.
pub const PHRASE_CHECKED: u32 = 15;
/// Al posto di [`PHRASE`], per cambiare la frase e aprire i dati. Dati: i byte della frase attuale, o della chiave di
/// recupero, su uno; poi quella e la frase nuova, al massimo [`MAX_PHRASE`] byte in tutto. Risposta: [`PHRASE_CHECKED`].
pub const CHANGE_PHRASE: u32 = 16;
/// Byte dei dati di [`PHRASE`], al massimo.
pub const MAX_PHRASE: usize = 256;
/// Nome del canale verso il programma iniziale.
pub const SERVICE: &str = "sistema";
