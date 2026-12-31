# Intelligenza artificiale locale

Un modello linguistico che risponde sul computer, senza rete. È facoltativa: resta spenta finché l'utente non la accende, e NOVA OS funziona allo stesso modo anche senza. I motivi delle scelte sono nelle decisioni [0342](../decisions/0342-ai-locale.md), [0380](../decisions/0380-permessi-e-contesto-dell-ai.md) e [0383](../decisions/0383-ai-per-le-applicazioni.md).

![Impostazioni di NOVA OS, pagina Intelligenza artificiale: alla domanda sulla capitale della Francia il modello risponde Parigi](../design/prototipo/nova-os-intelligenza.jpg)

*Schermata reale in QEMU, senza rete. Risponde Qwen3 1.7B, un modello vero usato per lo sviluppo.*

## Uso

1. Un amministratore installa un modello, da un file o da RustyStore: [installare applicazioni](../apps/impostazioni.md#installare-applicazioni).
2. In Impostazioni, Intelligenza artificiale, si sceglie il modello e si accende l'interruttore.
3. Si scrive una domanda e si preme Chiedi. La prima volta il modello si prepara per qualche secondo.

Le domande si fanno anche da [NOVA Assistant](../apps/nova-assistant.md), che esegue comandi scritti. Ogni utente sceglie per sé. Per togliere un modello: Applicazioni e permessi, Rimuovi.

## Che cosa può fare il modello

| | |
|---|---|
| Aprire i file dell'utente | No |
| Rete | No |
| Avviare programmi | No |
| Kernel e impostazioni | No |
| Conservare domande e risposte | No |

Riceve soltanto la domanda e il testo che il servizio aggiunge, se l'utente lo permette.

Il programma che lo esegue rinuncia a ogni permesso prima della prima risposta, poi controlla di non averne più. Se il controllo fallisce, non risponde.

## Che cosa può leggere

Nelle Impostazioni, sotto la domanda, si permette una fonte alla volta: per un'ora, per un giorno o finché non si toglie. All'inizio sono tutte vietate, e togliere un permesso ferma anche la risposta che ne usa i dati.

| Fonte | Che cosa arriva al modello |
|---|---|
| Stato del computer | Uso di processori e memoria, applicazioni aperte e quanto consumano |
| Documenti | I nomi, e l'inizio di quello nominato nella domanda, se è testo semplice |
| Domande precedenti | Le ultime tre, con le risposte |

Sotto ogni risposta la pagina dice che cosa è stato letto. Cestino, file nascosti, dati delle applicazioni e password di RustyVault sono sempre esclusi.

Con il permesso «Domande precedenti» il computer ne ricorda venti. Si vedono in fondo alla pagina, anche ad AI spenta, e si cancellano una alla volta o tutte insieme.

![Impostazioni di NOVA OS, pagina Intelligenza artificiale: i permessi per documenti e domande precedenti sono accesi, finché non si tolgono](../design/prototipo/nova-os-intelligenza-permessi.jpg)

*Schermata reale in QEMU, con il modello minuscolo delle prove.*

## Dalle applicazioni

Un'applicazione può fare domande al modello, se l'utente le concede il permesso `intelligenza`. Il modello riceve solo il testo dell'applicazione: né documenti, né stato del computer, né domande precedenti, anche se sono permessi all'utente. La domanda non si ricorda. Per scriverne una: [kit per le applicazioni](../development/kit-applicazioni.md), modello `domanda`.

## Memoria

Qwen3 1.7B occupa 2,3 GB mentre risponde, e fino a 2,5 con una domanda molto lunga. Il modello è in memoria solo mentre serve: dalla prima domanda fino a due minuti dopo l'ultima, allo spegnimento o alla chiusura dell'ultima finestra che lo usa. Se la memoria libera non basta, la pagina lo dice e il modello non parte.

## Provare un modello vero

```bash
cargo nova model
cargo nova desktop
```

Il primo comando scarica Qwen3 1.7B da Hugging Face, 1,1 GB, ne controlla l'impronta e crea `target/nova/modelli/qwen3.nova`. Il secondo lo offre in RustyStore, nell'archivio «Questo computer». Serve un processore con AVX2.

## Parti

| Cartella | Contenuto |
|---|---|
| `intelligence/nova-intelligence` | Servizio: accensione, scelta, domande, permessi e dati letti |
| `intelligence/nova-model-runner` | Programma isolato che esegue il modello, con un workspace proprio |
| `intelligence/nova-intelligence-protocol` | Messaggi tra finestre, servizio e programma |

## Limiti

- Una domanda alla volta, tra tutte le finestre.
- Di un documento si legge l'inizio, 1400 byte. Documenti PDF e immagini no.
- Solo modelli Qwen3 in formato GGUF.
- Lo scenario automatico usa un modello minuscolo. Quello vero ha risposto in QEMU in una prova a mano, e la velocità è misurata solo su Linux.
- Il modello definitivo non è ancora scelto.
