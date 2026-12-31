# Avvio da una chiavetta

NOVA OS può partire da una chiavetta o da un disco USB esterno, senza installare nulla sul computer. Le scelte e i motivi sono nelle decisioni [0160](../decisions/0160-avvio-da-chiavetta.md), [0164](../decisions/0164-creazione-della-chiavetta.md) e [0291](../decisions/0291-chiavetta-per-computer-senza-uefi.md).

**Provato solo in QEMU:** nessuna chiavetta vera è stata ancora usata.

## Creare la chiavetta

```bash
cargo nova usb --output chiavetta.img
```

Il comando crea un file e non scrive mai su un disco. Con `--size` si sceglie la dimensione in GiB, da 4 in su; quella predefinita, 7, entra in una chiavetta da 8 GB. Il file occupa solo lo spazio delle parti usate, ma la copia lo scrive per intero.

**NOVA Browser** entra nella chiavetta se su questo computer il motore è pronto: la prima volta lo prepara `cargo nova engine --test`, in circa un'ora ([come](../browser/motore.md#preparare-il-pacchetto)). Se manca, il comando lo dice e crea la chiavetta senza.

Per avere le ultime novità basta aggiornare il repository e ripetere il comando, con un nome di file nuovo.

Il file si copia sulla chiavetta con un programma per immagini di dischi. **La copia cancella tutto ciò che la chiavetta contiene**, e il disco sbagliato si perde allo stesso modo. Nei computer con UEFI, Secure Boot va disattivato, perché il programma di avvio non è ancora firmato.

Per provare senza una chiavetta, in una finestra di QEMU:

```bash
cargo nova desktop --usb
```

Al primo avvio si crea l'utente, che resta sulla chiavetta.

## Computer adatti

| Parte | Che cosa serve | Senza |
|---|---|---|
| Processore | Intel o AMD a 64 bit | Non parte |
| Memoria | Almeno 2 GB, meglio 4 | Le applicazioni più grandi non si aprono |
| Firmware | UEFI con Secure Boot disattivato, oppure BIOS tradizionale | |
| Porta | USB 2.0 o 3.0 | |
| Schermo | Qualsiasi scheda grafica: si usa lo schermo preparato dal firmware | |
| Tastiera e mouse | USB o interni PS/2 | Quelli interni collegati in altro modo (I2C) non funzionano: serve un mouse USB |
| Rete | Una [scheda riconosciuta](../drivers/schede-di-rete.md#schede-riconosciute). Per il Wi-Fi solo la [Realtek RTL8821CE](../network/wifi.md#scheda-realtek), mai ancora provata | Il sistema parte lo stesso |

Prima della prova è utile conoscere marca e modello del computer, processore, memoria, tipo di firmware, scheda grafica e scheda di rete. In Windows li mostra `msinfo32`: la voce «Modalità BIOS» dice «UEFI» oppure «Legacy».

## Provarla senza toccare il computer

1. Collegare la chiavetta a computer spento, in una porta USB del computer e non di un concentratore.
2. Accendere e aprire il menu di avvio, di solito con F12, F11, F9, F8 o Esc secondo la marca.
3. Scegliere la chiavetta. Se compare due volte, provare prima la voce «UEFI».
4. Per tornare al sistema di prima basta spegnere e togliere la chiavetta: il disco interno non viene modificato.

## Prove del computer

![Dodici prove riuscite, ognuna con la sua durata, e l'invito a fotografare la schermata](prove-del-computer.png)

*Schermata reale in QEMU, ritagliata.*

La terza voce del menu, «Prove di questo computer», controlla memoria, orologio, processori, thread, programmi isolati, messaggi, servizi e limiti. Sono le stesse prove degli scenari in QEMU, e durano da uno a tre minuti. Non avvia driver: i dischi non vengono letti né modificati.

L'esito resta sullo schermo, da fotografare. Poi si spegne tenendo premuto il pulsante di accensione. Se una prova non riesce le altre non continuano, e una schermata dice quale e perché. I motivi sono nella decisione [0351](../decisions/0351-prove-su-un-computer-vero.md).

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

`portatile-bios` ripete la prova seguente in un computer simulato come quelli del 2008: senza UEFI e senza PCI Express, con un processore Core 2 Duo e porte USB 2.0.

NOVA Browser è stato provato a mano in QEMU, partendo da una chiavetta completa: primo utente, permesso per la rete e una pagina di prova disegnata da Servo. Nessuno scenario lo ripete: il motore richiede troppo tempo per compilarsi.

`computer` esegue le prove della terza voce del menu con due processori AMD, come il primo portatile da provare.

`portatile` crea la chiavetta con lo stesso codice di `cargo nova usb` e la usa in un computer con schermo del firmware, tastiera e tavoletta USB e un disco interno vuoto. La chiavetta è più grande del file, come accade con quelle vere. La prova crea il primo utente, entra nella scrivania, accende il lettore dello schermo e spegne dal menu; poi controlla che tutto sia stato salvato.

## Limiti attuali

- Nei computer senza UEFI parte sempre la prima versione del sistema: gli aggiornamenti non sono disponibili. Si può [installare sul disco](supporto.md#computer-senza-uefi) solo occupandolo tutto.
- Lo spazio della chiavetta oltre la dimensione del file non si usa.
- Il sistema è firmato con una chiave di prova: la chiavetta serve allo sviluppo e non va distribuita.
- I dati sulla chiavetta non sono cifrati: chi la trova li può leggere.
- Le scritture non sono ridotte per risparmiare la chiavetta.
- Dischi con settori da 4096 byte non provati come disco di avvio.
- Nessuna chiavetta vera è stata provata.
