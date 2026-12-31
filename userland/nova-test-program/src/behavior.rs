//! Comportamenti del programma di prova. Il kernel include questo stesso file e ne sceglie uno
//! all'avvio.

macro_rules! behaviors {
    ($($(#[$text:meta])* $name:ident,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u64)]
        pub(crate) enum Behavior {
            $($(#[$text])* $name,)*
        }

        impl Behavior {
            /// Serve solo al programma.
            #[allow(dead_code)]
            pub(crate) const ALL: &[Self] = &[$(Self::$name,)*];
        }
    };
}

behaviors! {
    /// Usa ogni chiamata nel modo previsto, poi esce con il codice ricevuto.
    Normal,
    /// Controlla che il kernel conservi i registri e non vi lasci dati propri.
    Registers,
    /// Passa argomenti errati a ogni chiamata.
    BadArguments,
    /// Chiede memoria fino al limite.
    MemoryLimit,
    /// Chiama il kernel dopo avere alterato i flag del processore.
    ChangeFlags,
    /// Scrive in una pagina propria, poi attende per sempre.
    Wait,
    /// Non cede mai il processore.
    Spin,
    /// Chiama il kernel senza pausa.
    CallForever,
    ReadAddress,
    WriteAddress,
    ExecuteAddress,
    WriteCode,
    WriteConstant,
    ExecuteStack,
    ExecuteMapped,
    ReadUnmapped,
    OverflowStack,
    Halt,
    DisableInterrupts,
    ReadPort,
    ReadControlRegister,
    ReadModelRegister,
    /// Usa l'istruzione alternativa per le chiamate, che il kernel non abilita.
    FastCall,
    /// Simula l'interrupt del timer.
    RaiseTimer,
    /// Simula un doppio errore.
    RaiseDoubleFault,
    Breakpoint,
    SingleStep,
    LeaveUserMemory,
    /// Provoca un errore di calcolo dopo aver chiesto che venga segnalato.
    CalculationError,
    /// Usa un registro di AVX-512, che il kernel non salva.
    ExtendedRegisters,
    /// Usa un registro di AVX.
    WideRegisters,
    /// Riempie i registri vettoriali di valori che dipendono dall'argomento, e controlla di ritrovarli.
    KeepVectors,
    Panic,
    /// Usa handle ed eventi, anche chiusi, revocati o inventati.
    Handles,
    /// Scambia messaggi tra due capi di un canale nello stesso processo, anche errati.
    Channels,
    /// Scambia byte in un flusso, anche con richieste errate.
    Pipes,
    /// Scambia pacchetti e handle in una coda, anche con richieste errate.
    Queues,
    /// Si chiude in un recinto e tenta di uscirne.
    Confined,
    /// Crea oggetti e canali annidati fino al limite, poi esce senza chiuderli.
    LeaveObjects,
    /// Risponde a ogni messaggio finché il canale resta aperto.
    Serve,
    /// Invia richieste e controlla le risposte.
    Request,
    /// Invia richieste a un servizio che non legge mai.
    RequestUnanswered,
    /// Attende una risposta da un servizio che termina.
    RequestAbandoned,
    /// Crea memoria condivisa e la scambia con [`Self::UseShared`], anche con richieste errate.
    ShareMemory,
    UseShared,
    /// Passa a [`Self::ReceiveImage`] un'immagine 4K in memoria condivisa.
    ShareImage,
    ReceiveImage,
    /// Usa memoria condivisa in un modo vietato, scelto dall'argomento.
    MisuseShared,
    /// Avvia, controlla e ferma altri programmi, anche con richieste errate.
    StartPrograms,
    /// Usa il gestore dei servizi con servizi validi e difettosi.
    ManageServices,
    /// Servizio avviato dal gestore, con il ruolo indicato.
    ManagedService,
    /// Usa un dispositivo, anche con richieste errate. Un argomento diverso da zero indica che il kernel non ha potuto
    /// ripristinarlo.
    UseDevice,
    /// Lascia un dispositivo con richieste in corso. Con un argomento diverso da zero attende di
    /// essere fermato.
    AbandonDevice,
    ReachInterruptTable,
    /// Chiede al dispositivo di scrivere all'indirizzo fisico indicato, di altri.
    ReachOtherMemory,
    /// Tenta di usare un dispositivo che il kernel non ha potuto ripristinare.
    FindLostDevice,
    /// Fa usare memoria condivisa a un dispositivo.
    AttachMemory,
    /// Usa il gestore dei dispositivi con driver validi e difettosi.
    ManageDrivers,
    /// Usa due dischi, il secondo in sola lettura, tramite il gestore dei dispositivi.
    UseDisks,
    /// Usa i due dischi di un controller SATA tramite il gestore dei dispositivi.
    UseSataDisks,
    /// Usa una scheda di rete tramite il gestore dei dispositivi.
    UseNetwork,
    /// Usa due schede audio tramite il gestore dei dispositivi.
    UseSound,
    /// Usa cuffie USB collegate e tolte da tools/nova-dev, anche insieme a una scheda audio del computer.
    UseUsbSound,
    /// Usa gli schermi di una scheda grafica tramite il gestore dei dispositivi.
    UseScreens,
    /// Riceve gli eventi di quattro dispositivi di input, azionati da tools/nova-dev.
    UseInputs,
    /// Usa la tastiera e il mouse PS/2, azionati da tools/nova-dev.
    UsePs2,
    /// Usa tastiere e mouse USB, collegati e tolti mentre il driver lavora.
    UseUsb,
    /// Usa le chiavette USB collegate da tools/nova-dev.
    UseUsbDisks,
    /// Legge i file di dischi esterni, collegati e tolti da tools/nova-dev.
    UseExternalDisks,
    /// Usa lo schermo lasciato dal firmware, controllato dal kernel.
    UseFirmwareScreen,
    /// Usa file e cartelle di un disco tramite il servizio dei file.
    UseFiles,
    /// Usa le partizioni di un disco tramite il gestore dei volumi.
    UseVolumes,
    /// Apre un volume cifrato da Linux tramite il gestore dei volumi, e lo blocca.
    UseEncryptedVolume,
    /// Servizio dei file che si interrompe al primo client.
    FaultyStorage,
    /// Avvia programmi letti da un disco, scritti con la libreria standard di Rust.
    UsePrograms,
    /// Esegue gli script della shell di NOVA OS.
    UseShell,
    /// Disegna l'interfaccia con un programma letto da un disco.
    DrawInterface,
    /// Esegue programmi per Linux letti da un disco.
    RunLinux,
    /// Come sopra, con più thread.
    RunLinuxThreads,
    /// Come sopra, con librerie dinamiche.
    RunLinuxDynamic,
    /// Una shell per Linux.
    RunLinuxShell,
    /// Programmi per Linux interattivi, in un terminale.
    RunLinuxTerminal,
    /// Segnali tra programmi per Linux e nei loro thread.
    RunLinuxSignals,
    /// Programmi per Linux che usano la rete.
    RunLinuxNetwork,
    /// Coordina molti thread dello stesso processo, anche con richieste errate.
    UseThreads,
    /// Termina nel modo indicato mentre altri thread lavorano e attendono.
    EndWithThreads,
    /// Usa almeno i byte di stack indicati.
    UseStack,
    /// Tiene sempre attivi i thread indicati.
    SpinThreads,
    /// Avvia i programmi indicati, che lavorano sempre come un suo thread, finché riceve un messaggio.
    SpinWithPrograms,
    /// Avvia sé stesso con un argomento minore di uno. Con zero avvia di continuo programmi, altrimenti finisce subito.
    Descend,
    /// Avvia thread e programmi finché il kernel lo consente: l'argomento è il limite atteso.
    Multiply,
    /// Chiama il kernel con numeri e argomenti scelti a caso. L'argomento comprende il seme.
    RandomCalls,
    /// Chiama il kernel senza pausa, con l'argomento in quasi tutti i registri.
    HoldRegisters,
    /// Misura il tempo di una chiamata.
    MeasureCalls,
    /// Misura il tempo di una richiesta a un altro programma, con la risposta.
    MeasureMessages,
    /// Chiede priorità che chi lo ha avviato non gli ha concesso. Riceve un programma da avviare.
    AskPriority,
    /// Driver con il difetto indicato.
    FaultyDriver,
    /// Sceglie dove mettere la propria memoria e gestisce le istruzioni `syscall`. Con un argomento diverso
    /// da zero ne fa un uso vietato.
    PlaceMemory,
}
