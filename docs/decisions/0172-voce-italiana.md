# 0172 — Voce italiana del lettore dello schermo

- **Stato:** Libreria e programma separato approvati; dettagli scelti dall'autore durante la delega, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, per l'uso di `espeak-ng` in un programma separato
- **Riferimenti:** specifica REV20, Q-03; completa la decisione [0135](0135-lettore-dello-schermo.md)

## Contesto

Il lettore dello schermo preparava le frasi, ma nessuno le diceva. L'unica libreria in Rust trovata con una voce italiana completa è `espeak-ng`, che ha la licenza GPL-3.0-or-later.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Libreria | `espeak-ng` 0.3.0, traduzione in Rust di eSpeak NG, senza codice `unsafe` | Italiano completo, nessun codice C, circa 4 millisecondi per frase |
| Dove sta | In un programma a parte, `voice/nova-voice`, che è il servizio `lettore` | La GPL riguarda solo quel programma |
| Che cosa può fare | Leggere la propria cartella e usare l'audio | Una frase alterata può al massimo interrompere la voce |
| Quando parte | Quando qualcuno accende il lettore | Chi non lo usa non ne occupa la memoria |
| Dati della lingua | Sei file, 0,9 MB, nella cartella `voce` del volume | Le altre lingue non servono ancora |
| Un solo carattere | Si dice con il suo nome: «punto», «B maiuscola» | Chi scrive deve sentire anche la punteggiatura |
| Testo delle frasi | Senza caratteri di controllo né comandi di eSpeak NG | Il nome di un file non deve cambiare la voce |
| Accensione da tastiera | Ctrl+Sistema+Invio, anche nella schermata di accesso e a schermo bloccato. Riservata: non si può cambiare | Chi non vede deve poter arrivare al primo accesso senza aiuto |
| Quanto dura | Finché cambia la preferenza dell'utente, o si spegne il computer | Le preferenze restano solo quelle scelte nelle Impostazioni |

I servizi del sistema non usavano la libreria standard di Rust. Ora possono: il gestore li avvia con un segno particolare, e il canale verso di lui si trova con `take_service("gestore")`.

## Alternative

- **Una voce neurale, come Piper.** Molto più naturale, ma richiede motori in C++ e decine di MB di modello. Si potrà aggiungere come seconda voce: è avvenuto con la decisione [0275](0275-voce-naturale.md).
- **`espeak-ng` 0.4.0.** Dichiara una licenza permissiva che l'originale non ha: vedere [LICENSES/voce.md](../../LICENSES/voce.md).
- **Due processi, uno per la voce e uno per l'audio.** Più isolamento, ma anche un passaggio in più per ogni frase, e la voce ha già solo ciò che le serve.

## Conseguenze

- La voce è sintetica e si riconosce come tale. In cambio si capisce anche a velocità alte.
- La licenza di NOVA OS dovrà permettere di distribuire con la GPL le librerie collegate a questo programma.
- Velocità, tono e volume della voce non si scelgono ancora.
- Indirizzi, sigle e parole inglesi possono avere una pronuncia sbagliata.
- Mentre il lettore parla, gli altri suoni non si abbassano. Dalla decisione [0335](0335-suoni-piu-bassi-mentre-parla-il-lettore.md) quelli di sistema sì.

## Verifica

Su Linux: pronuncia, nomi dei caratteri, conversione del suono e, a parte, circa 5.600 testi casuali senza interruzioni. In QEMU, scenario `voce`: accensione prima dell'accesso e tre frasi intere, confrontate campione per campione con quelle prodotte su Linux. Quanto sia comoda va giudicato da chi usa davvero un lettore, su un computer fisico.
