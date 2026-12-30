# 0275 — Voce naturale del lettore dello schermo

- **Stato:** Voce approvata; dettagli scelti dall'autore, da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Responsabile del progetto, che ha ascoltato otto voci e ha scelto Giovanni
- **Riferimenti:** completa la decisione [0172](0172-voce-italiana.md)

## Contesto

Su un computer fisico la voce di eSpeak NG si capisce, ma è troppo robotica.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Voce | «Giovanni» di Pocket TTS, un modello di Kyutai | Scelta all'ascolto |
| Motore | Le librerie `ptts` e `xn`, in Rust | Nessun codice C, come chiede la regola del progetto |
| Dove sta | Un programma a parte, `voice/nova-natural-voice`, che `nova-voice` avvia quando il lettore si accende | Un suo errore non ferma il lettore, e il suo codice resta fuori dal programma con licenza GPL |
| Che cosa può fare | Leggere la propria cartella. Riceve frasi e restituisce suono | Niente rete, finestre, tasti o altri file |
| eSpeak NG | Resta come riserva e per i caratteri singoli | È immediato, e Giovanni pronuncia male una lettera da sola |
| Pesi del modello | A 8 bit: 133 MB su disco invece di 219 | Più veloce, senza differenze udibili |
| Imitare altre voci | Impossibile: la parte che serve non c'è | Kyutai vieta di imitare qualcuno senza consenso |
| Numeri, ore, sigle dei file | Il programma li scrive in parole prima di dirli | Il modello legge male le cifre |

### Quando parla eSpeak NG

- mentre Giovanni si prepara, dopo l'accensione del lettore;
- se il processore non ha AVX2 e FMA, o se il kernel vieta AVX per sicurezza;
- se il computer ha meno di circa 4 GB di memoria;
- se Giovanni prepara meno di 1,5 secondi di voce al secondo. Lo misura all'avvio;
- se una frase non comincia entro 700 millisecondi;
- se il programma si interrompe;
- sul supporto di installazione, dove 133 MB sarebbero troppi.

### Memoria

Le pagine di un servizio si riservano all'avvio del sistema. Il lettore ne dichiara altre 352 MB con la nuova chiave `pagine-facoltative`: si riservano solo se sono al massimo un ottavo di quelle del sistema. Altrimenti il lettore parte lo stesso, senza Giovanni.

### File del modello

Non stanno nel repository, perché GitHub non accetta file così grandi. `tools/nova-dev/src/natural_voice.rs` li scarica da Hugging Face la prima volta e ne controlla l'impronta SHA-256, come per Limine. Controlla anche il risultato della conversione. Per cambiare versione si aggiornano lì indirizzo e impronte, e in [LICENSES/voce-naturale.md](../../LICENSES/voce-naturale.md) i dati della fonte.

## Alternative

- **Paola, di Piper.** Metà della memoria, ma parte da un modello con licenza di sola ricerca.
- **Un servizio separato invece di un programma avviato da `nova-voice`.** Il gestore ne ammette 15, e sono già tutti usati.
- **Un modello più preciso, non a 8 bit.** 750 MB di memoria, e meno veloce.

## Conseguenze

- Il sistema occupa circa 140 MB in più.
- La prima compilazione completa scarica 223 MB.
- Su un computer con almeno 4 GB, 352 MB non sono disponibili per le applicazioni anche a lettore spento.
- La velocità della voce non si può regolare: il modello non lo prevede.
- Kyutai non dichiara tutte le registrazioni usate per addestrare il modello: da chiarire prima di distribuire NOVA OS.

## Verifica

| Dove | Che cosa | Risultato |
|---|---|---|
| Linux, 2 thread | Primo suono dopo la richiesta | Da 36 a 203 ms |
| Linux, 2 thread | Voce preparata in un secondo | Da 2 a 3 secondi, con il computer occupato in altro |
| QEMU con KVM, su un computer Windows | Voce preparata in un secondo | 2,42 secondi. Ne servono almeno 1,5 |
| QEMU con KVM, su un computer Windows | Prima frase dopo la richiesta | 68 ms. Il limite è 700 |
| Lo stesso computer | Ascolto del responsabile del progetto, il 29 dicembre 2026 | Approvata |
| QEMU, `voce-naturale` | Una frase intera esce dalla scheda audio, senza pause | Somiglianza 0,99 con quella prodotta su Linux, dove 1 è lo stesso suono |
| GhismoPC con KVM, 4 volte `voce-naturale` | La frase intera, senza i suoni di sistema | Somiglianza 0,991 ogni volta, prima frase dopo 262-283 ms. Con il suono di avvio acceso le due registrazioni si sovrappongono: è il limite descritto nella [decisione 0172](0172-voce-italiana.md) |
| QEMU, `voce-riserva` | Giovanni non arriva mai in tempo | eSpeak NG dice le stesse frasi per intero |

I campioni non sono identici perché Linux e NOVA OS arrotondano in modo diverso le funzioni matematiche. La prova richiede almeno 0,95.

L'emulazione senza KVM prepara la voce circa 200 volte più lentamente di quanto si ascolta: `voce-naturale` dura un quarto d'ora, e `cargo nova scenarios` la esegue solo con `--kvm`. La memoria usata, e l'avvio di NOVA OS direttamente su un computer fisico, sono da provare.
