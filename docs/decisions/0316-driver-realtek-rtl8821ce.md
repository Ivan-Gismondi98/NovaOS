# 0316 — Driver Wi-Fi per la Realtek RTL8821CE

- **Stato:** Approvati il driver e l'eccezione per il programma della scheda; dettagli da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** il responsabile del progetto, 29 dicembre 2026: scrivere il driver per la scheda del portatile di prova e usare il programma di Realtek, scaricato a parte. La prova su quel computer va chiesta di nuovo
- **Riferimenti:** Fase 10 della roadmap; specifica, cap. 13.5; decisioni [0290](0290-schede-di-rete-realtek.md) e [0294](0294-servizio-wifi.md)

## Contesto

Il Wi-Fi di NOVA OS funzionava solo con una scheda simulata. Il primo portatile su cui provarlo ha una Realtek RTL8821CE (`10ec:c821`). Dentro la scheda lavora un piccolo processore, che senza il programma del costruttore non parte. Realtek non ne pubblica il sorgente.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Driver | In Rust, in un processo isolato, con lo stesso protocollo della scheda simulata | Servizio, password e cifratura non cambiano: il driver non le vede |
| Da dove vengono registri e tabelle | Dal driver `rtw88` di Linux 6.8, con la licenza BSD-3-Clause, una delle due offerte | Realtek non pubblica un manuale. L'avviso è in [`LICENSES/rtw88.txt`](../../LICENSES/rtw88.txt) |
| Programma della scheda | `rtw8821c_fw.bin`, 138 KB, senza modifiche. **Eccezione alla regola del solo Rust**, limitata a ciò che gira dentro la scheda | Senza, la scheda non si accende |
| Dove sta | Non nel repository. `cargo nova` lo scarica dalla raccolta usata dai sistemi Linux, ne controlla l'impronta e lo mette nel driver delle sole immagini per i computer veri | Le prove e la compilazione non ne hanno bisogno |
| Se manca o è alterato | L'immagine non si crea. Un driver compilato senza lo dice e si ferma | Nessun programma sconosciuto entra nella scheda |
| Velocità | Fino a 54 Mbit/s, scelta dalla forza del segnale | Prima il collegamento, poi la velocità, in una tappa a parte |
| Canali | Quelli ammessi in Europa. Sui canali usati anche dai radar trasmette solo se ha sentito un punto di accesso negli ultimi 30 secondi | NOVA OS non sa riconoscere un radar |
| Bluetooth | L'antenna, che i due condividono, resta sempre al Wi-Fi | NOVA OS non ha ancora il Bluetooth |
| Cifratura | Del processore, come oggi | Le chiavi non entrano nella scheda |

## Alternative

- **Eseguire il driver di Linux.** È in C, chiede gran parte di un kernel Linux e porterebbe con sé la licenza GPL per i file che la impongono.
- **Un adattatore USB con un programma libero.** Ne esistono pochi, vecchi, e il portatile resterebbe senza la propria scheda.
- **Il file nel repository.** La licenza lo permette, ma è un programma chiuso: tenerlo fuori rende visibile l'eccezione.

## Conseguenze

- Chi crea la chiavetta scarica 138 KB una volta sola.
- La memoria della scheda è limitata a quella del suo driver solo dove il computer isola i dispositivi (Intel VT-d o AMD-Vi): lì il programma chiuso non può leggere altro.
- **Prima di distribuire NOVA OS va chiarita la licenza.** Realtek concede i propri brevetti a chi usa il programma con un sistema la cui licenza è approvata dalla Open Source Initiative, e quella di NOVA OS non è ancora scelta. Il testo è in [`LICENSES/realtek-firmware.txt`](../../LICENSES/realtek-firmware.txt) e viaggia con ogni immagine che contiene il programma.
- Il driver prende il posto, nelle immagini per i computer veri, di quello dei numeri casuali, che serve a una sola prova: i moduli di avvio sono al massimo 16.
- Il gestore dei dispositivi accettava 16 dispositivi. Un portatile ne presenta più di 20, e le schede di rete, che spesso sono le ultime, restavano senza driver. Ora sono 64, con più memoria per i driver.

## Verifica

Nessuna macchina virtuale simula questa scheda. Vedere [Prove](../network/wifi.md#scheda-realtek): il driver non va considerato funzionante finché non è provato su un computer vero.
