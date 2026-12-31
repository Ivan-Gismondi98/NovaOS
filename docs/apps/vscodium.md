# VSCodium

[VSCodium](https://vscodium.com) è Visual Studio Code compilato dalla comunità dal codice libero di Microsoft, senza l'invio di dati sull'uso e con licenza MIT. In NOVA OS si usa la versione ufficiale per Linux, senza modifiche e con il suo nome. Non fa parte del sistema: chi lo vuole lo installa.

![VSCodium in NOVA OS, con una lettera modificata e una shell nel terminale interno](../design/prototipo/nova-os-vscodium.jpg)

*Schermata reale in QEMU.*

![Il pannello di Git in VSCodium, con le versioni «prima» e «seconda» di una lettera](../design/prototipo/nova-os-vscodium-git.jpg)

*La modifica registrata con Git, nello scenario `codium-git`.*

## Stato

La versione 1.143.17232 in QEMU si apre, apre la cartella Documenti, ne cerca un file, lo modifica e lo salva. Il terminale interno avvia una shell e ne mostra i risultati. È in italiano, registra le modifiche con Git e installa estensioni da un file. Su un computer vero non è ancora stata provata.

## Preparare il pacchetto

```text
cargo nova craft codium --test
cargo nova run --scenario codium
cargo nova run --scenario codium-git
```

Il primo comando scarica l'archivio ufficiale da GitHub, ne controlla l'impronta e crea `target/nova/artcraft/codium.nova`, circa 890 MB. Oltre al programma contiene GTK, i caratteri DejaVu, e per il terminale interno bash, git, Python e altri strumenti di Ubuntu. Oltre ai pacchetti di Ubuntu elencati per le [applicazioni di ArtCraft](artcraft.md#preparare-il-pacchetto) servono `libgtk-3-0t64`, `libnss3`, `libxkbfile1` e `fonts-dejavu-core`.

In NOVA OS aperto con `cargo nova desktop` si trova in [RustyStore](rustystore.md#applicazioni-preparate-su-questo-computer), se il pacchetto è pronto.

## Uso

- **Documenti.** Al primo avvio chiede di aprire e di salvare i tuoi file: vede solo la cartella Documenti e la propria.
- **Aprire una cartella.** «Open Folder», o Ctrl+K e poi Ctrl+O, apre la finestra di NOVA OS: apri la cartella che vuoi e premi «Scegli».
- **Terminale.** Ctrl+` lo apre. La prima volta l'editor chiede se ti fidi della cartella, perché da lì può eseguire programmi. La shell vede gli stessi file dell'editor.
- **Git.** Se la cartella è seguita da Git, le modifiche compaiono nel pannello «Controllo del codice sorgente», Ctrl+Maiusc+G: scrivi un messaggio e premi Ctrl+Invio. La prima volta Git vuole sapere chi sei. Nel terminale, dentro la cartella: `git config user.name "Il tuo nome"` e `git config user.email "indirizzo"`.
- **Estensioni.** Senza rete si installano da un file `.vsix`, scaricato per esempio con NOVA Browser e messo nei Documenti: Ctrl+Maiusc+P, «Estensioni: Installa da VSIX…». Un'estensione può fare tutto ciò che può fare l'editor: installa solo quelle di cui ti fidi.
- **Memoria.** Con una cartella e il terminale aperti ne usa circa 850 MB. Può arrivare a 4 GB.

## Che cosa cambia rispetto a Linux

Le opzioni con cui NOVA OS lo avvia sono in `tools/nova-dev/src/crafts.rs`.

| Scelta | Motivo |
|---|---|
| JavaScript interpretato, senza tradurlo in istruzioni del processore (`--jitless`) | NOVA OS non permette memoria scrivibile ed eseguibile. L'editor è più lento, e WebAssembly non funziona |
| Disegno con il processore (`--disable-gpu`) | I programmi Linux non usano ancora la scheda grafica |

## Protezione

I processi che mostrano l'editor e le anteprime usano la protezione interna di Chromium. Dopo l'avvio rinunciano a file, rete e finestre, e il kernel di NOVA OS non glieli restituisce: vedere [Processi senza permessi](../compat/programmi-linux.md#processi-senza-permessi). I processi per la grafica, i servizi e le estensioni non entrano in quel recinto. Restano chiusi nell'applicazione, che vede solo ciò che le hai permesso.

## Limiti attuali

- L'italiano è quello [pubblicato da Microsoft](https://github.com/microsoft/vscode-loc) per una versione precedente: qualche voce recente resta in inglese. La lingua non si può cambiare.
- Non riceve la rete: niente catalogo delle estensioni, repository remoti o accesso con un account.
- Le password che le estensioni conservano non hanno il portachiavi di Linux.
- Crea nei Documenti due cartelle nascoste, `.vscode-oss` e `.vscode-oss-shared`, con le proprie impostazioni.
- I file cambiati da altri programmi si vedono dopo circa un secondo: vedere [File osservati](../compat/programmi-linux.md#file-osservati).
- La sua barra ha un proprio pulsante per chiudere, oltre a quelli della finestra.
- **Il debug non funziona.** Il componente per JavaScript usa WebAssembly, che manca. Per lo stesso motivo non si avvia ogni estensione che lo usa. Vedere la decisione [0373](../decisions/0373-vscodium-italiano-git-estensioni.md).
- Delle estensioni è stata provata solo una piccola, scritta per la prova.
