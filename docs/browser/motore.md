# Motore di NOVA Browser

Il motore riceve l'indirizzo di una pagina e le azioni di chi la guarda, e restituisce immagini. È Servo 0.9.0, con tre modifiche nostre, [alla parte che usa la rete](../../third_party/README.md#servo-net-0001-connessioni-e-cookie), [a quella che dispone gli elementi](../../third_party/README.md#servo-layout-0001-icone-righe-strette-ed-elenchi) e [a quella che esegue i programmi delle pagine](../../third_party/README.md#servo-script-0001-fogli-di-stile-annunciati-e-icone), dentro un programma nostro per Linux che NOVA OS esegue con il [traduttore](../compat/programmi-linux.md). Lo usa la finestra di [NOVA Browser](nova-browser.md); le schede sono la prossima tappa della [decisione 0229](../decisions/0229-servo-in-nova-os.md). Le scelte sono nelle decisioni [0236](../decisions/0236-motore-di-nova-browser.md), [0238](../decisions/0238-siti-veri.md) e [0239](../decisions/0239-memoria-e-resa-di-nova-browser.md).

## Parti

| Cartella | Contenuto |
|---|---|
| `browser/nova-engine` | Il motore, con Servo. Ha un elenco di librerie proprio e si compila a parte |
| `browser/nova-engine-protocol` | I messaggi e i loro limiti |
| `browser/nova-web-shield` | Le regole di [Web Shield](nova-browser.md#web-shield), usate dal motore e dalla finestra |
| `browser/nova-engine-client` | Avvia il motore, gli parla e lo chiude se sbaglia o non risponde |
| `browser/nova-browser-network` | Le connessioni: le apre, le cifra e controlla con chi parla |
| `browser/nova-browser` | La [finestra](nova-browser.md) |
| `browser/nova-engine-test` | Il programma delle prove, al posto del browser |
| `browser/nova-fake-engine` | Un motore finto che si comporta male a richiesta |

## Come lavorano insieme

```text
browser ── comandi: apri, indietro, clic, tasti, rotellina, dimensione ──> motore
browser <── immagine pronta, titolo, indirizzo, "collegami a questo server" ── motore
browser ── dati già decifrati, oppure rifiuto ──> motore
           memoria condivisa: il motore vi scrive l'immagine, il browser la copia
```

Il browser tratta tutto ciò che arriva dal motore come se lo avesse scritto la pagina. Ogni testo ha una lunghezza massima, un'immagine non può superare la memoria preparata, e le connessioni chieste insieme sono al massimo 256.

Il motore vede soltanto i file del proprio pacchetto, in sola lettura, e una cartella temporanea che si svuota a ogni avvio. **Non ha la rete**: chiede ogni connessione al browser, che ne apre otto alla volta e consegna solo ciò che arriva da un server verificato. In ogni direzione attendono al massimo 256 KiB: chi ne manda di più viene interrotto. Apre indirizzi `http`, `https`, `data`, `about` e `blob`, mai i file.

## Preparare il pacchetto

```sh
sudo apt install clang libclang-dev cmake pkg-config python3 m4 libfontconfig-dev libfreetype-dev \
  libegl-mesa0 libegl1 libgles2 fonts-inter fonts-dejavu-core
cargo nova engine --test
```

La prima volta scarica le librerie da crates.io e compila Servo e SpiderMonkey: da mezz'ora a un'ora con quattro processori, e circa 15 GB di disco. Le volte successive bastano pochi secondi. Il risultato è `target/nova/motore/nova-browser.nova`, circa 390 MB: la finestra, il motore nella cartella `motore` e `licenze.txt`. Con `--test` è firmato con la chiave di prova, che chiunque conosce: non va pubblicato. Le librerie sono elencate in [LICENSES/motore-browser.md](../../LICENSES/motore-browser.md).

## Prove

`cargo nova run --scenario motore-isolato` usa il motore finto: non serve preparare nulla. `cargo nova run --scenario motore --timeout 900` usa Servo e il pacchetto preparato prima.

| Prova | Scenario |
|---|---|
| File, rete, dispositivi e altri programmi irraggiungibili | `motore-isolato` |
| Immagine troppo grande, messaggi a caso, silenzio, interruzione, troppa memoria: ogni volta il browser prosegue e avvia un altro motore | `motore-isolato` |
| Pagina con testo, sfumature e JavaScript, confrontata con quella disegnata su Linux | `motore` |
| Clic, testo, rotellina, collegamento e ritorno, dimensione | `motore` |
| Icone, maschere, testo sfumato, proporzioni, elementi osservati e fogli di stile adottati, che molti siti danno per scontati | `motore` |
| Una pagina che non arriva si può abbandonare per un'altra | `motore` |
| Un file non si apre come pagina | `motore` |

Le pagine sono in `browser/nova-engine-test/pagine`. La stessa prova si ripete su Linux in pochi secondi:

```sh
cargo run -p nova-engine-test -- <percorso di nova-engine> immagine.rgba
```

![Pagina di prova disegnata in NOVA OS](motore-in-nova-os.png)

*Prodotta dal motore in NOVA OS, in QEMU: nessun punto diverso da quella prodotta su Linux.*

## Misure

28 dicembre 2026, pagina da 640 × 480 punti, quattro processori. QEMU emula il processore, quindi è molto più lento di un computer vero; la colonna di Linux usa il processore reale, senza programmi già preparati da prima. Su un computer con NOVA OS non è ancora stato misurato nulla.

| Misura | NOVA OS in QEMU | Linux |
|---|---|---|
| Avvio del motore | 10 s | 0,2 s |
| Prima pagina, a motore pronto | 14 s | 0,7 s |
| Immagine dopo un clic | 0,6-0,7 s | 0,02 s |
| Memoria del motore | 436 MiB dopo la prima pagina, 446 dopo il clic. Può usarne fino a 2,5 GiB, se la sessione ne ha | non misurata |

All'inizio di questa tappa la prima pagina ne richiedeva 117 e il clic 11. Il tempo si perdeva in risvegli di thread che non dovevano fare nulla e nella lettura di tutti i caratteri: vedere la [decisione 0236](../decisions/0236-motore-di-nova-browser.md). Ciò che resta è quasi tutto la preparazione dei programmi con cui Mesa disegna senza scheda video.

## Limiti

- La cartella temporanea non ha un limite di spazio proprio.
- Audio e video solo nei [formati liberi](nova-browser.md#audio-e-video). Schede video e stampa non sono disponibili.
- Servo non è ancora completo: alcuni siti si vedono male, vedere lo [studio](studio-servo.md#siti-veri-su-linux). **Non è pronto per l'uso quotidiano.**
