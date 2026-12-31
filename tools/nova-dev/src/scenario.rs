//! Scenari di prova: che cosa avviare e quale risultato aspettarsi.

use std::num::NonZero;
use std::sync::{Condvar, Mutex, PoisonError};
use std::thread;

use crate::architecture::Architecture;
use crate::cli::VmOptions;
use crate::desktop::Script;
use crate::{
    Error, arm64, claude_code, crafts, engine, image, linux, natural_voice, std_library, vm, volume,
};

/// Codici con cui QEMU termina quando il kernel usa `exit_emulator`, in kernel/nova-hal.
const KERNEL_SUCCESS: i32 = 33;
const KERNEL_FAILURE: i32 = 35;

// I messaggi sono scritti da kernel/nova-kernel e boot/nova-uefi-app, che hanno la stessa versione
// del workspace: vanno cambiati insieme.
const KERNEL_STARTED: &str = concat!("NOVA OS ", env!("CARGO_PKG_VERSION"), ": kernel avviato");

const MEMORY_READY: &str = "Tabelle di pagina attive";
const KERNEL_FINISHED: &str = "NOVA OS: prova completata";

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Scenario {
    /// Il kernel lo riceve come parametro `prova=<nome>`.
    pub(crate) name: &'static str,
    pub(crate) description: &'static str,
    pub(crate) program: Program,
    /// Aggiunge una scheda grafica e un modulo di prova.
    pub(crate) optional_data: bool,
    /// Aggiunge il programma di prova e il gestore dei servizi.
    pub(crate) programs: bool,
    pub(crate) devices: Devices,
    pub(crate) processor: Processor,
    pub(crate) processors: u32,
    pub(crate) exit_code: i32,
    pub(crate) messages: &'static [&'static str],
}

/// Dispositivi di prova.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Devices {
    None,
    /// Due CPU, ciascuna con due core da due processori e metà della memoria.
    Nodes,
    /// Due generatori di numeri casuali, di cui solo il primo si può ripristinare. Raggiungono tutta
    /// la memoria.
    Direct,
    /// Come [`Self::Direct`], ma controllati dall'unità che limita gli accessi alla memoria.
    Isolated,
    /// Come [`Self::Isolated`], in un computer che si sospende e viene risvegliato da questo programma.
    Suspension,
    /// Come [`Self::Isolated`], con l'unità dei computer AMD.
    IsolatedByAmd,
    /// Come [`Self::Isolated`], con una scheda grafica a cui il firmware riserva alcune aree di memoria.
    Reserved,
    /// Due dischi, il secondo in sola lettura e sempre VirtIO, anch'essi controllati.
    Disks(Interface),
    /// Una scheda di rete, anch'essa controllata, su una rete simulata da QEMU.
    Network,
    /// Come sopra, con un modello di scheda esistente: il nome è quello di QEMU.
    RealNetwork(&'static str),
    /// Due schede audio, anch'esse controllate: la prima scrive il suono in un file, la seconda lo legge.
    Sound,
    /// Come [`Self::Sound`], con schede Intel HDA.
    HdaSound,
    /// Cuffie USB, collegate e tolte a macchina accesa, e una scheda virtuale.
    UsbSound,
    /// Una scheda grafica con due schermi, il secondo scollegato, controllati da questo programma.
    Screens,
    /// Tastiera, mouse, tavoletta e schermo tattile, usati da questo programma.
    Inputs,
    /// Tastiera e mouse PS/2 del computer simulato, usati da questo programma.
    Ps2,
    /// Gli stessi, dopo una sospensione del computer.
    SuspendedPs2,
    /// Un controller USB, con tastiera e mouse, usati da questo programma.
    Usb,
    /// Un controller USB con una tastiera e una chiavetta, tolta e poi sostituita da un'altra.
    UsbDisks,
    /// Come sopra, con un controller USB 2.0 fisso.
    Usb2Disks,
    /// Come `Usb` e `UsbDisks`, con un controller per i soli dispositivi lenti.
    Usb1,
    Usb1Disks,
    /// Come sopra, con il tipo di controller dei computer Intel.
    IntelUsb1,
    IntelUsb1Disks,
    /// Come [`Self::UsbDisks`], con dischi preparati da altri sistemi e usati tramite il gestore dei volumi.
    ExternalDisks,
    /// Una scheda grafica senza un driver proprio, con lo schermo preparato dal firmware.
    FirmwareScreen,
    /// Come sopra, ma lo usa solo il kernel, per i propri messaggi.
    KernelScreen,
    /// Un disco con una partizione ext4, anch'esso controllato.
    Volume,
    /// Come [`Self::Volume`], usato tramite il gestore dei volumi. Con NVMe il disco ha settori da 4096 byte.
    Volumes(Interface),
    /// Come [`Self::Volumes`], con la prima partizione cifrata.
    EncryptedVolume,
    /// Come [`Self::Volume`], usato dal sistema completo, avviato dal suo programma iniziale.
    System,
    /// Come [`Self::System`], con un programma di accesso e una sessione che provano le identità.
    Identity,
    /// Come [`Self::Identity`], con una sessione che avvia applicazioni isolate e una scheda di rete.
    Permissions,
    /// Come [`Self::System`], con le schede audio e un servizio audio che si guasta a comando.
    SoundFault,
    /// Come [`Self::Applications`], con un'applicazione che usa la rete, e rete e audio che si guastano a comando.
    Restored,
    /// Pacchetti di caratteri da installare, e applicazioni che li usano.
    Fonts,
    /// Come [`Self::Identity`], con pacchetti da installare.
    Packages,
    /// Come [`Self::System`], con uno schermo e una sessione che apre finestre.
    Windows,
    /// Come [`Self::Windows`], con tastiera, mouse e schermo tattile.
    Interaction,
    /// Come [`Self::Interaction`], ma tastiera e mouse sono USB e lo schermo tattile manca.
    UsbInteraction,
    /// Come [`Self::Interaction`], con schede PCI Express collegate e tolte a macchina accesa. Senza isolamento della
    /// memoria nessuna si può usare.
    HotPlug {
        is_isolated: bool,
    },
    /// Come [`Self::System`], con schede PCI Express che il sistema ricorda da un avvio all'altro.
    KnownCards,
    /// Copie automatiche su un disco USB.
    Backups,
    /// Riparazione di un disco USB.
    Repairs,
    /// Come [`Self::Identity`], con un programma che usa la VPN e una scheda di rete.
    Vpn,
    /// Una scheda Wi-Fi simulata e un router vero, in un'altra macchina virtuale con Linux.
    Wifi,
    /// Come [`Self::Identity`], con un programma che usa il motore del browser: quello vero o uno finto.
    Engine {
        is_real: bool,
    },
    /// Come [`Self::Interaction`], con una finestra di cui si misurano i tempi.
    Timing,
    /// Come [`Self::Interaction`], con un'applicazione fatta di componenti.
    Components,
    /// Un'applicazione con testi cinesi, giapponesi e coreani, e i loro caratteri installati.
    Writings,
    /// Come [`Self::Windows`], con un programma di accesso, due finestre fatte di componenti e un riavvio.
    Preferences,
    /// Come [`Self::Interaction`], con la vera sessione, la scrivania e due applicazioni installate.
    Desktop(Script),
    /// Come [`Self::Applications`], con schermo, tastiera e audio e i pacchetti creati con il kit per gli sviluppatori.
    Kit,
    /// Come [`Self::Interaction`], con la vera sessione, un'applicazione installata e driver che si guastano a
    /// comando. Con zero schermi la scheda grafica non ha un driver proprio, e si usa quello del firmware. Con
    /// tre ce n'è anche un'altra, che si guasta appena la si usa.
    Sharing {
        screens: usize,
    },
    /// Come [`Self::Identity`], con la vera sessione, una scrivania di prova e applicazioni installate.
    Applications,
    /// Come sopra, con applicazioni per Linux e una scheda di rete.
    LinuxApplications,
    /// Come sopra, con programmi comuni di Ubuntu e lo script che li prova.
    LinuxTools(&'static str),
    /// Come sopra, con una scheda audio.
    LinuxSound(&'static str),
    /// Come [`Self::Identity`], con un archivio di pacchetti raggiungibile dalla rete.
    Repository,
    /// Un disco con due versioni del sistema. Il firmware parte da questo disco.
    Slots(Second),
    /// Un disco su cui NOVA OS è stato installato accanto a un altro sistema.
    Installed(Interface),
    /// La chiavetta creata da `cargo nova usb`, in un computer comune: schermo del firmware, tastiera e tavoletta USB, un
    /// disco interno vuoto.
    Portable {
        /// La usa una persona, che deve poter raggiungere la rete.
        is_open: bool,
        /// Un computer non recente, senza firmware UEFI e con porte USB 2.0.
        is_old: bool,
    },
    /// Come [`Self::Installed`], ma danneggiato e poi riparato.
    Repaired,
    /// Un disco vuoto e il supporto da cui installare NOVA OS.
    Blank(Medium),
    /// Come [`Self::Blank`], ma sul disco c'è un'installazione danneggiata.
    Damaged(Medium),
    /// Come [`Self::Volume`], con programmi scritti con la libreria standard di Rust.
    Programs,
    /// Come sopra, con la shell e gli script che esegue.
    Shell,
    /// Come sopra, con programmi per Linux.
    Linux,
    /// Come sopra, con programmi interattivi.
    LinuxTerminal,
    /// Come [`Self::Linux`], con una scheda di rete.
    LinuxNetwork,
    /// Come [`Self::Programs`], con sfondi e icone.
    Graphics,
}

/// Come il computer raggiunge il disco.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Interface {
    Virtio,
    Nvme,
    /// Il controller SATA della scheda madre.
    Sata,
    /// Una chiavetta, accanto a un'altra e a un disco interno senza il sistema.
    Usb,
    /// Come sopra, con un controller USB 2.0 fisso.
    Usb2,
}

/// Come il computer raggiunge il supporto di installazione.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Medium {
    Disk,
    /// Un secondo disco, con un assistente che si usa con mouse e tastiera.
    Window,
    /// Come sopra, con la sola tastiera e la voce del lettore dello schermo.
    Voice,
    /// Come [`Self::Window`], con i documenti cifrati. Dopo il riavvio si scrive la frase e si crea un utente.
    Encrypted,
    /// Una chiavetta, accanto a un'altra che non è un supporto.
    Usb,
    /// Come sopra, in un computer senza firmware UEFI, con dischi SATA e porte USB 2.0.
    Old,
    /// Come sopra, con un assistente che si usa con mouse e tastiera.
    OldWindow,
}

/// La seconda versione del sistema, quella che non è in uso all'inizio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Second {
    /// Già sul disco, da provare.
    Works,
    /// Come [`Self::Works`], con Secure Boot attivo e il disco firmato con chiavi di prova.
    Signed,
    /// Come [`Self::Works`], ma le manca un servizio indispensabile.
    Broken,
    /// Ha un kernel danneggiato, che il caricatore rifiuta.
    Damaged,
    /// Già sul disco, fallita e segnalata in un avvio precedente.
    Failed,
    /// Da installare: la prima ne ha solo l'immagine firmata.
    Downloaded,
    /// Come [`Self::Downloaded`], ma la installa una persona dalle Impostazioni, scegliendo il file.
    Chosen,
    /// Da scaricare da un server.
    Published,
    /// Come [`Self::Published`], ma la installa una persona dalle Impostazioni.
    Announced,
    /// Nessuna: resta in uso la prima, con Secure Boot attivo e la sua scrivania.
    Unused,
}

impl Second {
    /// Vero se la installa la prima versione, durante la prova.
    pub(crate) fn is_installed(self) -> bool {
        matches!(
            self,
            Self::Downloaded | Self::Chosen | Self::Published | Self::Announced
        )
    }
}

impl Devices {
    /// Vero con la radio simulata e il router Wi-Fi.
    pub(crate) fn has_radio(self) -> bool {
        matches!(self, Self::Wifi | Self::Desktop(Script::Wifi))
    }

    /// Vero se gli appunti sono in comune con il computer che ospita la macchina.
    pub(crate) fn has_host_text(self) -> bool {
        matches!(self, Self::Desktop(Script::SharedClipboard | Script::Real))
    }

    /// Vero se la prova prevede il riavvio della macchina.
    pub(crate) fn restarts(self) -> bool {
        self.has_slots()
            || matches!(
                self,
                Self::Preferences | Self::Desktop(Script::Launcher | Script::Quiet)
            )
    }

    /// Vero se il sistema completo parte dal suo programma iniziale.
    pub(crate) fn has_system(self) -> bool {
        matches!(
            self,
            Self::System
                | Self::Windows
                | Self::Interaction
                | Self::UsbInteraction
                | Self::HotPlug { .. }
                | Self::KnownCards
                | Self::Backups
                | Self::Repairs
                | Self::Engine { .. }
                | Self::Vpn
                | Self::Wifi
                | Self::Timing
                | Self::Components
                | Self::Preferences
                | Self::Desktop(_)
                | Self::Sharing { .. }
                | Self::Kit
                | Self::Identity
                | Self::Permissions
                | Self::SoundFault
                | Self::Restored
                | Self::Packages
                | Self::Applications
                | Self::Fonts
                | Self::Writings
                | Self::LinuxApplications
                | Self::LinuxTools(_)
                | Self::LinuxSound(_)
                | Self::Repository
                | Self::Slots(_)
                | Self::Installed(_)
                | Self::Portable { .. }
                | Self::Repaired
                | Self::Blank(_)
                | Self::Damaged(_)
        )
    }

    /// Vero se i driver di schermo e input si guastano a comando.
    pub(crate) fn has_faults(self) -> bool {
        matches!(
            self,
            Self::Sharing { .. } | Self::Components | Self::Desktop(Script::Login)
        )
    }

    /// Vero se il firmware impone Secure Boot, e il disco è firmato con chiavi di prova.
    pub(crate) fn has_secure_boot(self) -> bool {
        matches!(
            self,
            Self::Slots(Second::Signed) | Self::Desktop(Script::Protected)
        )
    }

    /// Vero se il disco contiene due versioni del sistema.
    pub(crate) fn has_slots(self) -> bool {
        self.has_medium()
            || matches!(
                self,
                Self::Slots(_)
                    | Self::Desktop(Script::Updates | Script::Search | Script::Protected)
                    | Self::Installed(_)
                    | Self::Portable { .. }
                    | Self::Repaired
            )
    }

    /// Vero se la prova riguarda il caricatore di NOVA OS, qualunque sia quello scelto per le altre.
    pub(crate) fn needs_nova_loader(self) -> bool {
        self == Self::Slots(Second::Damaged)
    }

    /// Vero se il computer non ha il firmware UEFI.
    pub(crate) fn is_old(self) -> bool {
        matches!(
            self,
            Self::Portable { is_old: true, .. }
                | Self::Blank(Medium::Old | Medium::OldWindow)
                | Self::Damaged(Medium::Old)
        )
    }

    /// Vero se il computer parte dal supporto di installazione, quando dal disco non si può.
    pub(crate) fn has_medium(self) -> bool {
        matches!(self, Self::Blank(_) | Self::Damaged(_))
    }

    /// Vero se una persona usa il supporto con mouse e tastiera.
    pub(crate) fn has_assistant(self) -> bool {
        matches!(
            self,
            Self::Blank(Medium::Window | Medium::Voice | Medium::Encrypted | Medium::OldWindow)
                | Self::Damaged(Medium::Window | Medium::Encrypted)
        )
    }
}

/// Processore simulato.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Processor {
    /// Quello predefinito di QEMU.
    Basic,
    /// Un Core 2 Duo: senza generatore di numeri casuali né protezioni recenti.
    Old,
    /// Con tutte le protezioni che QEMU sa simulare.
    Modern,
    /// Come [`Self::Modern`], senza AVX2: QEMU 8.2 ne sbaglia una lettura, `vpgatherdd`, con cui Chromium si interrompe.
    WithoutAvx2,
    /// Come [`Self::Modern`], ma si dichiara Intel e non garantisce di resistere agli attacchi: il
    /// kernel deve attivare le difese e vietare AVX. È uno Skylake.
    ExposedIntel,
    /// Come sopra, AMD con architettura Zen 3.
    ExposedAmd,
    /// Solo per ARM64: un A64FX, che non dichiara di resistere ad alcun attacco.
    ExposedArm,
}

impl Processor {
    /// Indica se la prova richiede un processore preciso, che quello reale potrebbe non essere.
    pub(crate) fn is_specific(self) -> bool {
        !matches!(self, Self::Basic | Self::Modern)
    }

    /// Valore dell'opzione `-cpu` di QEMU in emulazione. L'emulazione non conosce i comandi contro l'esecuzione
    /// speculativa: con `x-force-features` li dichiara lo stesso, e ignora le scritture nei loro
    /// registri.
    pub(crate) fn model(self) -> Option<&'static str> {
        match self {
            Self::Basic | Self::ExposedArm => None,
            Self::Old => Some("core2duo"),
            Self::Modern => Some("max"),
            Self::WithoutAvx2 => Some("max,avx2=off"),
            Self::ExposedIntel => Some(
                "max,vendor=GenuineIntel,family=6,model=94,x-force-features=on,\
                 spec-ctrl=on,stibp=on,md-clear=on",
            ),
            Self::ExposedAmd => Some(
                "max,vendor=AuthenticAMD,family=25,model=33,x-force-features=on,\
                 ibpb=on,ibrs=on,amd-stibp=on",
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Program {
    /// Il kernel, avviato dal caricatore.
    Kernel,
    /// Il programma UEFI di prova, avviato direttamente dal firmware.
    Uefi,
    /// Il kernel per ARM64, avviato dal caricatore.
    Arm64Kernel,
}

impl Program {
    pub(crate) const fn architecture(self) -> Architecture {
        match self {
            Self::Kernel | Self::Uefi => Architecture::X86_64,
            Self::Arm64Kernel => Architecture::Arm64,
        }
    }
}

/// Ciò che avvia `cargo nova desktop`. Non è tra le prove: termina quando lo decide chi lo usa.
pub(crate) const REAL: Scenario = Scenario {
    name: "desktop-vero",
    description: "il sistema con la sua scrivania, per usarlo",
    program: Program::Kernel,
    optional_data: false,
    programs: false,
    devices: Devices::Desktop(Script::Real),
    processor: Processor::Modern,
    processors: 4,
    exit_code: 0,
    messages: &[],
};

/// Come [`REAL`], da una chiavetta.
pub(crate) const PORTABLE: Scenario = Scenario {
    name: "portatile-vero",
    description: "il sistema con la sua scrivania su una chiavetta, per usarlo",
    devices: Devices::Portable {
        is_open: true,
        is_old: false,
    },
    ..REAL
};

pub(crate) const DEFAULT: Scenario = Scenario {
    name: "avvio",
    description: "il kernel parte con la sola seriale",
    program: Program::Kernel,
    optional_data: false,
    programs: false,
    devices: Devices::None,
    processor: Processor::Basic,
    processors: 1,
    exit_code: KERNEL_SUCCESS,
    messages: &[
        KERNEL_STARTED,
        "Framebuffer: assente",
        "ACPI: revisione",
        "Moduli: 0",
        MEMORY_READY,
        "dati non eseguibili",
        "Interrupt attivi",
        KERNEL_FINISHED,
    ],
};

/// Errore da cui il kernel non può riprendere: lo segnala e si ferma.
const fn fatal(
    name: &'static str,
    description: &'static str,
    messages: &'static [&'static str],
) -> Scenario {
    Scenario {
        name,
        description,
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::None,
        processor: Processor::Basic,
        processors: 1,
        exit_code: KERNEL_FAILURE,
        messages,
    }
}

/// Prova del kernel per ARM64. Il nome comincia con [`arm64::PREFIX`](crate::arm64::PREFIX).
const fn arm64(
    name: &'static str,
    description: &'static str,
    exit_code: i32,
    messages: &'static [&'static str],
) -> Scenario {
    Scenario {
        name,
        description,
        program: Program::Arm64Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::None,
        processor: Processor::Basic,
        processors: 1,
        exit_code,
        messages,
    }
}

/// Un'applicazione di ArtCraft di cui si prova solo l'apertura.
const fn opened_craft(index: usize) -> Scenario {
    Scenario {
        name: crafts::CRAFTS[index].name,
        description: "Un programma ufficiale di ArtCraft per Linux: si apre e si chiude; serve prima `cargo nova craft <nome> --test`",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Craft(index)),
        processor: Processor::Modern,
        processors: 4,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    }
}

// Messaggi delle prove uguali sulle due architetture.

const STANDARD_LIBRARY: &[&str] = &[
    "Ambiente e tempo provati",
    "File provati",
    "Accessi non autorizzati rifiutati",
    "Thread provati",
    "Processi provati",
    "Libreria standard provata",
    // Uscita di hexyl, un programma di terze parti.
    "|00000000| 73 63 72 69 74 74 6f 20 | 63 6f 6e 20 6c 61 20 6c |scritto |con la l|",
    "Error: path is outside the folders granted to this program",
    "Copie eseguite: 2",
    "Copie ripristinate",
    "Copie provate",
    KERNEL_FINISHED,
];
const SHELL: &[&str] = &[
    "Script eseguiti: 8",
    "Programma tra i documenti rifiutato",
    "Numero del processo rifiutato",
    "| 75 6e 6f 0a 64 75 65 20 | 70 61 72 6f 6c 65 0a 70 |uno_due |parole_p|",
    KERNEL_FINISHED,
];
const DRAWINGS: &[&str] = &[
    "NOVA Pure: sfondo",
    "Cosmic: sfondo",
    "Deep Blue: sfondo",
    "Schermate disegnate",
    KERNEL_FINISHED,
];
const SYSTEM: &[&str] = &[
    "Fermo un componente: dispositivi",
    "Sistema interrotto: ",
    "Fermo un componente: volumi",
    "Sistema interrotto: ",
    "Fermo un componente: servizi",
    "Sistema interrotto: ",
    "Fermo un componente: sessione",
    "Sistema interrotto: ",
    "Sistema avviato",
    "Sessione avviata per ospite",
    "Sessione terminata",
    "Sistema chiuso",
    KERNEL_FINISHED,
];
const IDENTITY: &[&str] = &[
    "Primo utente creato",
    "Amministrazione provata",
    "Suoni senza scheda audio provati",
    "Sessione di mario provata",
    "Accesso con password riuscito",
    "Preferenze dei suoni dell'utente 1001 alterate",
    "Sessione di anna provata",
    "Tentativi ripetuti bloccati",
    "Sessione di ospite provata",
    "Biglietto falso inviato",
    "Accesso non valido: Wrong",
    "Accessi provati",
    "Sistema chiuso",
    KERNEL_FINISHED,
];
const PERMISSIONS: &[&str] = &[
    "Suono alimentazione.avvio: Played",
    "Suoni di sistema provati",
    "Applicazione isolata, documenti: nulla",
    "Rete locale esclusa senza il permesso",
    "Applicazione isolata, documenti: lettura",
    "Suono rete.persa: Played",
    "Suono rete.ripristinata: Played",
    "Archivio con il certificato revocato rifiutato",
    "Rete usata da un'applicazione con il permesso",
    "Microfono usato da un'applicazione con il permesso",
    "Applicazione isolata, documenti: lettura",
    "Firewall provato",
    "Connessioni in ingresso accettate con il permesso",
    "Applicazione isolata, documenti: modifica",
    "Applicazione isolata, documenti: nulla",
    "Prima sessione provata",
    "Preferenze dei suoni ritrovate",
    "Applicazione isolata, documenti: lettura",
    "Applicazione isolata, documenti: nulla",
    "Seconda sessione provata",
    "Suono sessione.accesso: Played",
    "Terza sessione provata",
    "Suono sessione.uscita: Played",
    "Permessi provati",
    "Sistema chiuso",
    KERNEL_FINISHED,
];
const PACKAGES: &[&str] = &[
    "Modifiche senza autorizzazione rifiutate",
    "Applicazione installata avviata: 1.0.0",
    "Pacchetti installati",
    "Pacchetto per un altro processore rifiutato",
    "Pacchetti alterati o di altri rifiutati",
    "Applicazione installata avviata: 2.0.0",
    "Applicazione aggiornata",
    "Chiave dell'editore sostituita",
    "Applicazione rimossa",
    "Nessun altro accesso",
    "Sistema chiuso",
    KERNEL_FINISHED,
];
const KIT: &[&str] = &[
    "Pacchetti del kit installati",
    "Applicazione del kit avviata",
    "Applicazione del kit chiusa",
    "Applicazione del kit avviata",
    "Applicazione del kit chiusa",
    "Applicazione del kit avviata",
    "Consenti il microfono nelle Impostazioni: manca il permesso",
    "Applicazione del kit chiusa",
    "Applicazione del kit avviata",
    "Applicazione del kit chiusa",
    "Applicazione del kit avviata",
    "Consenti di leggere lo schermo nelle Impostazioni",
    "Applicazione del kit chiusa",
    "Applicazione del kit avviata",
    "Applicazione del kit chiusa",
    "Applicazione del kit avviata",
    "Consenti di usare l'intelligenza artificiale nelle Impostazioni",
    "Applicazione del kit chiusa",
    "Applicazione del kit avviata",
    "Modello linguistico: file, rete e altri programmi negati",
    "Risposta completa. Può contenere errori",
    "Applicazione del kit chiusa",
    "Un servizio non si apre da solo",
    "Applicazione del kit avviata",
    "Servizio finito. Testi contati: 2",
    "Applicazione del kit chiusa",
    "Applicazione del kit avviata",
    "Servizio finito. Testi contati: 3",
    "Applicazione del kit chiusa",
    "Scrivania terminata: exit code: 0",
    "Sistema chiuso",
    KERNEL_FINISHED,
];
const ARM64_KIT: &[&str] = &[
    "Pacchetti del kit installati",
    "Applicazione del kit avviata",
    "Applicazione del kit chiusa",
    "Applicazione del kit avviata",
    "Applicazione del kit chiusa",
    "Applicazione del kit avviata",
    "Consenti il microfono nelle Impostazioni: manca il permesso",
    "Applicazione del kit chiusa",
    "Applicazione del kit avviata",
    "Applicazione del kit chiusa",
    "Applicazione del kit avviata",
    "Consenti di leggere lo schermo nelle Impostazioni",
    "Applicazione del kit chiusa",
    "Applicazione del kit avviata",
    "Applicazione del kit chiusa",
    "Applicazione del kit avviata",
    "Consenti di usare l'intelligenza artificiale nelle Impostazioni",
    "Applicazione del kit chiusa",
    "Applicazione del kit avviata",
    // Il programma dei modelli linguistici esiste solo per x86-64.
    "Domanda non riuscita: il servizio non risponde",
    "Applicazione del kit chiusa",
    "Un servizio non si apre da solo",
    "Applicazione del kit avviata",
    "Servizio finito. Testi contati: 2",
    "Applicazione del kit chiusa",
    "Applicazione del kit avviata",
    "Servizio finito. Testi contati: 3",
    "Applicazione del kit chiusa",
    "Scrivania terminata: exit code: 0",
    "Sistema chiuso",
    KERNEL_FINISHED,
];
const REPOSITORY: &[&str] = &[
    "Indice scaricato: Prova",
    "Scaricata e installata: motore",
    "Scaricata e installata: disegno",
    "Scaricata e installata: editor",
    "Due applicazioni grandi installate insieme",
    "Un'altra applicazione grande installata",
    "Applicazioni aggiornate",
    "Nessun altro accesso",
    "Sistema chiuso",
    KERNEL_FINISHED,
];
const INSTALLED: &[&str] = &[
    "Versione del sistema: 1.0.0",
    "Sistema chiuso",
    KERNEL_FINISHED,
];
const USB_SYSTEM: &[&str] = &[
    "Il sistema è su un disco USB",
    "Versione del sistema: 1.0.0",
    "Sistema interrotto: ",
    "Il sistema è su un disco USB",
    "Sistema avviato",
    "Sistema chiuso",
    KERNEL_FINISHED,
];
const SHUTDOWN: &[&str] = &["Sistema chiuso", "Spegnimento del computer"];
const MEDIUM: &[&str] = &[
    "Ambiente di recupero avviato",
    "NOVA OS installato: 1.0.0",
    "NOVA OS: avvio della versione 1.0.0, posto A",
    "Versione del sistema: 1.0.0",
    "Sistema chiuso",
    KERNEL_FINISHED,
];
const GUIDED_SETUP: &[&str] = &[
    "Ambiente di recupero avviato",
    "Servizio grafico pronto",
    "Dischi esaminati: 2",
    "Installazione confermata",
    "NOVA OS installato: 1.0.0",
    "NOVA OS: avvio della versione 1.0.0, posto A",
    "Versione del sistema: 1.0.0",
    "Sistema chiuso",
    KERNEL_FINISHED,
];
const RESCUE: &[&str] = &[
    "Ambiente di recupero avviato",
    "Tabella delle partizioni ricostruita",
    "Si perderebbe solo /prova del recupero/rovinato.txt: ",
    "Recuperati su un altro disco: ",
    "Senza conferma il disco non cambia",
    "Eliminato con conferma: /prova del recupero/rovinato.txt: conservati ",
    "Una conferma vale una volta sola",
    "Dati riparati: ",
    "NOVA OS reinstallato: 1.0.0",
    "NOVA OS: avvio della versione 1.0.0, posto A",
    "Versione del sistema: 1.0.0",
    "Sistema chiuso",
    KERNEL_FINISHED,
];
const VERSIONS: &[&str] = &[
    // Lo stesso disco, con un firmware che non impone le firme.
    "Secure Boot: spento",
    "Versione del sistema: 1.1.0, in prova",
    "Versione confermata",
    "Suono aggiornamenti.completato: Unavailable",
    "Sistema chiuso",
    KERNEL_FINISHED,
];
const SIGNED_VERSION: &[&str] = &[
    "NOVA OS: avvio della versione 1.1.0, posto B",
    "Secure Boot: attivo",
    "Versione del sistema: 1.1.0, in prova",
    "Versione confermata",
    "Sistema chiuso",
    KERNEL_FINISHED,
];
const BROKEN_VERSION: &[&str] = &[
    "Versione del sistema: 1.1.0, in prova",
    "Riavvio del computer",
    "Versione del sistema: 1.1.0, in prova",
    "Riavvio del computer",
    "Versione del sistema: 1.0.0",
    "Suono aggiornamenti.fallito: Unavailable",
    "Sistema chiuso",
    KERNEL_FINISHED,
];
const FAILED_VERSION: &[&str] = &[
    "Versione del sistema: 1.0.0",
    "Suono alimentazione.avvio: Unavailable",
    "Sistema chiuso",
    KERNEL_FINISHED,
];
const UPDATE: &[&str] = &[
    "Versione del sistema: 1.0.0",
    "Immagini alterate rifiutate",
    "Nuova versione installata: 1.1.0",
    "Riavvio del computer",
    "Versione del sistema: 1.1.0, in prova",
    "Versione confermata",
    "Nessun altro accesso",
    "Sistema chiuso",
    KERNEL_FINISHED,
];
const ONLINE_UPDATE: &[&str] = &[
    "Versione del sistema: 1.0.0",
    "Nessuna ricerca senza consenso",
    "Nuova versione disponibile: 1.1.0",
    "Scelta conservata",
    "Scaricamento interrotto dall'utente",
    "Nuova versione scaricata e installata",
    "Riavvio del computer",
    "Versione del sistema: 1.1.0, in prova",
    "Versione confermata",
    "Nessun altro accesso",
    "Sistema chiuso",
    KERNEL_FINISHED,
];
const WINDOWS: &[&str] = &[
    "Schermo 1: 1280x800",
    "Servizio grafico pronto",
    "Due finestre mostrate",
    "Programma interrotto",
    "Programma scollegato: richiesta grafica errata",
    "Richieste errate rifiutate",
    "Programmi invadenti chiusi",
    "Zona aggiornata",
    "Finestre chiuse",
    "Finestre provate",
    "Sistema chiuso",
    KERNEL_FINISHED,
];
const INTERACTION: &[&str] = &[
    "Dispositivi di input pronti: 3",
    "Finestre pronte",
    "Testo: chiusa",
    "Interazione provata",
    "Sistema chiuso",
    KERNEL_FINISHED,
];
const BACKUPS: &[&str] = &[
    "Chiave di recupero",
    "Copia di sicurezza eseguita",
    "Disco delle copie da ricollegare",
    "Copia di sicurezza già presente",
    "Suono file.backup-fallito: Unavailable",
    "Copie automatiche provate",
    "Sistema chiuso",
    KERNEL_FINISHED,
];
const REPAIRS: &[&str] = &[
    "Perdite trovate: 3",
    "Disco pieno, file esclusi: ",
    "Disco su cui copiare tolto",
    "Disco danneggiato tolto",
    "Recuperati in: ",
    "Disco in eliminazione tolto",
    "Eliminato /lavoro/perso 2.txt",
    "Eseguito: /lavoro/perso 2.txt",
    "Volume allungato e riempito",
    "Riparazione provata",
    "Sistema chiuso",
    KERNEL_FINISHED,
];
const LAUNCHER: &[&str] = &[
    "Scrivania di mario",
    "Scrivania terminata: exit code: 10",
    "Sistema chiuso",
    "Riavvio del computer",
    "Scrivania di mario",
    "Scrivania terminata: exit code: 0",
    "Scrivania di anna",
    "Scrivania terminata: exit code: 11",
    "Sistema chiuso",
    "Spegnimento del computer",
];
const SETTINGS: &[&str] = &[
    "Scrivania di mario",
    "Applicazione in uso indicata al kernel",
    "Profilo di sistema: Gaming",
    "Profilo di sistema: Creative",
    "Profilo di sistema: Development",
    "Profilo di sistema: Efficiency",
    "Scrivania terminata: exit code: 0",
    // Il profilo finisce con la sessione di chi lo ha scelto.
    "Profilo di sistema: Balanced",
    "Scrivania di anna",
    "Profilo di sistema: Performance",
    "Scrivania terminata: exit code: 11",
    "Sistema chiuso",
    "Spegnimento del computer",
];
const NETWORK_SETTINGS: &[&str] = &[
    "Scrivania di mario",
    "Scrivania terminata: exit code: 0",
    "Scrivania di anna",
    "Scrivania terminata: exit code: 11",
    "Sistema chiuso",
    "Spegnimento del computer",
];
const FILES: &[&str] = &[
    "Scrivania di mario",
    "Scrivania terminata: exit code: 0",
    "Scrivania di anna",
    "Scrivania terminata: exit code: 11",
    "Sistema chiuso",
    "Spegnimento del computer",
];
const STORE: &[&str] = &[
    "Scrivania di mario",
    "Scrivania terminata: exit code: 0",
    "Scrivania di anna",
    "Scrivania terminata: exit code: 11",
    "Sistema chiuso",
    "Spegnimento del computer",
];
const LIVE_SHELL: &[&str] = &[
    "Scrivania di mario",
    "Scrivania terminata: exit code: 0",
    "Scrivania di anna",
    "Scrivania terminata: exit code: 11",
    "Sistema chiuso",
    "Spegnimento del computer",
];
const CONTROLS: &[&str] = &[
    "Scrivania di mario",
    "Scrivania terminata: exit code: 0",
    "Scrivania di anna",
    "Scrivania terminata: exit code: 11",
    "Sistema chiuso",
    "Spegnimento del computer",
];
const LOGIN: &[&str] = &[
    "Schermata di accesso pronta",
    "Scrivania di mario",
    "Suono sessione.blocco: Unavailable",
    "Servizio grafico interrotto",
    "Servizio grafico pronto",
    "interruzione chiesta dalla prova",
    "Lo schermo resta bloccato",
    "Suono sessione.sblocco: Unavailable",
    "Scrivania terminata: exit code: 0",
    "Schermata di accesso pronta",
    "Scrivania di anna",
    "Scrivania terminata: exit code: 0",
    "Schermata di accesso pronta",
    "Scrivania di ospite",
    "Scrivania terminata: exit code: 0",
    "Sistema chiuso",
    "Spegnimento del computer",
];
const ENCRYPTED_NAMES: &[&str] = &[
    "Scrivania di mario",
    "Scrivania terminata: exit code: 0",
    "Scrivania di anna",
    "Scrivania terminata: exit code: 11",
    "Sistema chiuso",
    "Spegnimento del computer",
];
const DESKTOP: &[&str] = &[
    "Scrivania di mario",
    "Scrivania terminata: exit code: 0",
    "Scrivania di anna",
    "Scrivania terminata: exit code: 0",
    "Scrivania di luca",
    "Scrivania terminata: exit code: 11",
    "Sistema chiuso",
    "Spegnimento del computer",
];

pub(crate) const ALL: &[Scenario] = &[
    DEFAULT,
    Scenario {
        name: "dati",
        description: "il kernel riceve anche un modulo e uno schermo, su cui mostra il logo",
        program: Program::Kernel,
        optional_data: true,
        programs: false,
        devices: Devices::None,
        processor: Processor::Basic,
        processors: 1,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            KERNEL_STARTED,
            // L'inizio del numero di secondi impostato da `vm.rs`.
            "Data di avvio: 18935534",
            "Framebuffer: 1280x800",
            "ACPI: revisione",
            "Modulo: prova, 27 byte",
            "Moduli: 1",
            "Schermata di avvio mostrata",
            "Data provata",
            "Schermata di avvio verificata",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "interruzione",
        description: "il kernel riprende dopo un'eccezione",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::None,
        processor: Processor::Basic,
        processors: 1,
        exit_code: KERNEL_SUCCESS,
        messages: &[KERNEL_STARTED, "Eccezione: ", "(#BP)", KERNEL_FINISHED],
    },
    fatal(
        "panic",
        "panic del kernel",
        &[
            KERNEL_STARTED,
            "[PANIC]",
            "kernel/nova-kernel/src/tests.rs",
            "panic richiesto dalla prova",
        ],
    ),
    fatal(
        "divisione",
        "divisione per zero",
        &[KERNEL_STARTED, "[PANIC]", "(#DE)", "file del kernel"],
    ),
    fatal(
        "istruzione",
        "istruzione non valida",
        &[KERNEL_STARTED, "[PANIC]", "(#UD)", "file del kernel"],
    ),
    fatal(
        "indirizzo",
        "indirizzo non rappresentabile",
        &[KERNEL_STARTED, "[PANIC]", "(#GP)", "file del kernel"],
    ),
    fatal(
        "pagina",
        "lettura di memoria non mappata",
        &[
            KERNEL_STARTED,
            "[PANIC]",
            "(#PF), lettura all'indirizzo 0x1000, pagina assente",
            "file del kernel",
        ],
    ),
    fatal(
        "scrittura",
        "scrittura nel codice del kernel",
        &[
            KERNEL_STARTED,
            "[PANIC]",
            "(#PF), scrittura all'indirizzo 0xffffffff",
            "accesso vietato",
        ],
    ),
    fatal(
        "esecuzione",
        "esecuzione di dati",
        &[
            KERNEL_STARTED,
            "[PANIC]",
            "(#PF), esecuzione all'indirizzo 0xffffffff",
            "accesso vietato",
        ],
    ),
    fatal(
        "stack",
        "esaurimento dello stack",
        &[KERNEL_STARTED, "[PANIC]", "(#DF)", "file del kernel"],
    ),
    Scenario {
        name: "memoria",
        description: "assegnazione e restituzione di pagine e heap",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::None,
        processor: Processor::Basic,
        processors: 1,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            KERNEL_STARTED,
            MEMORY_READY,
            "Pagine fisiche provate",
            "Pagine virtuali provate",
            "Heap provato",
            KERNEL_FINISHED,
        ],
    },
    fatal(
        "liberata",
        "lettura di una pagina restituita",
        &[
            MEMORY_READY,
            "[PANIC]",
            "(#PF), lettura all'indirizzo 0xffff",
            "pagina assente",
        ],
    ),
    fatal(
        "guardia",
        "scrittura prima di un blocco di pagine",
        &[
            MEMORY_READY,
            "[PANIC]",
            "(#PF), scrittura all'indirizzo 0xffff",
            "pagina assente",
        ],
    ),
    fatal(
        "mappa-codice",
        "scrittura nel codice tramite la mappa diretta",
        &[
            MEMORY_READY,
            "[PANIC]",
            "(#PF), scrittura all'indirizzo 0xffff",
            "accesso vietato",
        ],
    ),
    fatal(
        "mappa-dati",
        "esecuzione tramite la mappa diretta",
        &[
            MEMORY_READY,
            "[PANIC]",
            "(#PF), esecuzione all'indirizzo 0xffff",
            "accesso vietato",
        ],
    ),
    Scenario {
        processor: Processor::Modern,
        ..fatal(
            "utente",
            "lettura di una pagina utente dal kernel",
            &[
                "SMEP attivo, SMAP attivo",
                "[PANIC]",
                "(#PF), lettura all'indirizzo 0x400000, accesso vietato",
            ],
        )
    },
    Scenario {
        processor: Processor::Modern,
        ..fatal(
            "utente-codice",
            "esecuzione di una pagina utente dal kernel",
            &[
                "SMEP attivo, SMAP attivo",
                "[PANIC]",
                "(#PF), esecuzione all'indirizzo 0x400000, accesso vietato",
            ],
        )
    },
    Scenario {
        name: "tempo",
        description: "orologio, timer e lavoro rinviato",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::None,
        processor: Processor::Basic,
        processors: 1,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Interrupt attivi",
            "Orologio provato",
            "Timer provati",
            "Attesa degli interrupt provata",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "sospensione",
        description: "computer sospeso due volte: processori, orologio, isolamento e driver riprendono",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Suspension,
        processor: Processor::Basic,
        processors: 3,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Sospensione in memoria: disponibile",
            "Sospensione rifiutata",
            "Gestore dei dispositivi provato",
            "Computer risvegliato",
            "Computer risvegliato",
            "Gestore dei dispositivi provato",
            "Sospensione provata",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "thread",
        description: "thread, attese e suddivisione del tempo",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::None,
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Thread provati: 2000",
            "Attese provate",
            "Suddivisione del tempo provata",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "computer",
        description: "le prove che la chiavetta offre nel menu, tutte insieme, con due processori AMD",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::None,
        processor: Processor::ExposedAmd,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Processori provati: 2",
            "Isolamento provato",
            "Difese provate",
            "Profili provati",
            "Prove del computer riuscite: 12",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "processo",
        description: "programmi con memoria propria, avviati e fermati",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::None,
        processor: Processor::Basic,
        processors: 4,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Programma avviato",
            "Processi provati: 200",
            "Fine forzata provata",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "isolamento",
        description: "programmi ostili fermati senza danni al resto",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::None,
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "SMEP attivo, SMAP attivo",
            "Istruzioni AVX nei programmi: permesse",
            "Chiamate provate",
            "Isolamento provato",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "difese",
        description: "difese dall'esecuzione speculativa con un processore Intel esposto",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::None,
        processor: Processor::ExposedIntel,
        processors: 4,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Esecuzione speculativa: tabelle separate attive, salti protetti a ogni ingresso, \
             previsioni scartate al cambio di programma",
            "buffer cancellati",
            "Istruzioni AVX nei programmi: vietate",
            "Pagine del kernel nei programmi",
            "Registri dei programmi cancellati",
            "Isolamento provato",
            "Difese provate",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "difese-thread",
        description: "programmi con più thread e difese attive, con un processore Intel esposto",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::None,
        processor: Processor::ExposedIntel,
        processors: 4,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Esecuzione speculativa: tabelle separate attive, salti protetti a ogni ingresso, \
             previsioni scartate al cambio di programma",
            "buffer cancellati",
            "Pagine del kernel nei programmi",
            "Registri dei programmi cancellati",
            "Fine di programmi con più thread provata",
            "Difese provate",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "difese-messaggi",
        description: "messaggi tra programmi e difese attive, con un processore Intel esposto",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::None,
        processor: Processor::ExposedIntel,
        processors: 4,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Esecuzione speculativa: tabelle separate attive, salti protetti a ogni ingresso, \
             previsioni scartate al cambio di programma",
            "buffer cancellati",
            "Pagine del kernel nei programmi",
            "Registri dei programmi cancellati",
            "Handle e canali provati",
            "Difese provate",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "difese-amd",
        description: "difese dall'esecuzione speculativa con un processore AMD esposto",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::None,
        processor: Processor::ExposedAmd,
        processors: 4,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Esecuzione speculativa: tabelle separate non necessarie, salti protetti a ogni \
             ingresso, previsioni scartate a ogni ingresso",
            "buffer cancellati",
            "Isolamento provato",
            "Difese provate",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "difese-amd-thread",
        description: "programmi con più thread e difese attive, con un processore AMD esposto",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::None,
        processor: Processor::ExposedAmd,
        processors: 4,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Esecuzione speculativa: tabelle separate non necessarie, salti protetti a ogni \
             ingresso, previsioni scartate a ogni ingresso",
            "buffer cancellati",
            "Fine di programmi con più thread provata",
            "Difese provate",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "difese-amd-messaggi",
        description: "messaggi tra programmi e difese attive, con un processore AMD esposto",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::None,
        processor: Processor::ExposedAmd,
        processors: 4,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Esecuzione speculativa: tabelle separate non necessarie, salti protetti a ogni \
             ingresso, previsioni scartate a ogni ingresso",
            "buffer cancellati",
            "Handle e canali provati",
            "Difese provate",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "costo",
        description: "tempo di chiamate e messaggi, significativo solo su un processore reale",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::None,
        processor: Processor::Basic,
        processors: 1,
        exit_code: KERNEL_SUCCESS,
        messages: &["Chiamata: ", "Richiesta e risposta: ", KERNEL_FINISHED],
    },
    Scenario {
        name: "thread-programmi",
        description: "più thread nello stesso programma, coordinati e terminati insieme",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::None,
        processor: Processor::Basic,
        processors: 4,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Thread coordinati",
            "Thread di un programma provati",
            "Fine di programmi con più thread provata",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "quote",
        description: "limiti di thread e di tempo di programmi che ne avviano altri",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::None,
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Limite di tempo provato",
            "Tempo diviso tra i gruppi",
            "Limite di thread provato",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "profili",
        description: "tempo del lavoro in secondo piano e delle applicazioni secondo il profilo di sistema",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::None,
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Profilo di sistema: Balanced",
            "Profilo di sistema: Performance",
            "Profilo di sistema: Efficiency",
            "Profilo di sistema: Gaming",
            "Profilo di sistema: Creative",
            "Profilo di sistema: Development",
            "Profili provati",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "messaggi",
        description: "handle, eventi e messaggi tra programmi",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::None,
        processor: Processor::Basic,
        processors: 4,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Handle e canali provati",
            "Richieste provate: 1200",
            "Servizi interrotti provati",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "condivisa",
        description: "memoria condivisa tra programmi",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::None,
        processor: Processor::Basic,
        processors: 4,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Memoria condivisa provata",
            "Immagine 4K condivisa",
            "Usi vietati provati",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "servizi",
        description: "servizi avviati, collegati e riavviati dal loro gestore",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::None,
        processor: Processor::Basic,
        processors: 4,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Avvio da un programma provato",
            "Definizioni errate rifiutate",
            "Servizi collegati e riavviati",
            "Servizi difettosi abbandonati",
            "Avvio su richiesta provato",
            "Risorse dei servizi provate",
            "Gestore dei servizi provato",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "processori",
        description: "quattro processori usano insieme la memoria",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::None,
        processor: Processor::Basic,
        processors: 4,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Processori: 4, in uso 4",
            "Processori provati: 4",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "topologia",
        description: "thread distribuiti tra core, cache e nodi, con memoria vicina",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Nodes,
        processor: Processor::Modern,
        processors: 8,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Processori: 8, in uso 8",
            "Topologia: 8 processori, 4 core, 2 cache, 2 nodi",
            "Memoria vicina a ogni processore",
            "Un core per ogni thread",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        processors: 2,
        ..fatal(
            "liberata-altro",
            "lettura di una pagina restituita da un altro processore",
            &[
                "Lettura dal processore 1",
                "[PANIC]",
                "(#PF), lettura all'indirizzo 0xffff",
                "pagina assente",
            ],
        )
    },
    Scenario {
        name: "dispositivi",
        description: "registri, interrupt e memoria di un dispositivo usati da un programma",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Direct,
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Dispositivo provato",
            "Uso di un dispositivo provato",
            "Tabella degli interrupt da raggiungere",
            "Dispositivo abbandonato e ripreso",
            "non ripristinabile",
            "Dispositivo senza ripristino provato",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "chiamate",
        description: "programmi che chiamano il kernel con numeri e argomenti scelti a caso",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Isolated,
        processor: Processor::Basic,
        processors: 4,
        exit_code: KERNEL_SUCCESS,
        messages: &["Chiamate a caso provate", KERNEL_FINISHED],
    },
    Scenario {
        name: "driver",
        description: "driver scelti, controllati e riavviati dal gestore dei dispositivi",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Isolated,
        processor: Processor::Basic,
        processors: 4,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Driver vero provato",
            "Driver interrotti e bloccati provati",
            "Driver abbandonati provati",
            "Gestore dei dispositivi provato",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "iommu",
        description: "dispositivi limitati alla memoria e agli interrupt del loro driver",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Isolated,
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Isolamento dei dispositivi: attivo",
            "Accesso alla memoria rifiutato",
            "Memoria condivisa con un dispositivo provata",
            "Memoria altrui protetta",
            "Dispositivo provato",
            "Uso di un dispositivo provato",
            "Dispositivo abbandonato e ripreso",
            "isolato, affidato al prossimo driver",
            "Dispositivo senza ripristino provato",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "iommu-riservata",
        description: "aree di memoria che il firmware riserva alla scheda grafica",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Reserved,
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "area riservata 0xfe000000-0xfe002000",
            "area riservata 0x1000000-0x1001000 rifiutata: è memoria in uso",
            "Isolamento dei dispositivi: attivo, Intel",
            "Memoria altrui protetta",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "iommu-amd",
        description: "come iommu, con l'unità dei computer AMD",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::IsolatedByAmd,
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Isolamento dei dispositivi: attivo, Amd",
            "Memoria condivisa con un dispositivo provata",
            "Memoria altrui protetta",
            "Dispositivo provato",
            "isolato, affidato al prossimo driver",
            "Uso di un dispositivo provato",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "disco",
        description: "settori letti, scritti e conservati da un disco virtuale",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Disks(Interface::Virtio),
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Isolamento dei dispositivi: attivo",
            "Letture e scritture provate",
            "Errori del disco provati",
            "Memoria dei client provata",
            "Parti del disco provate",
            "Disco lento atteso",
            "Contenuto conservato",
            "Disco in sola lettura provato",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "disco-nvme",
        description: "le stesse prove con un disco NVMe",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Disks(Interface::Nvme),
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Isolamento dei dispositivi: attivo",
            "Letture e scritture provate",
            "Errori del disco provati",
            "Memoria dei client provata",
            "Parti del disco provate",
            "Disco lento atteso",
            "Contenuto conservato",
            "Disco in sola lettura provato",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "disco-sata",
        description: "le stesse prove con due dischi SATA",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Disks(Interface::Sata),
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Isolamento dei dispositivi: attivo",
            "Driver sata pronto",
            "Letture e scritture provate",
            "Errori del disco provati",
            "Memoria dei client provata",
            "Parti del disco provate",
            "Disco lento atteso",
            "Contenuto conservato",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "rete",
        description: "pacchetti scambiati con un router simulato, tramite una scheda virtuale",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Network,
        // Per i numeri casuali.
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Isolamento dei dispositivi: attivo",
            "Pacchetti scambiati",
            "Pacchetti in eccesso provati",
            "Porte sostituite",
            "Client difettosi provati",
            "Indirizzo ricevuto dalla rete",
            "Connessione TCP provata",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "rete-intel",
        description: "come rete, con una scheda Intel 82574L simulata",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::RealNetwork("e1000e"),
        // Per i numeri casuali.
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Isolamento dei dispositivi: attivo",
            "Pacchetti scambiati",
            "Pacchetti in eccesso provati",
            "Porte sostituite",
            "Client difettosi provati",
            "Indirizzo ricevuto dalla rete",
            "Connessione TCP provata",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "rete-intel-server",
        description: "come rete, con una scheda Intel 82576 simulata",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::RealNetwork("igb"),
        // Per i numeri casuali.
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Isolamento dei dispositivi: attivo",
            "Pacchetti scambiati",
            "Pacchetti in eccesso provati",
            "Porte sostituite",
            "Client difettosi provati",
            "Indirizzo ricevuto dalla rete",
            "Connessione TCP provata",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "rete-realtek",
        description: "come rete, con una scheda Realtek 8139C+ simulata",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::RealNetwork("rtl8139"),
        // Per i numeri casuali.
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Isolamento dei dispositivi: attivo",
            "Pacchetti scambiati",
            "Pacchetti in eccesso provati",
            "Porte sostituite",
            "Client difettosi provati",
            "Indirizzo ricevuto dalla rete",
            "Connessione TCP provata",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "audio",
        description: "suono riprodotto e registrato per intero, tramite due schede virtuali",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Sound,
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Isolamento dei dispositivi: attivo",
            "Suono riprodotto",
            "Porte sostituite",
            "Client difettosi provati",
            "Driver sostituito durante il suono",
            "Suoni uniti",
            "Volumi provati",
            "Suoni abbassati per la voce",
            "Permessi e limiti dell'audio provati",
            "Servizio audio sostituito",
            "Registrazione provata",
            "Registrazione ripresa",
            "Microfono provato",
            "Cambio di scheda provato",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "audio-hda",
        description: "le stesse prove di audio con due schede Intel HDA, come quelle dei computer",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::HdaSound,
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Isolamento dei dispositivi: attivo",
            "Suono riprodotto",
            "Porte sostituite",
            "Client difettosi provati",
            "Driver sostituito durante il suono",
            "Suoni uniti",
            "Volumi provati",
            "Suoni abbassati per la voce",
            "Permessi e limiti dell'audio provati",
            "Servizio audio sostituito",
            "Registrazione provata",
            "Registrazione ripresa",
            "Microfono provato",
            "Cambio di scheda provato",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "schermo",
        description: "immagini e puntatore su due schermi virtuali, riletti punto per punto",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Screens,
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Isolamento dei dispositivi: attivo",
            "Prima immagine mostrata",
            "Immagine 4K mostrata",
            "Zona aggiornata",
            "Puntatore mostrato",
            "Secondo schermo mostrato",
            "Schermi lasciati",
            "Driver dello schermo sostituito",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "input",
        description: "tastiera, mouse, tavoletta e schermo tattile virtuali",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Inputs,
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Isolamento dei dispositivi: attivo",
            "Tasti ricevuti: 105",
            "Istanti provati",
            "Perdita segnalata",
            "Tastiera provata",
            "Mouse provato",
            "Tavoletta provata",
            "Schermo tattile provato",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "ps2",
        description: "tastiera e mouse PS/2, come quelli interni dei portatili",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Ps2,
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Controller PS/2 presente",
            "Comandi pericolosi rifiutati",
            "Tastiera PS/2 e mouse o touchpad",
            "Tasti ricevuti: 105",
            "Istanti provati",
            "Tastiera provata",
            "Mouse provato",
            "Secondo driver provato",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "sospensione-ps2",
        description: "tastiera e mouse PS/2 dopo il risveglio del computer",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::SuspendedPs2,
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Controller PS/2 presente",
            "Computer risvegliato",
            "Comandi pericolosi rifiutati",
            "Tastiera PS/2 e mouse o touchpad",
            "Tasti ricevuti: 105",
            "Istanti provati",
            "Tastiera provata",
            "Mouse provato",
            "Secondo driver provato",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "audio-usb",
        description: "cuffie USB collegate e tolte mentre un programma suona",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::UsbSound,
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Isolamento dei dispositivi: attivo",
            "Cuffie USB provate",
            "Cuffie USB tolte",
            "Suono passato alle cuffie USB",
            "Suono tornato al computer",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "usb",
        description: "tastiera e mouse USB, collegati e tolti a macchina accesa",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Usb,
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Isolamento dei dispositivi: attivo",
            "Tastiera USB provata",
            "Mouse USB provato",
            "Mouse USB tolto",
            "Tavoletta USB provata",
            "Tastiera provata dietro un concentratore",
            "Mouse provato dietro due concentratori",
            "Concentratore tolto con il mouse",
            "Tastiera USB ricollegata",
            "Driver USB sostituito",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "dischi-esterni",
        description: "file di chiavette preparate da altri sistemi, letti, modificati e preparati da capo",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::ExternalDisks,
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Isolamento dei dispositivi: attivo",
            "Disco esterno letto",
            "Scritture e richieste errate rifiutate",
            "Disco esterno tolto",
            "Disco esterno 0 non leggibile: Table",
            "Disco exFAT letto",
            "Disco NTFS letto",
            "Dischi FAT ed exFAT modificati",
            "Disco tolto durante una scrittura",
            "Disco illeggibile preparato",
            "Disco diviso",
            "Altri dischi esterni provati",
            "Driver dei dischi esterni chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "chiavetta",
        description: "chiavette USB collegate e tolte a macchina accesa, con errori e rallentamenti",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::UsbDisks,
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Isolamento dei dispositivi: attivo",
            "disco pronto, 8 MiB",
            "Chiavetta letta e scritta",
            "Errori della chiavetta provati",
            "Tastiera provata con la chiavetta ferma",
            "Chiavetta tolta",
            ".1: 46f4:0001, disco",
            "disco pronto, 8 MiB, in sola lettura",
            "Seconda chiavetta provata",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "chiavetta-usb2",
        description: "le stesse chiavette con un controller USB 2.0 dei computer non recenti",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Usb2Disks,
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Isolamento dei dispositivi: attivo",
            "disco pronto, 8 MiB",
            "Chiavetta letta e scritta",
            "Errori della chiavetta provati",
            "Tastiera provata con la chiavetta ferma",
            "Chiavetta tolta",
            ": 46f4:0001, disco",
            "disco pronto, 8 MiB, in sola lettura",
            "Seconda chiavetta provata",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "usb1",
        description: "gli stessi dispositivi con un controller USB 1.1, come nei computer più vecchi",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Usb1,
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Isolamento dei dispositivi: attivo",
            "Tastiera USB provata",
            "Mouse USB provato",
            "Mouse USB tolto",
            "Tavoletta USB provata",
            "Tastiera provata dietro un concentratore",
            "Mouse provato dietro due concentratori",
            "Concentratore tolto con il mouse",
            "Tastiera USB ricollegata",
            "Driver USB sostituito",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "chiavetta-usb1",
        description: "le stesse chiavette con un controller USB 1.1",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Usb1Disks,
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Isolamento dei dispositivi: attivo",
            "disco pronto, 8 MiB",
            "Chiavetta letta e scritta",
            "Errori della chiavetta provati",
            "Tastiera provata con la chiavetta ferma",
            "Chiavetta tolta",
            ": 46f4:0001, disco",
            "disco pronto, 8 MiB, in sola lettura",
            "Seconda chiavetta provata",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "usb1-intel",
        description: "gli stessi dispositivi con un controller USB 1.1 dei computer Intel, che si usa con le porte",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::IntelUsb1,
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Isolamento dei dispositivi: attivo",
            "Porte degli altri dispositivi rifiutate",
            "Tastiera USB provata",
            "Mouse USB provato",
            "Mouse USB tolto",
            "Tavoletta USB provata",
            "Tastiera provata dietro un concentratore",
            "Mouse provato dietro due concentratori",
            "Concentratore tolto con il mouse",
            "Tastiera USB ricollegata",
            "Driver USB sostituito",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "chiavetta-usb1-intel",
        description: "le stesse chiavette con un controller USB 1.1 dei computer Intel",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::IntelUsb1Disks,
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Isolamento dei dispositivi: attivo",
            "disco pronto, 8 MiB",
            "Chiavetta letta e scritta",
            "Errori della chiavetta provati",
            "Tastiera provata con la chiavetta ferma",
            "Chiavetta tolta",
            ": 46f4:0001, disco",
            "disco pronto, 8 MiB, in sola lettura",
            "Seconda chiavetta provata",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "schermo-avvio",
        description: "immagini sullo schermo lasciato dal firmware, senza un driver della scheda",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::FirmwareScreen,
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Schermata di avvio mostrata",
            "Schermo del firmware aggiornato",
            "Driver dello schermo del firmware sostituito",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "schermo-blocco",
        description: "messaggi del kernel sullo schermo, fino al motivo di un blocco",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::KernelScreen,
        processor: Processor::Basic,
        processors: 2,
        // Il kernel resta fermo: è il controllo a chiudere QEMU.
        exit_code: 0,
        messages: &[
            "Schermata di avvio mostrata",
            "Messaggi sullo schermo",
            "[PANIC]",
        ],
    },
    Scenario {
        name: "file",
        description: "file e cartelle di una partizione, con permessi per ogni programma",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Volume,
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "File e cartelle provati",
            "Permessi per cartella provati",
            "Interruzione del servizio provata",
            "Assenza del disco provata",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "volumi",
        description: "partizioni di un disco aperte, chiuse, perse e ritrovate",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Volumes(Interface::Virtio),
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Volumi trovati",
            "Volumi aperti con permessi",
            "Chiusura di un volume provata",
            "Disco perso e ritrovato",
            "Volume protetto provato",
            "Servizio dei file ripreso",
            "Servizi interrotti provati",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "disco-cifrato",
        description: "un volume LUKS2 aperto con la frase, perso, ritrovato e bloccato",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::EncryptedVolume,
        // Ha le istruzioni AES.
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Senza la frase il volume non si apre",
            "Volume cifrato aperto e modificato",
            "Disco cifrato perso e ritrovato",
            "Volume bloccato e riaperto con la chiave di recupero",
            "Velocità misurata",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "settori-grandi",
        description: "le stesse operazioni su un disco NVMe con settori da 4096 byte",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Volumes(Interface::Nvme),
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Volumi trovati",
            "Volumi aperti con permessi",
            "Chiusura di un volume provata",
            "Disco perso e ritrovato",
            "Volume protetto provato",
            "Servizio dei file ripreso",
            "Servizi interrotti provati",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "sistema",
        description: "sistema completo, avviato dal disco, che riparte dopo un'interruzione",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::System,
        processor: Processor::Basic,
        processors: 4,
        exit_code: KERNEL_SUCCESS,
        messages: SYSTEM,
    },
    Scenario {
        name: "identita",
        description: "accessi, sessioni, cartelle personali e amministrazione degli utenti",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Identity,
        // Serve il generatore di numeri casuali del processore.
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: IDENTITY,
    },
    Scenario {
        name: "suoni-guasto",
        description: "il servizio audio si interrompe durante un suono di sistema, poi i suoni riprendono",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::SoundFault,
        // Serve il generatore di numeri casuali del processore.
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Suono alimentazione.avvio: Played",
            "guasto richiesto dalla prova",
            "Suoni ripresi dopo il riavvio dell'audio",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "servizi-ritrovati",
        description: "rete e audio si interrompono, e la sessione li ritrova per le applicazioni successive",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Restored,
        // Serve il generatore di numeri casuali del processore.
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Rete usata",
            "guasto richiesto dalla prova",
            "Servizio della sessione ritrovato: rete",
            "Rete usata",
            "Rete ritrovata da un'altra applicazione",
            "guasto richiesto dalla prova",
            "Servizio della sessione ritrovato: audio",
            "Audio ritrovato",
            "Scrivania terminata: exit code: 0",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "permessi",
        description: "applicazioni isolate, con i soli permessi scelti dall'utente, e segreti",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Permissions,
        // Serve il generatore di numeri casuali del processore.
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: PERMISSIONS,
    },
    Scenario {
        name: "pacchetti",
        description: "applicazioni installate, aggiornate e rimosse da pacchetti firmati",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Packages,
        // Serve il generatore di numeri casuali del processore.
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: PACKAGES,
    },
    Scenario {
        name: "applicazioni",
        description: "applicazioni firmate avviate e fermate dal loro gestore",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Applications,
        // Serve il generatore di numeri casuali del processore.
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Applicazione avviata: finire",
            "Applicazione finita da sola",
            "Applicazioni alterate rifiutate",
            "Il sistema funziona senza il supporto per Linux",
            "Applicazione avviata: attendere",
            "Applicazione fermata",
            "Scrivania terminata: exit code: 0",
            "Nessun altro accesso",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "caratteri",
        description: "pacchetti di caratteri installati, prestati alle applicazioni e rimossi",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Fonts,
        // Serve il generatore di numeri casuali del processore.
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Caratteri «guasti» non utilizzabili",
            "Caratteri guasti sul disco non prestati",
            "Caratteri alterati, incompleti o di altri rifiutati",
            "Caratteri conservati",
            "Caratteri installati e prestati in sola lettura",
            "Una sola copia per tutte le applicazioni",
            "Caratteri aggiornati",
            "Caratteri rimossi, ma non a chi li stava usando",
            "Scrivania terminata: exit code: 0",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "scritture",
        description: "testi cinesi, giapponesi e coreani in una finestra, con i caratteri installati",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Writings,
        // Serve il generatore di numeri casuali del processore.
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Scritture pronte",
            "Testi cinesi, giapponesi e coreani mostrati",
            "Scrivania terminata: exit code: 0",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "kit",
        description: "applicazioni create, compilate e firmate con il solo kit, installate e usate",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Kit,
        // Serve il generatore di numeri casuali del processore.
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: KIT,
    },
    Scenario {
        name: "archivio",
        description: "applicazioni e aggiornamenti scaricati da un archivio firmato",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Repository,
        // Serve il generatore di numeri casuali del processore.
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: REPOSITORY,
    },
    Scenario {
        name: "installazione",
        description: "il sistema parte da un disco su cui è stato installato accanto a un altro",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Installed(Interface::Virtio),
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: INSTALLED,
    },
    Scenario {
        name: "installazione-nvme",
        description: "il sistema installato parte da un disco NVMe",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Installed(Interface::Nvme),
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: INSTALLED,
    },
    Scenario {
        name: "installazione-sata",
        description: "il sistema installato parte da un disco SATA",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Installed(Interface::Sata),
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Versione del sistema: 1.0.0",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "sistema-usb",
        description: "il sistema parte da una chiavetta e riprende se viene tolta e ricollegata",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Installed(Interface::Usb),
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: USB_SYSTEM,
    },
    Scenario {
        name: "sistema-usb2",
        description: "il sistema parte da una chiavetta collegata a un controller USB 2.0",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Installed(Interface::Usb2),
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Il sistema è su un disco USB",
            "Versione del sistema: 1.0.0",
            "Sistema interrotto: ",
            "Il sistema è su un disco USB",
            "Sistema avviato",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "portatile",
        description: "il sistema con la sua scrivania parte dalla chiavetta e conserva l'utente",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Portable {
            is_open: false,
            is_old: false,
        },
        processor: Processor::Modern,
        processors: 4,
        exit_code: 0,
        messages: &[
            "Il sistema è su un disco USB",
            "Versione del sistema: 1.0.0",
            "Suono sessione.accesso: ",
            // Lo chiede l'utente dal menu.
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
        ],
    },
    Scenario {
        name: "portatile-bios",
        description: "la stessa chiavetta in un computer senza firmware UEFI e senza USB 3.0",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Portable {
            is_open: false,
            is_old: true,
        },
        processor: Processor::Old,
        processors: 2,
        exit_code: 0,
        messages: &[
            // Prima dell'UEFI Secure Boot non esisteva.
            "Secure Boot: spento",
            "Il sistema è su un disco USB",
            "Versione del sistema: 1.0.0",
            "Suono sessione.accesso: ",
            // Lo chiede l'utente dal menu.
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
        ],
    },
    Scenario {
        name: "spegnimento",
        description: "alla chiusura del sistema il computer si spegne, dopo aver salvato i dati",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Installed(Interface::Virtio),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero: un riavvio la farebbe ripartire.
        exit_code: 0,
        messages: SHUTDOWN,
    },
    Scenario {
        name: "riparazione",
        description: "il sistema riparte da un disco danneggiato e poi riparato",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Repaired,
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: INSTALLED,
    },
    Scenario {
        name: "supporto",
        description: "il supporto installa il sistema su un disco vuoto, da cui il computer riparte",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Blank(Medium::Disk),
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: MEDIUM,
    },
    Scenario {
        name: "installazione-guidata",
        description: "installazione dal supporto con mouse e tastiera, su un disco che contiene altro",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Blank(Medium::Window),
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: GUIDED_SETUP,
    },
    Scenario {
        name: "installazione-voce",
        description: "installazione dal supporto con la sola tastiera, ascoltando il lettore dello schermo",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Blank(Medium::Voice),
        processor: Processor::Modern,
        processors: 4,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Ambiente di recupero avviato",
            "Servizio grafico pronto",
            "Dischi esaminati: 2",
            "Lettore dello schermo pronto",
            "Installazione confermata",
            "NOVA OS installato: 1.0.0",
            "NOVA OS: avvio della versione 1.0.0, posto A",
            "Versione del sistema: 1.0.0",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "installazione-cifrata",
        description: "installazione con i documenti cifrati, che all'accensione si aprono solo con la frase, e la frase si cambia",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Blank(Medium::Encrypted),
        processor: Processor::Modern,
        processors: 4,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Ambiente di recupero avviato",
            "Dischi esaminati: 2",
            "Installazione confermata",
            "NOVA OS installato: 1.0.0",
            "NOVA OS: avvio della versione 1.0.0, posto A",
            "Dati cifrati: in attesa della frase",
            "Frase non accettata",
            "Frase dei dati cambiata",
            "Dati cifrati aperti",
            "Schermata di accesso pronta",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "supporto-usb",
        description: "una chiavetta installa il sistema su un disco vuoto, da cui il computer riparte",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Blank(Medium::Usb),
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Ambiente di recupero avviato",
            "Supporto trovato su un disco USB",
            "NOVA OS installato: 1.0.0",
            "NOVA OS: avvio della versione 1.0.0, posto A",
            "Versione del sistema: 1.0.0",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "supporto-bios",
        description: "la stessa chiavetta installa il sistema in un computer senza firmware UEFI, che riparte dal disco",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Blank(Medium::Old),
        processor: Processor::Old,
        processors: 2,
        exit_code: 0,
        messages: &[
            "Ambiente di recupero avviato",
            "Supporto trovato su un disco USB",
            "Computer senza firmware UEFI",
            "NOVA OS installato: 1.0.0",
            "Secure Boot: spento",
            "Versione del sistema: 1.0.0",
            "Sistema chiuso",
        ],
    },
    Scenario {
        name: "installazione-bios",
        description: "installazione con mouse e tastiera in un computer senza firmware UEFI, su tutto il disco",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Blank(Medium::OldWindow),
        processor: Processor::Old,
        processors: 2,
        exit_code: 0,
        messages: &[
            "Ambiente di recupero avviato",
            "Servizio grafico pronto",
            "Computer senza firmware UEFI",
            "Dischi esaminati: 2",
            "Installazione confermata",
            "NOVA OS installato: 1.0.0",
            "Secure Boot: spento",
            "Versione del sistema: 1.0.0",
            "Sistema chiuso",
        ],
    },
    Scenario {
        name: "recupero-bios",
        description: "il supporto ripara un disco che non si avvia più in un computer senza firmware UEFI",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Damaged(Medium::Old),
        processor: Processor::Old,
        processors: 2,
        exit_code: 0,
        messages: &[
            "Ambiente di recupero avviato",
            "Computer senza firmware UEFI",
            "Tabella delle partizioni ricostruita",
            "Dati riparati: ",
            "NOVA OS reinstallato: 1.0.0",
            "Secure Boot: spento",
            "Versione del sistema: 1.0.0",
            "Sistema chiuso",
        ],
    },
    Scenario {
        name: "recupero",
        description: "il supporto ripara un disco che non si avvia più, da cui il computer riparte",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Damaged(Medium::Disk),
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: RESCUE,
    },
    Scenario {
        name: "riparazione-guidata",
        description: "riparazione dal supporto con mouse e tastiera, di un disco che non si avvia più",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Damaged(Medium::Window),
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Ambiente di recupero avviato",
            "Dischi esaminati: 2",
            "Dischi USB trovati: 1",
            "Documenti copiati: 1 file",
            "Correzione confermata: Table",
            "Correzione riuscita: Table",
            "Documenti controllati: ",
            "Correzione confermata: Documents",
            "Correzione riuscita: Documents",
            "Correzione confermata: System",
            "Correzione riuscita: System",
            "NOVA OS: avvio della versione 1.0.0, posto A",
            "Versione del sistema: 1.0.0",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "riparazione-cifrata",
        description: "riparazione dal supporto di un disco con i documenti cifrati, aperti con la frase per copiarli e correggerli",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Damaged(Medium::Encrypted),
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Ambiente di recupero avviato",
            "Dischi esaminati: 2",
            "Riparazione non riuscita: WrongSecret",
            "Documenti cifrati aperti",
            "Dischi USB trovati: 1",
            "Documenti copiati: 1 file",
            "Correzione riuscita: Table",
            "Documenti controllati: ",
            "Correzione riuscita: Documents",
            "Correzione riuscita: System",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "versione-nuova",
        description: "una nuova versione del sistema supera la prova e resta in uso",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Slots(Second::Works),
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: VERSIONS,
    },
    Scenario {
        name: "avvio-protetto",
        description: "con Secure Boot partono solo programma di scelta, caricatore, configurazione, kernel e moduli firmati",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Slots(Second::Signed),
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: SIGNED_VERSION,
    },
    Scenario {
        name: "versione-errata",
        description: "una nuova versione che non si avvia lascia il posto a quella precedente",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Slots(Second::Broken),
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: BROKEN_VERSION,
    },
    Scenario {
        name: "versione-danneggiata",
        description: "con il caricatore di NOVA OS un kernel danneggiato fa partire subito l'altra versione",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Slots(Second::Damaged),
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "NOVA OS: avvio della versione 1.1.0",
            "NOVA OS: avvio impossibile, /nova/kernel.elf: kernel non valido",
            "NOVA OS: avvio della versione 1.0.0",
            "Versione del sistema: 1.0.0",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "versione-fallita",
        description: "un aggiornamento fallito e già segnalato non si segnala di nuovo",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Slots(Second::Failed),
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: FAILED_VERSION,
    },
    Scenario {
        name: "aggiornamento",
        description: "un amministratore installa una nuova versione firmata del sistema",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Slots(Second::Downloaded),
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: UPDATE,
    },
    Scenario {
        name: "aggiornamento-rete",
        description: "una nuova versione del sistema viene trovata, scaricata, installata e provata",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Slots(Second::Published),
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: ONLINE_UPDATE,
    },
    Scenario {
        name: "std",
        description: "programmi letti dal disco che usano la libreria standard di Rust",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Programs,
        processor: Processor::Basic,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: STANDARD_LIBRARY,
    },
    Scenario {
        name: "shell",
        description: "brush esegue script con gli stessi risultati di bash",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Shell,
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: SHELL,
    },
    Scenario {
        name: "linux",
        description: "programmi per Linux, le cui chiamate sono tradotte fuori dal kernel",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Linux,
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Argomenti e variabili ricevuti",
            "Libreria standard di Linux utilizzabile",
            "Tempo e attese provati",
            "Computer descritto: 2 processori",
            "Memoria provata",
            "File provati",
            "Terminale provato",
            "Processo senza permessi provato",
            // Le righe del programma passano da un flusso: possono comparire dopo quelle del traduttore.
            "Chiamata di Linux non supportata: io_uring_setup (425)",
            "Chiamata di Linux non supportata: sconosciuta (5000)",
            "Richieste errate rifiutate",
            "Programma Linux provato",
            // Lo stesso programma, a indirizzi fissi.
            "Programma Linux provato",
            "nova-linux: programma non trovato",
            "nova-linux: non è un programma per Linux x86-64",
            "nova-linux: memoria insufficiente",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "linux-dinamico",
        description: "programma per Linux con librerie dinamiche",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Linux,
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &["Programma Linux provato", KERNEL_FINISHED],
    },
    Scenario {
        name: "linux-pacchetti",
        description: "applicazioni per Linux da pacchetti firmati, con i soli permessi concessi",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::LinuxApplications,
        processor: Processor::Modern,
        processors: 3,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Applicazioni per Linux riconosciute",
            "Shell avviata: primo avvio",
            "Rete negata",
            "Shell avviata: secondo avvio",
            "Nomi tradotti",
            "Attese su molti file provate",
            "Applicazione per Linux fermata",
            "Scrivania terminata: exit code: 0",
            "Nessun altro accesso",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "linux-comandi",
        description: "comandi di base di Ubuntu, mai modificati per NOVA OS",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::LinuxTools(linux::COMMANDS),
        processor: Processor::Modern,
        processors: 3,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Tutti i programmi provati",
            "Scrivania terminata: exit code: 0",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "linux-strumenti",
        description: "git, perl, python e altri strumenti di Ubuntu, mai modificati per NOVA OS",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::LinuxTools(linux::TOOLKIT),
        processor: Processor::Modern,
        processors: 3,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Tutti i programmi provati",
            "Scrivania terminata: exit code: 0",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "linux-audio",
        description: "programmi per Linux che suonano e registrano",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::LinuxSound(linux::SOUND),
        processor: Processor::Modern,
        processors: 3,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Suono provato",
            "Microfono negato",
            "Nota suonata",
            "PulseAudio provato",
            "Tutti i programmi provati",
            "Microfono registrato",
            "Scrivania terminata: exit code: 0",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "linux-rete",
        description: "programmi per Linux che usano la rete",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::LinuxNetwork,
        processor: Processor::Modern,
        processors: 3,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Rete negata",
            "Rete esterna provata",
            "Nomi tradotti",
            "Connessioni locali provate",
            "Attese su molti file provate",
            // Lo stesso programma, con le librerie dinamiche di Ubuntu.
            "Nomi tradotti",
            "Attese su molti file provate",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "linux-segnali",
        description: "segnali tra programmi per Linux e nei loro thread",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Linux,
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Registri AVX conservati",
            "Segnali provati",
            "Registri AVX conservati",
            "Segnali provati",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "linux-shell",
        description: "shell e comandi di Ubuntu",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Linux,
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "RIGA 1",
            "RIGA 3",
            "somma 55",
            "righe 3",
            "esito 7",
            "segnale preso",
            "sottoshell 143",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "linux-terminale",
        description: "shell ed editor di Ubuntu usati da un terminale, con Ctrl+C e Ctrl+Z",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::LinuxTerminal,
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Shell interattiva provata",
            "Programmi interrotti con Ctrl+C",
            "Programmi sospesi e ripresi",
            "Programmi a tutto schermo provati",
            "Terminale chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "linux-thread",
        description: "programma per Linux con più thread",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Linux,
        processor: Processor::Modern,
        processors: 3,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Posizione dei file provata",
            "File usato da più thread provato",
            "Il disco non ferma gli altri thread",
            "Thread provati",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "arm64-linux",
        description: "ARM64: programmi per Linux, le cui chiamate sono tradotte fuori dal kernel",
        program: Program::Arm64Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Linux,
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Argomenti e variabili ricevuti",
            "Libreria standard di Linux utilizzabile",
            "Tempo e attese provati",
            "Computer descritto: 2 processori",
            "Memoria provata",
            "File provati",
            "Terminale provato",
            "Processo senza permessi provato",
            // Le righe del programma passano da un flusso: possono comparire dopo quelle del traduttore.
            "Chiamata di Linux non supportata: io_uring_setup (425)",
            "Chiamata di Linux non supportata: sconosciuta (5000)",
            "Richieste errate rifiutate",
            "Programma Linux provato",
            // Lo stesso programma, a indirizzi fissi.
            "Programma Linux provato",
            "nova-linux: programma non trovato",
            "nova-linux: non è un programma per Linux ARM64",
            "nova-linux: memoria insufficiente",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "arm64-linux-dinamico",
        description: "ARM64: programma per Linux con librerie dinamiche",
        program: Program::Arm64Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Linux,
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &["Programma Linux provato", KERNEL_FINISHED],
    },
    Scenario {
        name: "arm64-linux-pacchetti",
        description: "ARM64: applicazioni per Linux da pacchetti firmati, con i soli permessi concessi",
        program: Program::Arm64Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::LinuxApplications,
        processor: Processor::Modern,
        processors: 3,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Applicazioni per Linux riconosciute",
            "Shell avviata: primo avvio",
            "Rete negata",
            "Shell avviata: secondo avvio",
            "Nomi tradotti",
            "Attese su molti file provate",
            "Applicazione per Linux fermata",
            "Scrivania terminata: exit code: 0",
            "Nessun altro accesso",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "arm64-linux-rete",
        description: "ARM64: programmi per Linux che usano la rete",
        program: Program::Arm64Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::LinuxNetwork,
        processor: Processor::Modern,
        processors: 3,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Rete negata",
            "Rete esterna provata",
            "Nomi tradotti",
            "Connessioni locali provate",
            "Attese su molti file provate",
            // Lo stesso programma, con le librerie dinamiche di Ubuntu.
            "Nomi tradotti",
            "Attese su molti file provate",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "arm64-linux-segnali",
        description: "ARM64: segnali tra programmi per Linux e nei loro thread",
        program: Program::Arm64Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Linux,
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Registri vettoriali e ordinari conservati",
            "Segnali provati",
            "Registri vettoriali e ordinari conservati",
            "Segnali provati",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "arm64-linux-shell",
        description: "ARM64: shell e comandi di Ubuntu",
        program: Program::Arm64Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Linux,
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "RIGA 1",
            "RIGA 3",
            "somma 55",
            "righe 3",
            "esito 7",
            "segnale preso",
            "sottoshell 143",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "arm64-linux-terminale",
        description: "ARM64: shell ed editor di Ubuntu usati da un terminale, con Ctrl+C e Ctrl+Z",
        program: Program::Arm64Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::LinuxTerminal,
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Shell interattiva provata",
            "Programmi interrotti con Ctrl+C",
            "Programmi sospesi e ripresi",
            "Programmi a tutto schermo provati",
            "Terminale chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "arm64-linux-thread",
        description: "ARM64: programma per Linux con più thread",
        program: Program::Arm64Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Linux,
        processor: Processor::Modern,
        processors: 3,
        exit_code: KERNEL_SUCCESS,
        messages: &["Thread provati", KERNEL_FINISHED],
    },
    Scenario {
        name: "grafica",
        description: "interfaccia disegnata nei tre temi, identica a quella di Linux",
        program: Program::Kernel,
        optional_data: false,
        programs: true,
        devices: Devices::Graphics,
        processor: Processor::Basic,
        processors: 3,
        exit_code: KERNEL_SUCCESS,
        messages: DRAWINGS,
    },
    Scenario {
        name: "finestre",
        description: "finestre di più programmi, uno dei quali si interrompe e altri sbagliano",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Windows,
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: WINDOWS,
    },
    Scenario {
        name: "interazione",
        description: "finestre usate con mouse, sola tastiera e schermo tattile",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Interaction,
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: INTERACTION,
    },
    Scenario {
        name: "interazione-usb",
        description: "finestre usate con tastiera, mouse e cuffie USB, e una chiavetta letta e tolta",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::UsbInteraction,
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "0627:0001, tastiera",
            "Finestre pronte",
            "Suono dispositivi.usb-rimosso: Played",
            "Suono dispositivi.non-riconosciuto: Played",
            "Suono dispositivi.usb-collegato: Played",
            "Testo: chiusa",
            "Interazione provata",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "schede-a-caldo",
        description: "schede USB, audio e di rete collegate, usate e tolte a computer acceso",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::HotPlug { is_isolated: true },
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Alloggiamenti per dispositivi: 5",
            "Finestre pronte",
            "Driver audio pronto",
            "Suono rete.persa: Played",
            "Suono rete.ripristinata: Disabled",
            "Driver usb pronto",
            "Suono dispositivi.usb-collegato: Played",
            "Dispositivo tolto, driver: usb",
            "Dispositivo tolto, driver: audio",
            "Driver usb pronto",
            "Testo: chiusa",
            "Interazione provata",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "schede-non-isolate",
        description: "scheda che non si può autorizzare, senza isolamento della memoria",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::HotPlug { is_isolated: false },
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Scheda ferma: 1b36:0010, il computer non può limitarne la memoria",
            "Finestre pronte",
            "Scheda non isolata rifiutata",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "schede-ricordate",
        description: "schede autorizzate sempre, riconosciute e revocate mentre un disco è in uso",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::KnownCards,
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Scheda riconosciuta",
            "Schede presenti all'avvio riconosciute",
            "Scheda revocata",
            "Scheda autorizzata sempre",
            "Scheda riconosciuta",
            "Scheda diversa in attesa",
            "Disco chiuso in ",
            "Un disco di una scheda revocata non finisce di chiudersi",
            "Scheda fermata",
            "Chiavetta chiusa",
            "Schede ricordate provate",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "copie",
        description: "copie di sicurezza automatiche su un disco USB, riaperte su Linux",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Backups,
        // Serve il generatore di numeri casuali del processore.
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: BACKUPS,
    },
    Scenario {
        name: "motore-isolato",
        description: "motore del browser che si comporta male: resta isolato e si riavvia",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Engine { is_real: false },
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Motore isolato da file, rete e programmi",
            "Thread del motore: 95",
            "Immagine ricevuta dalla memoria condivisa",
            "Motore riavviato dopo: immagine-enorme",
            "Motore riavviato dopo: caso",
            "Motore riavviato dopo: silenzio",
            "Motore riavviato dopo: interruzione",
            "Motore riavviato dopo: memoria",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "motore",
        description: "pagine mostrate da Servo; serve prima `cargo nova engine --test`",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Engine { is_real: true },
        processor: Processor::Modern,
        processors: 4,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Motore pronto in",
            "Prima pagina mostrata, con testo, sfumature e JavaScript",
            "Clic arrivato alla pagina",
            "Testo scritto nella pagina",
            "Pagina fatta scorrere",
            "Collegamento seguito, e ritorno alla prima pagina",
            "Dimensione cambiata",
            "Pagina che non arriva abbandonata per un'altra",
            "Un file non si apre come pagina",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "riparazione-esterna",
        description: "riparazione di un disco USB danneggiato, con i dischi tolti durante il lavoro, e volume ext4 allungato",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Repairs,
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: REPAIRS,
    },
    Scenario {
        name: "vpn",
        description: "VPN con un server che tace, servizi che si interrompono e controllo di ciò che passa sul cavo",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Vpn,
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "VPN: conferme provate",
            "VPN: errori provati",
            " Mbit/s, senza ",
            "VPN senza risposta: traffico fermo",
            "VPN ripresa",
            "VPN interrotta: traffico fermo",
            " messaggi cifrati",
            "VPN parziale provata",
            "VPN con l'orologio indietro",
            "VPN ripresa con un altro servizio di rete",
            "VPN conclusa",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "wifi",
        description: "ricerca delle reti, WPA2 e WPA3 con un router Linux, password conservate, reti nascoste, passaggio al cavo e ritorno dopo un'interruzione",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Wifi,
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Isolamento dei dispositivi: attivo",
            "Wi-Fi: reti trovate",
            "Wi-Fi: scelte sbagliate rifiutate",
            "Wi-Fi: collegato, connessione aperta",
            " Mbit/s in emulazione",
            "Wi-Fi: rete ritrovata dopo un'interruzione",
            "Wi-Fi: dal cavo alla rete, senza scollegarsi",
            "Wi-Fi: rete lasciata",
            "Wi-Fi: WPA3, falsa chiusura ignorata",
            "Wi-Fi: WPA3, falsa chiusura ignorata",
            "Wi-Fi: rete nascosta",
            "Wi-Fi: password conservate",
            "Wi-Fi: rete conservata, collegamento automatico",
            "Wi-Fi: rete nascosta ritrovata",
            "Wi-Fi: prove concluse",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "componenti",
        description: "componenti in una finestra, con mouse, sola tastiera e tocco, anche dopo un guasto",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Components,
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Componenti pronti",
            "Servizio grafico interrotto",
            "Servizio grafico pronto",
            "Componenti chiusi con 27 voci",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "preferenze",
        description: "aspetto scelto dall'utente in ogni finestra, dopo guasti, riavvii e cambi di utente",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Preferences,
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Aspetto iniziale",
            "Aspetto leggibile",
            "Cambiamenti rifiutati",
            "Servizio delle preferenze interrotto dalla prova",
            "Servizio interrotto",
            "Aspetto automatico provato",
            "Aspetto scuro",
            "Anna ha i valori iniziali",
            "Salvataggi continui",
            "Salvataggio interrotto: ",
            "Dopo il riavvio mario ritrova il suo aspetto",
            "L'ospite ha i valori iniziali",
            "Ospite provato",
            "Preferenze provate",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "scrivania",
        description: "barra, dock e menu usati da tre utenti, e una scrivania che si interrompe e riparte",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Desktop),
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Scrivania di mario",
            "Superficie fissa rifiutata a un'applicazione",
            "guasto numero 1 chiesto dalla prova",
            "riparte tra 250 ms",
            "guasto numero 5 chiesto dalla prova",
            "riparte tra 4000 ms",
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 0",
            "Scrivania di luca",
            "Scrivania terminata: exit code: 0",
            "Scrivania provata",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "launcher",
        description: "launcher, ricerca e applicazioni preferite, che restano dopo un riavvio, poi spegnimento",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Launcher),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: LAUNCHER,
    },
    Scenario {
        name: "ricerca",
        description: "applicazioni, impostazioni e comandi trovati sopra a ogni finestra, poi spegnimento",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Finder),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 0",
            "Scrivania di luca",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "ricerca-documenti",
        description: "documenti cercati per nome e aperti in RustyFiles o in RustyPhotos, con i tre temi, il tocco e il testo grande",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Documents),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 0",
            "Scrivania di luca",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "impostazioni",
        description: "impostazioni vere con mouse e tastiera, scelte che valgono subito e restano sul disco",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Settings),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: SETTINGS,
    },
    Scenario {
        name: "impostazioni-rete",
        description: "indirizzi, rete privata e applicazioni bloccate, che solo un amministratore cambia",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Network),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: NETWORK_SETTINGS,
    },
    Scenario {
        name: "impostazioni-vpn",
        description: "VPN aggiunta da un file, collegata, spenta dai controlli rapidi ed eliminata",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Vpn),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "impostazioni-wifi",
        description: "rete Wi-Fi scelta con la sua password, lasciata e ritrovata dai controlli rapidi",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Wifi),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "impostazioni-applicazioni",
        description: "applicazioni installate da un file nelle impostazioni, aggiornate e rimosse",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Packages),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "intelligenza",
        description: "domande a un modello linguistico isolato, ciò che può leggere e ricordare, e la memoria che torna libera",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Intelligence),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Modello linguistico: file, rete e altri programmi negati",
            "Intelligenza artificiale: domande ricordate cancellate",
            "Modello linguistico terminato: memoria restituita",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "assistente",
        description: "comandi e domande in italiano, e le scelte sull'intelligenza artificiale che valgono in ogni finestra",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Assistant),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Modello linguistico: file, rete e altri programmi negati",
            "Modello linguistico terminato: memoria restituita",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "riordino",
        description: "una cartella riordinata da NOVA Assistant e RustyFiles: elenco esatto, conferma, annullamento e registro",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Tidy),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "impostazioni-aggiornamenti",
        description: "una nuova versione installata da un file scelto nelle impostazioni, e provata dopo il riavvio",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Updates),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Versione del sistema: 1.0.0",
            "Scrivania di mario",
            "Riavvio del computer",
            "Versione del sistema: 1.1.0, in prova",
            "Versione confermata",
            "Scrivania di mario",
            "Scrivania di anna",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "impostazioni-ricerca",
        description: "ricerca giornaliera scelta al primo accesso, e una nuova versione annunciata, scaricata e provata",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Search),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Versione del sistema: 1.0.0",
            "Scrivania di mario",
            "Ricerca di nuove versioni: Found",
            "Riavvio del computer",
            "Versione del sistema: 1.1.0, in prova",
            "Versione confermata",
            "Scrivania di mario",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "impostazioni-schede",
        description: "schede collegate a computer acceso, autorizzate, ricordate e revocate dalle impostazioni",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Cards),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Driver rete pronto",
            "Driver disco pronto",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "impostazioni-copie",
        description: "disco delle copie scelto nelle impostazioni, chiave di recupero e documenti ripristinati",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Copies),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Copia di sicurezza eseguita",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "impostazioni-suoni",
        description: "suoni di sistema scelti e ascoltati nelle impostazioni, con mouse, tastiera e tocco",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Sounds),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 0",
            "Scrivania di luca",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "scelta-file",
        description: "un file scelto nella finestra di sistema sostituisce un suono, senza che le impostazioni leggano i documenti",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::FileChoice),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "suoni-spenti",
        description: "riavvio e spegnimento senza attese, con i suoni spenti e con il computer in silenzio",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Quiet),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Suono alimentazione.avvio: Disabled",
            "Scrivania di mario",
            "Scrivania terminata: exit code: 10",
            "Nessun suono da attendere: è spento o non si può sentire",
            "Sistema chiuso",
            "Riavvio del computer",
            "Suono alimentazione.avvio: Disabled",
            "Scrivania di mario",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Nessun suono da attendere: è spento o non si può sentire",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "suoni-scrivania",
        description: "suoni di finestre, menu, volume, notifiche, copie e Cestino, durante l'uso della scrivania",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Heard),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Applicazione 2 interrotta",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "rustyfiles",
        description: "file veri: schede, copia da una chiavetta, ricerca, annullamento e Cestino",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Files),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: FILES,
    },
    Scenario {
        name: "monitor",
        description: "processore e memoria di ogni applicazione, una delle quali viene fermata",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Monitor),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "consigli",
        description: "RustyMonitor nota un'applicazione che lavora senza sosta, e l'utente la ferma",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Advice),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "rustyphotos",
        description: "immagini aperte da RustyFiles e dal launcher, ingrandite, spostate e girate",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Photos),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "rustysecurity",
        description: "protezioni del computer e registro delle operazioni, che si apre solo a un amministratore",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Security),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            // Senza il programma di scelta nessuno legge le variabili del firmware.
            "Secure Boot: sconosciuto",
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "rustysecurity-protetto",
        description: "con Secure Boot attivo RustySecurity dice che l'avvio è protetto",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Protected),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Secure Boot: attivo",
            "Versione del sistema: 1.0.0",
            "Scrivania di mario",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "rustystore",
        description: "un archivio aggiunto con indirizzo e chiave, un'applicazione installata e una aggiornata",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Store),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: STORE,
    },
    Scenario {
        name: "rustyvault",
        description: "password conservate in un archivio cifrato, riaperto e controllato anche su Linux",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Vault),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "rustyvault-copia",
        description: "archivio di password ripreso da una copia, dopo il rifiuto di una alterata e di una password sbagliata",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::VaultCopy),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "rustydisks",
        description: "un disco USB danneggiato, controllato e riparato con il mouse e poi con tastiera e lettore dello schermo, e il volume di un altro allungato",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Repairs),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Voce: «Esito del controllo di «FOTO», finestra di dialogo",
            "Voce: ««perso 1.txt», 1 di 2, finestra di dialogo",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "schermata",
        description: "immagini dello schermo con il tasto Stamp, confrontate con ciò che si vedeva",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Shot),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "memoria-piena",
        description: "applicazioni aperte finché la memoria sta per finire: liberano ciò che possono preparare di nuovo",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::FullMemory),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Memoria della sessione: scarsa",
            // Se le applicazioni non ne liberassero, l'ultima finestra non si aprirebbe. Lo fanno prima, all'arrivo di
            // questo livello, oppure quando si apre: dipende da quanto occupa il sistema.
            "Memoria della sessione: quasi piena",
            "Memoria della sessione: normale",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "browser",
        description: "NOVA Browser con Servo: pagine, moduli, siti esclusi, dita e ingrandimento; serve prima `cargo nova engine --test`",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Browser),
        processor: Processor::Modern,
        processors: 4,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Motore pronto in",
            "Prima pagina in",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Motore pronto in",
            "Prima pagina in",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "browser-siti",
        description: "NOVA Browser con siti cifrati simulati: accesso, certificati sbagliati, siti che si spiano, rete staccata; serve prima `cargo nova engine --test`",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::BrowserSites),
        processor: Processor::Modern,
        processors: 4,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Motore pronto in",
            "Motore riservato a un sito",
            "Prima pagina in",
            "Motore riservato a un sito",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Motore pronto in",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "browser-password",
        description: "Una password di RustyVault in una pagina di NOVA Browser: solo quella del suo sito, scelta dall'utente; serve prima `cargo nova engine --test`",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::BrowserPasswords),
        processor: Processor::Modern,
        processors: 4,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Motore pronto in",
            "Prima pagina in",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "browser-veri",
        description: "NOVA Browser con siti di altri, su Internet e con i loro certificati, visti come su Linux; serve prima `cargo nova engine --test`",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::BrowserReal),
        processor: Processor::Modern,
        processors: 4,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Motore pronto in",
            "Motore riservato a un sito",
            "Prima pagina in",
            "Motore riservato a un sito",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "browser-video",
        description: "NOVA Browser con un video: parte dopo un clic, e il suono esce intero dalla scheda audio; serve prima `cargo nova engine --test`",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::BrowserVideo),
        processor: Processor::Modern,
        processors: 4,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Motore pronto in",
            "Prima pagina in",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "browser-guasti",
        description: "NOVA Browser con un motore che si interrompe, si blocca o usa troppa memoria: un altro riparte",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::BrowserFaults),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Motore isolato rifiutato a un'applicazione",
            "Motore pronto in",
            "motore perso",
            "motore perso",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "motore perso",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "browser-cronologia",
        description: "NOVA Browser ricorda le pagine visitate, cifrate: si cercano, restano dopo la chiusura e si eliminano",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::BrowserHistory),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Motore pronto in",
            "Motore pronto in",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Motore pronto in",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "browser-nome-nascosto",
        description: "NOVA Browser nasconde il nome dei siti che lo permettono: sul cavo si legge solo quello di chi li ospita",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::BrowserHidden),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Motore pronto in",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Motore pronto in",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "browser-memoria",
        description: "NOVA Browser su un computer senza memoria per il motore: non si apre, e le altre applicazioni restano",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::BrowserMemory),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "wordcraft",
        description: "WordCraft, il programma ufficiale per Linux: si apre, scrive e si chiude; serve prima `cargo nova craft wordcraft --test`",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Craft(crafts::WORDCRAFT)),
        processor: Processor::Modern,
        processors: 4,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "gridcraft",
        description: "GridCraft, il programma ufficiale per Linux: un foglio con un calcolo, salvato e riletto; serve prima `cargo nova craft gridcraft --test`",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Craft(crafts::GRIDCRAFT)),
        processor: Processor::Modern,
        processors: 4,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "deckcraft",
        description: "DeckCraft, il programma ufficiale per Linux: una presentazione, salvata e riletta; serve prima `cargo nova craft deckcraft --test`",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Craft(crafts::DECKCRAFT)),
        processor: Processor::Modern,
        processors: 4,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "pdfcraft",
        description: "PDFCraft, il programma ufficiale per Linux: un PDF aperto; serve prima `cargo nova craft pdfcraft --test`",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Craft(crafts::PDFCRAFT)),
        processor: Processor::Modern,
        processors: 4,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    opened_craft(4),
    opened_craft(5),
    opened_craft(6),
    opened_craft(7),
    opened_craft(8),
    opened_craft(9),
    opened_craft(10),
    opened_craft(11),
    opened_craft(12),
    opened_craft(13),
    opened_craft(14),
    opened_craft(15),
    opened_craft(16),
    opened_craft(17),
    Scenario {
        name: "notepadrr",
        description: "NotepadRR, il programma ufficiale per Linux: un testo salvato con la finestra di sistema; serve prima `cargo nova craft notepadrr --test`",
        ..opened_craft(crafts::NOTEPADRR)
    },
    Scenario {
        name: "rscode",
        description: "RSCode, il programma ufficiale per Linux: apre una cartella, modifica un file e lo salva; serve prima `cargo nova craft rscode --test`",
        ..opened_craft(crafts::RSCODE)
    },
    Scenario {
        name: "codium",
        description: "VSCodium, il programma ufficiale per Linux: apre una cartella, modifica un file, lo salva e avvia una shell nel terminale interno; serve prima `cargo nova craft codium --test`",
        messages: &[
            "Scrivania di mario",
            // I processi che mostrano l'editor hanno la protezione accesa.
            "Processo chiuso nel recinto",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
        ..opened_craft(crafts::VSCODIUM)
    },
    Scenario {
        name: "codium-git",
        description: "VSCodium in italiano: registra una modifica con Git e installa un'estensione da un file; serve prima `cargo nova craft codium --test`",
        devices: Devices::Desktop(Script::CodeWork),
        ..opened_craft(crafts::VSCODIUM)
    },
    Scenario {
        name: "brave",
        description: "Brave, il programma ufficiale per Linux: la sua pagina sulla protezione, un sito e uno scaricamento; serve prima `cargo nova craft brave --test`",
        messages: &[
            "Scrivania di mario",
            // I processi che mostrano le pagine hanno la protezione accesa.
            "Processo chiuso nel recinto",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
        processor: Processor::WithoutAvx2,
        ..opened_craft(crafts::BRAVE)
    },
    Scenario {
        name: "claude-code",
        description: "Claude Code, il programma ufficiale: la prima schermata in RustyTerminal; serve prima `cargo nova claude-code`",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::ClaudeCode),
        processor: Processor::Modern,
        processors: 4,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "linux-finestre",
        description: "un programma per Linux con una finestra propria: testo, trascinamento, puntatore, tocco, menu e dimensioni",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::LinuxWindows),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Finestra chiusa",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "trascinamento",
        description: "un testo e un documento trascinati tra un programma per Linux e RustyFiles: annullati, rifiutati e ricevuti",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Exchange),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Documento ricevuto: file:///documenti/lettera.txt",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "shell-dal-vivo",
        description: "shell di NOVA OS in RustyTerminal: correzione, cronologia, tastiera ai programmi, Ctrl+C, permessi, applicazioni",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Shell),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: LIVE_SHELL,
    },
    Scenario {
        name: "scritture-scrivania",
        description: "nomi e testi cinesi, giapponesi e coreani nel Launcher, nel terminale e in un titolo",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Writings),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "appunti-condivisi",
        description: "copia e incolla tra NOVA OS e il computer che lo ospita, simulato, anche se smette di rispondere",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::SharedClipboard),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Appunti condivisi con il computer che ospita NOVA OS",
            "Scrivania di mario",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "cronologia-appunti",
        description: "testi copiati dall'accesso, scelti da un elenco e incollati di nuovo; un altro utente non li trova",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::ClipboardHistory),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania di anna",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "terminale",
        description: "bash di Ubuntu in RustyTerminal: colori, copia e incolla, Ctrl+C, chiusura",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Terminal),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "terminale-strumenti",
        description: "git e Python di Ubuntu in RustyTerminal, con più memoria e la rete solo se concessa",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Tools),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "primo-avvio",
        description: "permessi chiesti al primo avvio di un'applicazione, concessi, rimandati e negati",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Permissions),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "notifiche",
        description: "notifiche con il permesso, avviso di un'interruzione, Non disturbare e applicazioni silenziate",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Notifications),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Applicazione 1 interrotta",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "controlli",
        description: "controlli rapidi: cavo di rete scollegato, volume del computer, Non disturbare",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Controls),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: CONTROLS,
    },
    Scenario {
        name: "gesti",
        description: "gesti scelti da ogni utente, provati sullo schermo tattile e ripristinati da tastiera",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Gestures),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "scorciatoie",
        description: "scorciatoie da tastiera cambiate e tolte da ogni utente nelle Impostazioni",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Shortcuts),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "fuso-orario",
        description: "orologio e aspetto automatico secondo il fuso orario di ogni utente",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Zone),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "ora-di-rete",
        description: "data e ora da un server scelto dall'amministratore, con risposte false, assurde e assenti",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::NetworkTime),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "nomi-cifrati",
        description: "nomi tradotti da un server cifrato, e mai in chiaro se non è quello scelto",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Names),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: ENCRYPTED_NAMES,
    },
    Scenario {
        name: "ingrandimento",
        description: "tutto più grande sullo schermo, a scelta di ogni utente",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Zoom),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "disposizione",
        description: "dock spostato, ridimensionato e riordinato in Edit Mode, con mouse, tocco e tastiera",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Layout),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "anteprime",
        description: "anteprime delle finestre accanto al dock, con il mouse",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Previews),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "dock",
        description: "dock in tre parti: tutte le applicazioni, finestre ridotte a icona e Cestino, con mouse, tocco e tastiera",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Dock),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "schermo-intero",
        description: "una finestra a schermo intero: barra e dock spariscono e tornano dal bordo, con mouse, dito e tastiera",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::FullScreen),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Scrivania di mario",
            "Scrivania terminata: exit code: 0",
            "Scrivania di anna",
            "Scrivania terminata: exit code: 11",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "desktop",
        description: "desktop virtuali aperti, chiusi e raggiunti, con finestre spostate dall'uno all'altro, panoramica, finestre affiancate e ridotte a icona",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::VirtualDesktops),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: DESKTOP,
    },
    Scenario {
        name: "accesso",
        description: "primo utente, blocco dello schermo, guasti a schermo bloccato, altri utenti e ospite",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Login),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: LOGIN,
    },
    Scenario {
        name: "lettore",
        description: "scrivania con la sola tastiera e il lettore dello schermo, testo al 200% e contrasto aumentato",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Reader),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Lettore dello schermo pronto",
            "Voce: «Applicazioni, menu. Cerca, campo di testo",
            "Voce: «Riduci a icona, pulsante",
            "Voce: «Schermo bloccato",
            "campo protetto",
            "Voce: «un carattere»",
            "Lettore dello schermo interrotto",
            "Lettore dello schermo pronto",
            "Voce: «Spegni",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "voce",
        description: "voce italiana del lettore dello schermo, ascoltata da una scheda audio",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Voice),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Lettore dello schermo pronto",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "voce-naturale",
        description: "voce naturale del lettore dello schermo, ascoltata da una scheda audio",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::NaturalVoice),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            // Su un computer veloce arriva prima di «Lettore dello schermo pronto».
            "Voce naturale pronta",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "voce-riserva",
        description: "eSpeak NG quando la voce naturale non arriva in tempo",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::SlowVoice),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            // Su un computer veloce arriva prima di «Lettore dello schermo pronto».
            "Voce naturale pronta",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "inattivita",
        description: "blocco dello schermo dopo un minuto senza usare il computer",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Idle),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Schermata di accesso pronta",
            "Scrivania di mario",
            "Schermata di accesso pronta",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "sospensione-scrivania",
        description: "computer sospeso dalla scrivania: al risveglio lo schermo è bloccato e tutto funziona",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Suspension(Interface::Virtio)),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Schermata di accesso pronta",
            "Scrivania di mario",
            "Computer risvegliato",
            "Schermata di accesso pronta",
            "Computer risvegliato",
            "Schermata di accesso pronta",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "sospensione-nvme",
        description: "come sospensione-scrivania, con il sistema su un disco NVMe",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Suspension(Interface::Nvme)),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Schermata di accesso pronta",
            "Scrivania di mario",
            "Computer risvegliato",
            "Schermata di accesso pronta",
            "Computer risvegliato",
            "Schermata di accesso pronta",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "sospensione-sata",
        description: "come sospensione-scrivania, con il sistema su un disco SATA",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Desktop(Script::Suspension(Interface::Sata)),
        processor: Processor::Modern,
        processors: 2,
        // QEMU finisce solo se la macchina si spegne davvero.
        exit_code: 0,
        messages: &[
            "Schermata di accesso pronta",
            "Scrivania di mario",
            "Computer risvegliato",
            "Schermata di accesso pronta",
            "Computer risvegliato",
            "Schermata di accesso pronta",
            "Sistema chiuso",
            "Spegnimento del computer",
        ],
    },
    Scenario {
        name: "tempi-finestre",
        description: "tempi delle finestre in Full HD e in 4K, significativi solo con --kvm",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Timing,
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Finestra da misurare pronta",
            "Schermo 1: 1920x1080",
            "Finestra spostata: ",
            "Finestra ridisegnata: ",
            "Schermo 1: 3840x2160",
            "Finestra spostata: ",
            "Finestra ridisegnata: ",
            "Tempi misurati",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "riservatezza",
        description: "permessi per appunti e schermo, e finestre che tornano dopo un guasto",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Sharing { screens: 1 },
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Scrivania pronta",
            "Appunti e cattura negati",
            "Permessi concessi",
            "Appunti letti",
            "Schermo letto: 1280x800",
            "Driver degli schermi perso",
            "Servizio grafico interrotto",
            "Servizio grafico pronto",
            "Schermo letto di nuovo",
            "Dispositivo di input perso",
            "Lettore: scritto a",
            "Lettore finito",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "due-schermi",
        description: "finestre su due schermi con ingrandimenti diversi, uno dei quali viene scollegato",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Sharing { screens: 2 },
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Schermo 1: 1280x800 a 75 Hz, ingrandimento 100%",
            "Schermo 2: 1600x1000 a 75 Hz, ingrandimento 150%",
            "Schermo 2 non usato: troppo grande per la memoria",
            "Schermo 2: 1024x768 a 75 Hz, ingrandimento 150%",
            "Schermo 2: 3840x2160",
            "Schermo 1: 3840x2160",
            "Schermi in uso: 2",
            "Lettore finito",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "schermo-riserva",
        description: "scheda grafica guasta, sostituita dallo schermo preparato dal firmware",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Sharing { screens: 3 },
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "driver proprio",
            "Driver abbandonato: schermo",
            "Driver dello schermo: schermo-avvio",
            "Schermo 1: 1280x800",
            "Lettore finito",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "finestre-firmware",
        description: "finestre e puntatore sullo schermo preparato dal firmware",
        program: Program::Kernel,
        optional_data: false,
        programs: false,
        devices: Devices::Sharing { screens: 0 },
        processor: Processor::Modern,
        processors: 2,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            "Scrivania pronta",
            "Schermo letto: 1280x800",
            "Lettore finito",
            "Sistema chiuso",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "uefi",
        description: "programma UEFI di prova, senza kernel",
        program: Program::Uefi,
        optional_data: false,
        programs: false,
        devices: Devices::None,
        processor: Processor::Basic,
        processors: 1,
        // Il programma spegne la macchina tramite il firmware.
        exit_code: 0,
        messages: &[
            concat!("NOVA OS ", env!("CARGO_PKG_VERSION")),
            "NOVA OS: prova di avvio completata",
        ],
    },
    arm64(
        "arm64-avvio",
        "ARM64: il kernel parte con la sola seriale e arriva al primo thread",
        KERNEL_SUCCESS,
        &[
            KERNEL_STARTED,
            "Processore: ARM, Cortex-A76",
            "Framebuffer: assente",
            "ACPI: revisione 2",
            "Moduli: 0",
            MEMORY_READY,
            "dati non eseguibili, PXN attivo, PAN attivo",
            "Interrupt attivi",
            KERNEL_FINISHED,
        ],
    ),
    Scenario {
        optional_data: true,
        ..arm64(
            "arm64-dati",
            "ARM64: il kernel riceve anche un modulo e uno schermo, su cui mostra il logo",
            KERNEL_SUCCESS,
            &[
                KERNEL_STARTED,
                // L'inizio del numero di secondi impostato da `arm64.rs`.
                "Data di avvio: 18935534",
                "Framebuffer: ",
                "Modulo: prova, 27 byte",
                "Moduli: 1",
                "Schermata di avvio mostrata",
                "Data provata",
                "Schermata di avvio verificata",
                KERNEL_FINISHED,
            ],
        )
    },
    arm64(
        "arm64-memoria",
        "ARM64: assegnazione e restituzione di pagine e heap",
        KERNEL_SUCCESS,
        &[
            KERNEL_STARTED,
            MEMORY_READY,
            "Pagine fisiche provate",
            "Pagine virtuali provate",
            "Heap provato",
            KERNEL_FINISHED,
        ],
    ),
    arm64(
        "arm64-tempo",
        "ARM64: orologio, timer e lavoro rinviato",
        KERNEL_SUCCESS,
        &[
            "Interrupt attivi",
            "Orologio provato",
            "Timer provati",
            "Attesa degli interrupt provata",
            KERNEL_FINISHED,
        ],
    ),
    Scenario {
        processors: 2,
        ..arm64(
            "arm64-thread",
            "ARM64: thread, attese e suddivisione del tempo",
            KERNEL_SUCCESS,
            &[
                "Thread provati: 2000",
                "Attese provate",
                "Suddivisione del tempo provata",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        processors: 4,
        ..arm64(
            "arm64-processori",
            "ARM64: quattro processori usano insieme la memoria",
            KERNEL_SUCCESS,
            &[
                "Processori: 4, in uso 4",
                "Processori provati: 4",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        processor: Processor::Modern,
        processors: 4,
        ..arm64(
            "arm64-virtualizzazione",
            "ARM64: come arm64-processori, con le estensioni di virtualizzazione",
            KERNEL_SUCCESS,
            &[
                KERNEL_STARTED,
                "Processori: 4, in uso 4",
                "Processori provati: 4",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        processors: 4,
        ..arm64(
            "arm64-spegnimento-diretto",
            "ARM64: il kernel spegne il computer attraverso il firmware",
            0,
            &["Processori: 4, in uso 4", "Spegnimento del computer"],
        )
    },
    arm64(
        "arm64-interruzione",
        "ARM64: il kernel riprende dopo un'eccezione",
        KERNEL_SUCCESS,
        &[KERNEL_STARTED, "Eccezione: ", "(BRK)", KERNEL_FINISHED],
    ),
    arm64(
        "arm64-panic",
        "ARM64: panic del kernel",
        KERNEL_FAILURE,
        &[
            KERNEL_STARTED,
            "[PANIC]",
            "kernel/nova-kernel/src/tests.rs",
            "panic richiesto dalla prova",
        ],
    ),
    arm64(
        "arm64-istruzione",
        "ARM64: istruzione non valida",
        KERNEL_FAILURE,
        &[
            KERNEL_STARTED,
            "[PANIC]",
            "istruzione non valida",
            "file del kernel",
        ],
    ),
    arm64(
        "arm64-pagina",
        "ARM64: lettura di memoria non mappata",
        KERNEL_FAILURE,
        &[
            KERNEL_STARTED,
            "[PANIC]",
            "lettura all'indirizzo 0x1000, pagina assente",
            "file del kernel",
        ],
    ),
    arm64(
        "arm64-scrittura",
        "ARM64: scrittura nel codice del kernel",
        KERNEL_FAILURE,
        &[
            KERNEL_STARTED,
            "[PANIC]",
            "scrittura all'indirizzo 0xffffffff",
            "accesso vietato",
            "file del kernel",
        ],
    ),
    arm64(
        "arm64-esecuzione",
        "ARM64: esecuzione di dati",
        KERNEL_FAILURE,
        &[
            KERNEL_STARTED,
            "[PANIC]",
            "esecuzione all'indirizzo 0xffffffff",
            "accesso vietato",
        ],
    ),
    arm64(
        "arm64-stack",
        "ARM64: stack del kernel esaurito",
        KERNEL_FAILURE,
        &[
            KERNEL_STARTED,
            "[PANIC]",
            "stack del kernel esaurito",
            "pagina assente",
            "file del kernel",
        ],
    ),
    arm64(
        "arm64-liberata",
        "ARM64: lettura di una pagina restituita",
        KERNEL_FAILURE,
        &["[PANIC]", "lettura all'indirizzo", "pagina assente"],
    ),
    arm64(
        "arm64-guardia",
        "ARM64: scrittura prima di un'area di pagine",
        KERNEL_FAILURE,
        &["[PANIC]", "scrittura all'indirizzo", "pagina assente"],
    ),
    arm64(
        "arm64-mappa-codice",
        "ARM64: scrittura nel codice del kernel dalla mappa diretta",
        KERNEL_FAILURE,
        &["[PANIC]", "scrittura all'indirizzo", "accesso vietato"],
    ),
    arm64(
        "arm64-mappa-dati",
        "ARM64: esecuzione dalla mappa diretta",
        KERNEL_FAILURE,
        &["[PANIC]", "esecuzione all'indirizzo", "accesso vietato"],
    ),
    arm64(
        "arm64-utente",
        "ARM64: il kernel legge una pagina dei programmi",
        KERNEL_FAILURE,
        &["[PANIC]", "lettura all'indirizzo", "accesso vietato"],
    ),
    arm64(
        "arm64-utente-codice",
        "ARM64: il kernel esegue una pagina dei programmi",
        KERNEL_FAILURE,
        &["[PANIC]", "esecuzione all'indirizzo", "accesso vietato"],
    ),
    Scenario {
        programs: true,
        processors: 4,
        ..arm64(
            "arm64-processo",
            "ARM64: programmi con memoria propria, avviati e fermati",
            KERNEL_SUCCESS,
            &[
                "Esecuzione speculativa: tabelle separate non necessarie, salti protetti dal \
                 processore, cronologia cancellata",
                "Programma avviato",
                "Processi provati: 200",
                "Fine forzata provata",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        programs: true,
        processors: 2,
        ..arm64(
            "arm64-isolamento",
            "ARM64: programmi ostili fermati senza danni al resto",
            KERNEL_SUCCESS,
            &[
                "PXN attivo, PAN attivo",
                "Chiamate provate",
                "Registri vettoriali provati",
                "Isolamento provato",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        programs: true,
        processor: Processor::ExposedArm,
        processors: 4,
        ..arm64(
            "arm64-difese",
            "ARM64: difese dall'esecuzione speculativa con un processore esposto",
            KERNEL_SUCCESS,
            &[
                "Esecuzione speculativa: tabelle separate attive, salti NON PROTETTI, cronologia NON \
                 PROTETTA",
                "Pagine del kernel nei programmi: ",
                "Registri dei programmi cancellati",
                "Isolamento provato",
                "Difese provate",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        programs: true,
        processor: Processor::ExposedArm,
        processors: 4,
        ..arm64(
            "arm64-difese-thread",
            "ARM64: come arm64-difese, con più thread nello stesso programma",
            KERNEL_SUCCESS,
            &[
                "Fine di programmi con più thread provata",
                "Difese provate",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        programs: true,
        processor: Processor::Old,
        processors: 4,
        ..arm64(
            "arm64-messaggi",
            "ARM64: handle, eventi e messaggi tra programmi, con un processore meno recente",
            KERNEL_SUCCESS,
            &[
                "Processore: ARM, Cortex-A72",
                "PXN attivo, PAN assente",
                "Esecuzione speculativa: tabelle separate non necessarie, salti NON PROTETTI, \
                 cronologia cancellata",
                "Handle e canali provati",
                "Richieste provate: 1200",
                "Servizi interrotti provati",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        programs: true,
        processor: Processor::Modern,
        processors: 4,
        ..arm64(
            "arm64-thread-programmi",
            "ARM64: più thread nello stesso programma, con le estensioni di virtualizzazione",
            KERNEL_SUCCESS,
            &[
                "Thread coordinati",
                "Thread di un programma provati",
                "Fine di programmi con più thread provata",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        programs: true,
        processors: 4,
        ..arm64(
            "arm64-condivisa",
            "ARM64: memoria condivisa tra programmi",
            KERNEL_SUCCESS,
            &[
                "Memoria condivisa provata",
                "Immagine 4K condivisa",
                "Usi vietati provati",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        programs: true,
        processors: 2,
        ..arm64(
            "arm64-quote",
            "ARM64: limiti di thread e di tempo di programmi che ne avviano altri",
            KERNEL_SUCCESS,
            &[
                "Limite di tempo provato",
                "Tempo diviso tra i gruppi",
                "Limite di thread provato",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        programs: true,
        devices: Devices::Direct,
        processors: 2,
        ..arm64(
            "arm64-dispositivi",
            "ARM64: registri, interrupt e memoria di un dispositivo usati da un programma",
            KERNEL_SUCCESS,
            &[
                "Interrupt dei dispositivi: controller a ",
                "Isolamento dei dispositivi: assente",
                "Uso di un dispositivo provato",
                "Dispositivo abbandonato e ripreso",
                "non ripristinabile",
                "Dispositivo senza ripristino provato",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        programs: true,
        devices: Devices::Isolated,
        processors: 2,
        ..arm64(
            "arm64-iommu",
            "ARM64: dispositivi limitati alla memoria e agli interrupt del loro driver",
            KERNEL_SUCCESS,
            &[
                "Isolamento dei dispositivi: attivo, Arm",
                "Accesso alla memoria rifiutato",
                "Memoria condivisa con un dispositivo provata",
                "Memoria altrui protetta",
                "Dispositivo provato",
                "Uso di un dispositivo provato",
                "Dispositivo abbandonato e ripreso",
                "isolato, affidato al prossimo driver",
                "Dispositivo senza ripristino provato",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        programs: true,
        devices: Devices::Isolated,
        processors: 4,
        ..arm64(
            "arm64-driver",
            "ARM64: driver scelti, controllati e riavviati dal gestore dei dispositivi",
            KERNEL_SUCCESS,
            &[
                "Isolamento dei dispositivi: attivo, Arm",
                "Driver vero provato",
                "Driver interrotti e bloccati provati",
                "Driver abbandonati provati",
                "Gestore dei dispositivi provato",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        programs: true,
        devices: Devices::Disks(Interface::Virtio),
        processors: 2,
        ..arm64(
            "arm64-disco",
            "ARM64: settori letti, scritti e conservati da un disco virtuale",
            KERNEL_SUCCESS,
            &[
                "Letture e scritture provate",
                "Errori del disco provati",
                "Memoria dei client provata",
                "Parti del disco provate",
                "Disco lento atteso",
                "Contenuto conservato",
                "Disco in sola lettura provato",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        programs: true,
        devices: Devices::Disks(Interface::Nvme),
        processors: 2,
        ..arm64(
            "arm64-disco-nvme",
            "ARM64: le stesse prove con un disco NVMe",
            KERNEL_SUCCESS,
            &[
                "Letture e scritture provate",
                "Errori del disco provati",
                "Memoria dei client provata",
                "Parti del disco provate",
                "Disco lento atteso",
                "Contenuto conservato",
                "Disco in sola lettura provato",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        programs: true,
        devices: Devices::Network,
        processors: 2,
        ..arm64(
            "arm64-rete",
            "ARM64: pacchetti scambiati con un router simulato, tramite una scheda virtuale",
            KERNEL_SUCCESS,
            &[
                "Pacchetti scambiati",
                "Pacchetti in eccesso provati",
                "Porte sostituite",
                "Client difettosi provati",
                "Indirizzo ricevuto dalla rete",
                "Connessione TCP provata",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        programs: true,
        devices: Devices::Sound,
        processors: 2,
        ..arm64(
            "arm64-audio",
            "ARM64: suono riprodotto e registrato per intero, tramite due schede virtuali",
            KERNEL_SUCCESS,
            &[
                "Suono riprodotto",
                "Porte sostituite",
                "Client difettosi provati",
                "Driver sostituito durante il suono",
                "Suoni uniti",
                "Volumi provati",
                "Suoni abbassati per la voce",
                "Permessi e limiti dell'audio provati",
                "Servizio audio sostituito",
                "Registrazione provata",
                "Registrazione ripresa",
                "Microfono provato",
                "Cambio di scheda provato",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        programs: true,
        devices: Devices::HdaSound,
        processors: 2,
        ..arm64(
            "arm64-audio-hda",
            "ARM64: le stesse prove di audio con due schede Intel HDA",
            KERNEL_SUCCESS,
            &[
                "Isolamento dei dispositivi: attivo, Arm",
                "Suono riprodotto",
                "Porte sostituite",
                "Client difettosi provati",
                "Driver sostituito durante il suono",
                "Suoni uniti",
                "Volumi provati",
                "Suoni abbassati per la voce",
                "Permessi e limiti dell'audio provati",
                "Servizio audio sostituito",
                "Registrazione provata",
                "Registrazione ripresa",
                "Microfono provato",
                "Cambio di scheda provato",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        programs: true,
        devices: Devices::Screens,
        processors: 2,
        ..arm64(
            "arm64-schermo",
            "ARM64: immagini e puntatore su due schermi virtuali, riletti punto per punto",
            KERNEL_SUCCESS,
            &[
                "Prima immagine mostrata",
                "Immagine 4K mostrata",
                "Zona aggiornata",
                "Puntatore mostrato",
                "Secondo schermo mostrato",
                "Schermi lasciati",
                "Driver dello schermo sostituito",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        programs: true,
        devices: Devices::Inputs,
        processors: 2,
        ..arm64(
            "arm64-input",
            "ARM64: tastiera, mouse, tavoletta e schermo tattile virtuali",
            KERNEL_SUCCESS,
            &[
                "Tasti ricevuti: 105",
                "Istanti provati",
                "Perdita segnalata",
                "Tastiera provata",
                "Mouse provato",
                "Tavoletta provata",
                "Schermo tattile provato",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        programs: true,
        devices: Devices::Usb,
        processors: 2,
        ..arm64(
            "arm64-usb",
            "ARM64: tastiera e mouse USB, collegati e tolti a macchina accesa",
            KERNEL_SUCCESS,
            &[
                "Tastiera USB provata",
                "Mouse USB provato",
                "Mouse USB tolto",
                "Tavoletta USB provata",
                "Tastiera provata dietro un concentratore",
                "Mouse provato dietro due concentratori",
                "Concentratore tolto con il mouse",
                "Tastiera USB ricollegata",
                "Driver USB sostituito",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        programs: true,
        devices: Devices::Volume,
        processors: 2,
        ..arm64(
            "arm64-file",
            "ARM64: file e cartelle di una partizione, con permessi per ogni programma",
            KERNEL_SUCCESS,
            &[
                "File e cartelle provati",
                "Permessi per cartella provati",
                "Interruzione del servizio provata",
                "Assenza del disco provata",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        programs: true,
        devices: Devices::Volumes(Interface::Virtio),
        processors: 2,
        ..arm64(
            "arm64-volumi",
            "ARM64: partizioni di un disco aperte, chiuse, perse e ritrovate",
            KERNEL_SUCCESS,
            &[
                "Volumi trovati",
                "Volumi aperti con permessi",
                "Chiusura di un volume provata",
                "Disco perso e ritrovato",
                "Volume protetto provato",
                "Servizio dei file ripreso",
                "Servizi interrotti provati",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        programs: true,
        devices: Devices::Programs,
        processors: 2,
        ..arm64(
            "arm64-std",
            "ARM64: programmi con la libreria standard di Rust",
            KERNEL_SUCCESS,
            STANDARD_LIBRARY,
        )
    },
    Scenario {
        programs: true,
        devices: Devices::Shell,
        processors: 2,
        ..arm64(
            "arm64-shell",
            "ARM64: script di shell con gli stessi risultati di bash",
            KERNEL_SUCCESS,
            SHELL,
        )
    },
    Scenario {
        programs: true,
        devices: Devices::Graphics,
        processors: 3,
        ..arm64(
            "arm64-grafica",
            "ARM64: interfaccia disegnata nei tre temi, identica a quella di Linux",
            KERNEL_SUCCESS,
            DRAWINGS,
        )
    },
    Scenario {
        programs: false,
        devices: Devices::System,
        processors: 4,
        ..arm64(
            "arm64-sistema",
            "ARM64: sistema completo, avviato dal disco, che riparte dopo un'interruzione",
            KERNEL_SUCCESS,
            SYSTEM,
        )
    },
    Scenario {
        programs: false,
        devices: Devices::Identity,
        processors: 2,
        ..arm64(
            "arm64-identita",
            "ARM64: accessi, sessioni e amministrazione degli utenti",
            KERNEL_SUCCESS,
            IDENTITY,
        )
    },
    Scenario {
        programs: false,
        devices: Devices::Permissions,
        processors: 2,
        ..arm64(
            "arm64-permessi",
            "ARM64: applicazioni isolate, con i soli permessi scelti dall'utente",
            KERNEL_SUCCESS,
            PERMISSIONS,
        )
    },
    Scenario {
        programs: false,
        devices: Devices::Packages,
        processors: 2,
        ..arm64(
            "arm64-pacchetti",
            "ARM64: applicazioni installate, aggiornate e rimosse da pacchetti firmati",
            KERNEL_SUCCESS,
            PACKAGES,
        )
    },
    Scenario {
        devices: Devices::Installed(Interface::Virtio),
        processors: 2,
        ..arm64(
            "arm64-installazione",
            "ARM64: il sistema parte da un disco su cui è stato installato accanto a un altro",
            KERNEL_SUCCESS,
            INSTALLED,
        )
    },
    Scenario {
        devices: Devices::Installed(Interface::Nvme),
        processors: 2,
        ..arm64(
            "arm64-installazione-nvme",
            "ARM64: il sistema installato parte da un disco NVMe",
            KERNEL_SUCCESS,
            INSTALLED,
        )
    },
    Scenario {
        devices: Devices::Installed(Interface::Usb),
        processors: 2,
        ..arm64(
            "arm64-sistema-usb",
            "ARM64: il sistema parte da una chiavetta e riprende se viene tolta e ricollegata",
            KERNEL_SUCCESS,
            USB_SYSTEM,
        )
    },
    Scenario {
        devices: Devices::Installed(Interface::Virtio),
        processors: 2,
        ..arm64(
            "arm64-spegnimento",
            "ARM64: alla chiusura del sistema il computer si spegne, dopo aver salvato i dati",
            0,
            SHUTDOWN,
        )
    },
    Scenario {
        devices: Devices::Repaired,
        processors: 2,
        ..arm64(
            "arm64-riparazione",
            "ARM64: il sistema riparte da un disco danneggiato e poi riparato",
            KERNEL_SUCCESS,
            INSTALLED,
        )
    },
    Scenario {
        devices: Devices::Blank(Medium::Disk),
        processors: 2,
        ..arm64(
            "arm64-supporto",
            "ARM64: il supporto installa il sistema su un disco vuoto, da cui il computer riparte",
            KERNEL_SUCCESS,
            MEDIUM,
        )
    },
    Scenario {
        devices: Devices::Blank(Medium::Window),
        processors: 2,
        ..arm64(
            "arm64-installazione-guidata",
            "ARM64: installazione dal supporto con mouse e tastiera, su un disco che contiene altro",
            KERNEL_SUCCESS,
            GUIDED_SETUP,
        )
    },
    Scenario {
        devices: Devices::Damaged(Medium::Disk),
        processors: 2,
        ..arm64(
            "arm64-recupero",
            "ARM64: il supporto ripara un disco che non si avvia più, da cui il computer riparte",
            KERNEL_SUCCESS,
            RESCUE,
        )
    },
    Scenario {
        devices: Devices::Slots(Second::Works),
        processors: 2,
        ..arm64(
            "arm64-versione-nuova",
            "ARM64: una nuova versione del sistema supera la prova e resta in uso",
            KERNEL_SUCCESS,
            VERSIONS,
        )
    },
    Scenario {
        devices: Devices::Slots(Second::Signed),
        processors: 2,
        ..arm64(
            "arm64-avvio-protetto",
            "ARM64: con Secure Boot partono solo programma di scelta, caricatore, configurazione, kernel e moduli firmati",
            KERNEL_SUCCESS,
            SIGNED_VERSION,
        )
    },
    Scenario {
        devices: Devices::Slots(Second::Broken),
        processors: 2,
        ..arm64(
            "arm64-versione-errata",
            "ARM64: una nuova versione che non si avvia lascia il posto a quella precedente",
            KERNEL_SUCCESS,
            BROKEN_VERSION,
        )
    },
    Scenario {
        devices: Devices::Slots(Second::Failed),
        processors: 2,
        ..arm64(
            "arm64-versione-fallita",
            "ARM64: un aggiornamento fallito e già segnalato non si segnala di nuovo",
            KERNEL_SUCCESS,
            FAILED_VERSION,
        )
    },
    Scenario {
        devices: Devices::Slots(Second::Downloaded),
        processors: 2,
        ..arm64(
            "arm64-aggiornamento",
            "ARM64: un amministratore installa una nuova versione firmata del sistema",
            KERNEL_SUCCESS,
            UPDATE,
        )
    },
    Scenario {
        devices: Devices::Slots(Second::Published),
        processors: 2,
        ..arm64(
            "arm64-aggiornamento-rete",
            "ARM64: una nuova versione del sistema viene trovata, scaricata, installata e provata",
            KERNEL_SUCCESS,
            ONLINE_UPDATE,
        )
    },
    Scenario {
        devices: Devices::Kit,
        processors: 2,
        ..arm64(
            "arm64-kit",
            "ARM64: applicazioni create e compilate con il kit, installate e usate",
            KERNEL_SUCCESS,
            ARM64_KIT,
        )
    },
    Scenario {
        devices: Devices::Repository,
        processors: 2,
        ..arm64(
            "arm64-archivio",
            "ARM64: applicazioni e aggiornamenti scaricati da un archivio firmato",
            KERNEL_SUCCESS,
            REPOSITORY,
        )
    },
    Scenario {
        programs: false,
        devices: Devices::Windows,
        processors: 2,
        ..arm64(
            "arm64-finestre",
            "ARM64: finestre di più programmi, uno dei quali si interrompe",
            KERNEL_SUCCESS,
            WINDOWS,
        )
    },
    Scenario {
        programs: false,
        devices: Devices::Interaction,
        processors: 2,
        ..arm64(
            "arm64-interazione",
            "ARM64: finestre usate con mouse, tastiera e schermo tattile",
            KERNEL_SUCCESS,
            INTERACTION,
        )
    },
    Scenario {
        programs: false,
        devices: Devices::Backups,
        processors: 2,
        ..arm64(
            "arm64-copie",
            "ARM64: copie di sicurezza automatiche su un disco USB, riaperte su Linux",
            KERNEL_SUCCESS,
            BACKUPS,
        )
    },
    Scenario {
        programs: false,
        devices: Devices::Repairs,
        processors: 2,
        ..arm64(
            "arm64-riparazione-esterna",
            "ARM64: riparazione di un disco USB danneggiato",
            KERNEL_SUCCESS,
            REPAIRS,
        )
    },
    Scenario {
        programs: false,
        devices: Devices::Desktop(Script::VirtualDesktops),
        processors: 2,
        ..arm64(
            "arm64-desktop",
            "ARM64: desktop virtuali, finestre affiancate e ridotte a icona",
            0,
            DESKTOP,
        )
    },
    Scenario {
        devices: Devices::Desktop(Script::Launcher),
        processors: 2,
        ..arm64("arm64-launcher", "ARM64: launcher e ricerca", 0, LAUNCHER)
    },
    Scenario {
        devices: Devices::Desktop(Script::Settings),
        processors: 2,
        ..arm64("arm64-impostazioni", "ARM64: impostazioni", 0, SETTINGS)
    },
    Scenario {
        devices: Devices::Desktop(Script::Network),
        processors: 2,
        ..arm64(
            "arm64-impostazioni-rete",
            "ARM64: rete configurata dalle impostazioni",
            0,
            NETWORK_SETTINGS,
        )
    },
    Scenario {
        devices: Devices::Desktop(Script::Files),
        processors: 2,
        ..arm64(
            "arm64-rustyfiles",
            "ARM64: file e cartelle in una finestra",
            0,
            FILES,
        )
    },
    Scenario {
        devices: Devices::Desktop(Script::Store),
        processors: 2,
        ..arm64(
            "arm64-rustystore",
            "ARM64: applicazioni installate da un archivio in rete",
            0,
            STORE,
        )
    },
    Scenario {
        devices: Devices::Desktop(Script::Shell),
        processors: 2,
        ..arm64(
            "arm64-shell-dal-vivo",
            "ARM64: terminale e shell usati da due utenti",
            0,
            LIVE_SHELL,
        )
    },
    Scenario {
        devices: Devices::Desktop(Script::Controls),
        processors: 2,
        ..arm64(
            "arm64-controlli",
            "ARM64: controlli rapidi, con rete e audio",
            0,
            CONTROLS,
        )
    },
    Scenario {
        devices: Devices::Desktop(Script::Login),
        processors: 2,
        ..arm64("arm64-accesso", "ARM64: schermata di accesso", 0, LOGIN)
    },
    Scenario {
        devices: Devices::Desktop(Script::Names),
        processors: 2,
        ..arm64(
            "arm64-nomi-cifrati",
            "ARM64: nomi dei siti chiesti a un server con una connessione cifrata",
            0,
            ENCRYPTED_NAMES,
        )
    },
    Scenario {
        programs: true,
        devices: Devices::RealNetwork("e1000e"),
        processors: 2,
        ..arm64(
            "arm64-rete-intel",
            "ARM64: come rete, con una scheda Intel 82574L simulata",
            KERNEL_SUCCESS,
            &[
                "Pacchetti scambiati",
                "Pacchetti in eccesso provati",
                "Porte sostituite",
                "Client difettosi provati",
                "Indirizzo ricevuto dalla rete",
                "Connessione TCP provata",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        programs: true,
        devices: Devices::UsbDisks,
        processors: 2,
        ..arm64(
            "arm64-chiavetta",
            "ARM64: chiavette USB collegate e tolte a macchina accesa, con errori e rallentamenti",
            KERNEL_SUCCESS,
            &[
                "disco pronto, 8 MiB",
                "Chiavetta letta e scritta",
                "Errori della chiavetta provati",
                "Tastiera provata con la chiavetta ferma",
                "Chiavetta tolta",
                ".1: 46f4:0001, disco",
                "disco pronto, 8 MiB, in sola lettura",
                "Seconda chiavetta provata",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        programs: true,
        devices: Devices::ExternalDisks,
        processors: 2,
        ..arm64(
            "arm64-dischi-esterni",
            "ARM64: file di chiavette preparate da altri sistemi, letti, modificati e preparati da capo",
            KERNEL_SUCCESS,
            &[
                "Disco esterno letto",
                "Scritture e richieste errate rifiutate",
                "Disco esterno tolto",
                "Disco esterno 0 non leggibile: Table",
                "Disco exFAT letto",
                "Disco NTFS letto",
                "Dischi FAT ed exFAT modificati",
                "Disco tolto durante una scrittura",
                "Disco illeggibile preparato",
                "Disco diviso",
                "Altri dischi esterni provati",
                "Driver dei dischi esterni chiuso",
                KERNEL_FINISHED,
            ],
        )
    },
    Scenario {
        programs: true,
        processors: 4,
        ..arm64(
            "arm64-servizi",
            "ARM64: servizi avviati, collegati e riavviati dal loro gestore",
            KERNEL_SUCCESS,
            &[
                "Avvio da un programma provato",
                "Servizi collegati e riavviati",
                "Servizi difettosi abbandonati",
                "Gestore dei servizi provato",
                KERNEL_FINISHED,
            ],
        )
    },
];

pub(crate) fn find(name: &str) -> Option<&'static Scenario> {
    ALL.iter().find(|scenario| scenario.name == name)
}

/// Esegue gli scenari in parallelo. Un fallimento non ferma gli altri.
///
/// I processori virtuali in uso non superano quelli reali: altrimenti chi attende un altro
/// processore virtuale resta fermo a lungo e le prove possono superare il tempo massimo.
pub(crate) fn run_all(options: &VmOptions, loader: image::Loader) -> Result<(), Error> {
    let has_arm64 = arm64::is_available();
    let mut programs = vec![Program::Kernel, Program::Uefi];
    if has_arm64 {
        programs.push(Program::Arm64Kernel);
    }
    let builder = image::Builder::prepare(&programs, loader)?;
    // Compilati prima, per non togliere processori alle macchine virtuali.
    std_library::programs(Architecture::X86_64)?;
    linux::programs(Architecture::X86_64)?;
    let has_arm64_linux = has_arm64 && linux::has_arm64_linker();
    if has_arm64_linux {
        linux::programs(Architecture::Arm64)?;
    }
    natural_voice::build()?;
    std_library::model_runner()?;
    volume::reference_program(&["build"])?;
    volume::reference_windows("schermate", &["build"])?;
    volume::reference_windows("interazione", &["build"])?;
    volume::reference_windows("riservatezza", &["build"])?;
    volume::reference_writings(&["build"])?;
    let run = |scenario: &Scenario| -> Result<String, Error> {
        vm::boot(options, scenario, &builder.create(scenario)?)
    };

    let processors = thread::available_parallelism().map_or(1, NonZero::get);
    let free = Mutex::new(processors);
    let released = Condvar::new();
    let failed = Mutex::new(Vec::new());
    thread::scope(|scope| {
        for scenario in ALL {
            let needs_servo = matches!(
                scenario.devices,
                Devices::Engine { is_real: true }
                    | Devices::Desktop(
                        Script::Browser
                            | Script::BrowserSites
                            | Script::BrowserPasswords
                            | Script::BrowserReal
                            | Script::BrowserVideo
                    )
            );
            if scenario.devices == Devices::Desktop(Script::BrowserReal) {
                // Dipende da siti che possono cambiare o non rispondere: si esegue solo per nome.
                println!("Scenario {}: tralasciato, usa Internet.", scenario.name);
                continue;
            }
            if needs_servo && engine::folder().is_err() {
                // Compilare Servo richiede fino a un'ora: si fa solo a richiesta.
                println!(
                    "Scenario {}: tralasciato, manca `cargo nova engine --test`.",
                    scenario.name
                );
                continue;
            }
            let craft = match scenario.devices {
                Devices::Desktop(Script::Craft(index)) => Some(index),
                Devices::Desktop(Script::CodeWork) => Some(crafts::VSCODIUM),
                _ => None,
            };
            if let Some(index) = craft {
                let craft = &crafts::CRAFTS[index];
                if craft.folder().is_err() {
                    println!(
                        "Scenario {}: tralasciato, manca `cargo nova craft {} --test`.",
                        scenario.name, craft.name
                    );
                    continue;
                }
            }
            let needs_claude = matches!(scenario.devices, Devices::Desktop(Script::ClaudeCode));
            if needs_claude && claude_code::folder().is_err() {
                println!(
                    "Scenario {}: tralasciato, manca `cargo nova claude-code`.",
                    scenario.name
                );
                continue;
            }
            if scenario.program == Program::Arm64Kernel && !has_arm64 {
                println!(
                    "Scenario {}: tralasciato, manca il pacchetto qemu-system-arm.",
                    scenario.name
                );
                continue;
            }
            let needs_linker = scenario.program == Program::Arm64Kernel
                && matches!(
                    scenario.devices,
                    Devices::Linux | Devices::LinuxNetwork | Devices::LinuxTerminal
                );
            if needs_linker && !has_arm64_linux {
                println!(
                    "Scenario {}: tralasciato, manca il pacchetto gcc-aarch64-linux-gnu.",
                    scenario.name
                );
                continue;
            }
            let is_natural = scenario.devices == Devices::Desktop(Script::NaturalVoice);
            if is_natural && !options.kvm {
                // In emulazione dura un quarto d'ora.
                println!("Scenario {}: tralasciato, richiede --kvm.", scenario.name);
                continue;
            }
            // Uno scenario più grande della macchina reale si esegue da solo.
            let needed = (scenario.processors as usize).min(processors);
            let mut available = free.lock().unwrap_or_else(PoisonError::into_inner);
            while *available < needed {
                available = released
                    .wait(available)
                    .unwrap_or_else(PoisonError::into_inner);
            }
            *available -= needed;
            drop(available);
            let (run, free, released, failed) = (&run, &free, &released, &failed);
            scope.spawn(move || {
                match run(scenario) {
                    Ok(message) => println!("{message}"),
                    Err(error) => {
                        eprintln!("Scenario {}: {error}", scenario.name);
                        failed
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .push(scenario.name);
                    }
                }
                *free.lock().unwrap_or_else(PoisonError::into_inner) += needed;
                released.notify_one();
            });
        }
    });

    let failed = failed.into_inner().unwrap_or_else(PoisonError::into_inner);
    if !failed.is_empty() {
        return Err(format!("scenari non riusciti: {}", failed.join(", ")).into());
    }
    println!("Tutti i {} scenari sono riusciti.", ALL.len());
    Ok(())
}
