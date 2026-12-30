# 0323 — Programmi che collaborano: messaggi con file, memoria e attese in comune

- **Stato:** Da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Il Señor ha approvato la tappa, per RSCode e VSCodium; le scelte tecniche sono dell'autore
- **Riferimenti:** decisioni [0016](0016-memoria-condivisa.md), [0068](0068-processi-dei-programmi-linux.md), [0071](0071-copia-dei-processi-linux.md) e [0128](0128-memoria-al-primo-uso.md)

## Contesto

RSCode e VSCodium dividono il lavoro tra più processi: uno per la finestra, altri per il contenuto, la rete e la scheda grafica. Su Linux si scambiano messaggi che portano con sé file aperti, usano la stessa memoria e si attendono a vicenda in quella memoria. Nel traduttore una coppia di prese era un flusso senza confini e senza file, e la memoria di `memfd_create` valeva per un solo processo.

I canali di NOVA OS non bastano: trasportano al massimo 4 handle e 1024 byte, e non si possono duplicare. La memoria condivisa ha una dimensione fissa e occupa subito tutte le pagine.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Messaggi | Un oggetto nuovo del kernel, la **coda di pacchetti**: byte con i loro confini, una nota di chi traduce e fino a 128 handle | I capi si duplicano, come quelli di un flusso, quindi restano in uso dopo `fork` e si possono inviare |
| Memoria | Un secondo oggetto, le **pagine da condividere**: ognuna si occupa al primo uso, e ogni processo sceglie dove metterle | I programmi riservano molto più di quanto usano, e vogliono indirizzi scelti da loro |
| Attese | `WaitAddress` e `WakeAddress` nella memoria comune valgono per tutti i processi che la usano | Il kernel riconosce la pagina e non l'indirizzo, che in ogni processo è diverso |
| Chi può comunicare | Solo chi ha ricevuto un handle: da chi lo ha avviato, o in un messaggio | Non esistono nomi da indovinare. Un'applicazione non vede mai quelli di un'altra |
| Dove si traduce | Nel processo del programma, come prima | Il kernel continua a non conoscere Linux |
| Conto della memoria | Pacchetti e pagine contano a chi li invia o le crea | Nessuno può riempire la memoria di un altro |

## Una coda non finisce dentro sé stessa

Un capo che riceve, inviato nella propria coda, la terrebbe in vita per sempre. Il kernel accetta un capo che riceve solo se i suoi pacchetti non ne contengono altri, e se quello della coda di destinazione non è a sua volta in viaggio. Negli altri casi risponde `Busy`: il traduttore attende due millisecondi e riprova.

## File allegati

Flussi, coppie di prese e memoria passano da un processo all'altro e restano gli stessi. Un file di una cartella si riapre, quindi la posizione non è più in comune; lo stesso vale per il numero di `eventfd`. Prese di rete, finestre, `epoll` e suono non si possono inviare: l'errore è `EOPNOTSUPP`.

## Indirizzi

L'area per i programmi di altri sistemi passa da 64 GiB a 1 TiB: VSCodium ne prenota più di 64. Le ultime 128 GiB sono del traduttore, che vi tiene i file in memoria per leggerli e scriverli con le chiamate di sistema. Costano solo indirizzi.

## Alternative

- **Un servizio che fa da tramite.** Ogni messaggio passerebbe da un processo in più, che vedrebbe i dati di tutti.
- **Più handle nei canali.** Un canale ha un solo capo per parte e regole pensate per i servizi: cambiarle avrebbe toccato tutto il sistema.
- **Allargare la memoria condivisa che c'è.** I driver contano su pagine contigue e presenti da subito.

## Limiti

- Una coda contiene al massimo 256 KiB e 512 pacchetti; un pacchetto 128 KiB.
- Nella memoria in comune ogni risveglio può essere di troppo, e lo spostamento di chi attende li risveglia tutti: chi attende controlla di nuovo, come chiede Linux.
- La copia di un processo vede ancora la memoria comune, ma per ingrandire una parte che c'era già deve richiederla dal file.
- Accorciare un file in memoria lo azzera, quindi occupa per un momento le pagine tolte.
- Nessun programma può ancora offrire una presa con un nome agli altri processi della stessa applicazione.

## Verifica

Nel kernel, in QEMU: scenario `messaggi` per le code, `servizi` per la memoria, `chiamate` con argomenti a caso. Con programmi per Linux: lo scenario `linux` esegue le prove di `compat/nova-linux-test/src/shared.rs`, le stesse che riescono su Linux.
