# Avvio da una chiavetta

NOVA OS può partire da una chiavetta o da un disco USB esterno, senza installare nulla sul computer. Le scelte e i motivi sono nelle decisioni [0160](../decisions/0160-avvio-da-chiavetta.md) e [0164](../decisions/0164-creazione-della-chiavetta.md).

**Provato solo in QEMU:** nessuna chiavetta vera è stata ancora usata.

## Creare la chiavetta

```bash
cargo nova usb --output chiavetta.img
```

Il comando crea un file e non scrive mai su un disco. Con `--size` si sceglie la dimensione in GiB, da 4 in su; quella predefinita, 7, entra in una chiavetta da 8 GB. Il file occupa solo lo spazio delle parti usate, ma la copia lo scrive per intero.

Il file si copia sulla chiavetta con un programma per immagini di dischi. **La copia cancella tutto ciò che la chiavetta contiene**, e il disco sbagliato si perde allo stesso modo. Secure Boot va disattivato, perché il programma di avvio non è ancora firmato.

Per provare senza una chiavetta, in una finestra di QEMU:

```bash
cargo nova desktop --usb
```

Al primo avvio si crea l'utente, che resta sulla chiavetta.

## Se il computer non parte

Per 3 secondi compare un menu. La seconda voce, «NOVA OS, con i messaggi sullo schermo», sostituisce il logo con ciò che il kernel sta facendo: l'ultima riga dice dove si è fermato. Si sceglie con le frecce e Invio.

I messaggi compaiono da soli se il kernel si ferma per un errore, oppure se dopo un minuto il sistema non ha ancora disegnato nulla. Una foto dello schermo basta per capire che cosa è successo.

## Come funziona

La chiavetta contiene le stesse partizioni di un disco [installato](installazione.md): due versioni del sistema e i dati. Preferenze, file e applicazioni restano quindi sulla chiavetta, e si ritrovano su qualsiasi computer la avvii.

1. Il firmware avvia dalla chiavetta kernel e driver.
2. `services/nova-system` cerca il disco che contiene la partizione da cui è partito: prima tra quelli interni, poi tra quelli USB. Un disco USB può comparire dopo secondi, e la ricerca dura al massimo 20.
3. Gli altri dischi USB tornano liberi e passano al [gestore dei dischi esterni](../storage/dischi-esterni.md). Quello del sistema non compare tra i dischi esterni, quindi nessun programma lo può preparare o svuotare.

I dischi interni si leggono soltanto per riconoscere le partizioni. Il sistema non li modifica e non li mostra.

## Se la chiavetta viene tolta

Il sistema si interrompe: le applicazioni si chiudono e le modifiche non ancora scritte si perdono. Poi continua a cercare la chiavetta, e riparte da solo quando viene ricollegata, anche a un'altra porta. Lo stesso accade con un disco interno che smette di rispondere, se il computer ha un controller USB.

## Prove

In QEMU, `sistema-usb`: il computer ha un disco interno vuoto e due chiavette, e parte da quella con il sistema. La chiavetta viene tolta durante l'avvio e ricollegata: il sistema riparte e arriva alla fine della sessione. Poi Linux controlla i filesystem.

`portatile` crea la chiavetta con lo stesso codice di `cargo nova usb` e la usa in un computer con schermo del firmware, tastiera e tavoletta USB e un disco interno vuoto. La chiavetta è più grande del file, come accade con quelle vere. La prova crea il primo utente, entra nella scrivania, accende il lettore dello schermo e spegne dal menu; poi controlla che tutto sia stato salvato.

## Limiti attuali

- Lo spazio della chiavetta oltre la dimensione del file non si usa.
- Il sistema è firmato con una chiave di prova: la chiavetta serve allo sviluppo e non va distribuita.
- I dati sulla chiavetta non sono cifrati: chi la trova li può leggere.
- Le scritture non sono ridotte per risparmiare la chiavetta.
- Dischi con settori da 4096 byte non provati come disco di avvio.
- Nessuna chiavetta vera è stata provata.
