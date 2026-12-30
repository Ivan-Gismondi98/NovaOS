# Intelligenza artificiale locale

Un modello linguistico che risponde sul computer, senza rete. È facoltativa: resta spenta finché l'utente non la accende, e NOVA OS funziona allo stesso modo anche senza. I motivi delle scelte sono nella [decisione 0342](../decisions/0342-ai-locale.md).

![Impostazioni di NOVA OS, pagina Intelligenza artificiale: alla domanda sulla capitale della Francia il modello risponde Parigi](../design/prototipo/nova-os-intelligenza.jpg)

*Schermata reale in QEMU, senza rete. Risponde Qwen3 1.7B, un modello vero usato per lo sviluppo.*

## Uso

1. Un amministratore installa un modello, da un file o da RustyStore: [installare applicazioni](../apps/impostazioni.md#installare-applicazioni).
2. In Impostazioni, Intelligenza artificiale, si sceglie il modello e si accende l'interruttore.
3. Si scrive una domanda e si preme Chiedi. La prima volta il modello si prepara per qualche secondo.

Ogni utente sceglie per sé. Per togliere un modello: Applicazioni e permessi, Rimuovi.

## Che cosa può fare il modello

| | |
|---|---|
| File dell'utente | No |
| Rete | No |
| Avviare programmi | No |
| Kernel e impostazioni | No |
| Conservare domande e risposte | No |

Il programma che lo esegue rinuncia a ogni permesso prima della prima risposta, poi controlla di non averne più. Se il controllo fallisce, non risponde.

## Memoria

Qwen3 1.7B occupa 2,5 GB mentre risponde, e fino a 3,1 con una domanda molto lunga. Il modello è in memoria solo mentre serve: dalla prima domanda fino a due minuti dopo l'ultima, allo spegnimento o alla chiusura delle Impostazioni. Se la memoria libera non basta, la pagina lo dice e il modello non parte.

## Provare un modello vero

```bash
cargo nova model
cargo nova desktop
```

Il primo comando scarica Qwen3 1.7B da Hugging Face, 1,1 GB, ne controlla l'impronta e crea `target/nova/modelli/qwen3.nova`. Il secondo lo offre in RustyStore, nell'archivio «Questo computer». Serve un processore con AVX2.

## Parti

| Cartella | Contenuto |
|---|---|
| `intelligence/nova-intelligence` | Servizio: accensione, scelta, domande e memoria |
| `intelligence/nova-model-runner` | Programma isolato che esegue il modello, con un workspace proprio |
| `intelligence/nova-intelligence-protocol` | Messaggi tra Impostazioni, servizio e programma |

## Limiti

- Una domanda alla volta, senza ricordare le precedenti.
- Solo modelli Qwen3 in formato GGUF.
- Lo scenario automatico usa un modello minuscolo. Quello vero ha risposto in QEMU in una prova a mano, e la velocità è misurata solo su Linux.
- Il modello definitivo non è ancora scelto.
