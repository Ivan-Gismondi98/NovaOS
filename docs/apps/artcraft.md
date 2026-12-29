# Applicazioni di ArtCraft

[ArtCraft](https://getartcraft.com/apps) è una raccolta di applicazioni scritte in Rust per documenti, immagini, suoni e video. In NOVA OS si usano le versioni ufficiali per Linux, senza modifiche e con il loro nome. Non fanno parte del sistema: chi le vuole le installa. I motivi delle scelte sono nella [decisione 0310](../decisions/0310-programmi-linux-con-vulkan.md).

![WordCraft in NOVA OS: un documento con una parola scritta, salvato nei documenti dell'utente](../design/prototipo/nova-os-wordcraft.jpg)

*Schermata reale in QEMU.*

## Stato

| Applicazione | Versione | In NOVA OS |
|---|---|---|
| WordCraft, documenti | 0.22.0 | In QEMU si apre, scrive, copia, incolla e salva |
| GridCraft, fogli di calcolo | 0.20.0 | In QEMU si apre, calcola e salva |
| DeckCraft, presentazioni | 0.21.0 | In QEMU si apre, crea una presentazione e la salva |
| PDFCraft, documenti PDF | 0.23.2 | In QEMU si apre e mostra un PDF. Le modifiche non sono state provate |

![GridCraft in NOVA OS: la finestra di sistema per scegliere dove salvare il foglio](../design/prototipo/nova-os-gridcraft.jpg)

*Schermata reale in QEMU: la finestra per salvare è quella di NOVA OS.*

Le altre quattordici aprono la loro finestra su Linux con lo stesso componente grafico, e non sono ancora state provate in NOVA OS. Nessun pacchetto è pubblicato: ognuno lo prepara sul proprio computer.

## Preparare il pacchetto

```text
cargo nova craft wordcraft --test
cargo nova run --scenario wordcraft
```

Al posto di `wordcraft` si può scrivere `gridcraft`, `deckcraft` o `pdfcraft`.

Il primo comando scarica l'archivio ufficiale da GitHub, ne controlla l'impronta e crea `target/nova/artcraft/wordcraft.nova`, circa 480 MB: ogni pacchetto contiene la propria copia del componente grafico. Servono i pacchetti di Ubuntu `mesa-vulkan-drivers`, `libvulkan1`, `libwayland-client0`, `libwayland-cursor0`, `libxkbcommon0` e `xkb-data`. Al posto di `--test`, `--key <file>` firma con una chiave vera.

| Contenuto | Origine |
|---|---|
| `programma` | Il programma ufficiale, identico |
| `radice/lib` | Librerie di Ubuntu, tra cui Mesa e LLVM, che disegnano con il processore |
| `radice/usr/share/X11/xkb` | Disposizioni della tastiera di Ubuntu |
| `licenze.txt` | Condizioni del programma e di ogni libreria |

## Uso

- **Installazione.** In NOVA OS aperto con `cargo nova desktop` le applicazioni sono in [RustyStore](rustystore.md#applicazioni-preparate-su-questo-computer), se il pacchetto è pronto.
- **Documenti.** Al primo avvio ogni applicazione chiede di aprire e di salvare i tuoi file: vede solo la cartella Documenti e la propria.
- **Aprire e salvare.** La finestra è [quella di NOVA OS](../decisions/0321-scegliere-un-file-nei-programmi-linux.md), limitata ai Documenti. «Salva con nome» non sostituisce un file che esiste già.
- **Copia e incolla.** Con Ctrl+C e Ctrl+V. Il pulsante «Incolla» della barra richiede anche il permesso di leggere gli appunti, che l'applicazione chiede al primo avvio.
- **Memoria.** Può usarne fino a 1,5 GB; la quantità si legge prima di installare.
- **Rete.** Non la riceve, quindi non controlla da sola se c'è una versione nuova.

## Limiti attuali

- Disegna con il processore, senza scheda grafica. La velocità su un computer vero non è ancora stata misurata.
- Dove QEMU imita il processore, nelle prove senza KVM, PDFCraft e DeckCraft possono mostrare sfumature che non ci sono. Succede allo stesso modo su Linux con il processore imitato, e non con uno vero.
- Se rinunci a scegliere un file, PDFCraft può dire che manca un servizio di Linux: si può ignorare.
- L'interfaccia è in inglese: la lingua di NOVA OS non arriva ancora ai programmi per Linux.
- Stampa, dettatura e collaborazione in rete non sono state provate.
