# NotepadRR

[NotepadRR](https://github.com/0xymg/notepadrr) è un editor di testi e di codice scritto in Rust, simile a Notepad++, con licenza MIT. In NOVA OS si usa la versione ufficiale per Linux, senza modifiche e con il suo nome. Non fa parte del sistema: chi lo vuole lo installa. Notepad++ esiste solo per Windows.

![NotepadRR in NOVA OS, con la finestra di sistema per salvare](../design/prototipo/nova-os-notepadrr.jpg)

*Schermata reale in QEMU.*

## Stato

La versione 1.0.3 in QEMU si apre, scrive e salva un testo con la finestra di NOVA OS. Su un computer vero non è ancora stata provata.

## Preparare il pacchetto

```text
cargo nova craft notepadrr --test
cargo nova run --scenario notepadrr
```

Il primo comando scarica il pacchetto ufficiale da GitHub, ne controlla l'impronta e crea `target/nova/artcraft/notepadrr.nova`, circa 310 MB. Contiene lo stesso componente grafico delle [applicazioni di ArtCraft](artcraft.md#preparare-il-pacchetto) e i caratteri DejaVu. Oltre ai pacchetti di Ubuntu elencati lì servono `libxkbcommon-x11-0` e `fonts-dejavu-core`.

In NOVA OS aperto con `cargo nova desktop` si trova in [RustyStore](rustystore.md#applicazioni-preparate-su-questo-computer), se il pacchetto è pronto.

## Uso

- **Documenti.** Al primo avvio chiede di aprire e di salvare i tuoi file: vede solo la cartella Documenti e la propria.
- **Aprire e salvare.** La finestra è quella di NOVA OS, che il programma chiede al [portale di Linux](../decisions/0322-portale-per-scegliere-un-file.md). «Salva con nome» non sostituisce un file che esiste già.
- **Memoria.** Può usarne fino a 1,5 GB.

## Limiti attuali

- Disegna con il processore, senza scheda grafica.
- L'interfaccia è in inglese.
- Non si sceglie una cartella, quindi la ricerca nei file di una cartella non è disponibile da quella finestra.
- I file aperti dalla riga di comando, i comandi del menu «Run» e la stampa non sono stati provati.
- Non riceve la rete, quindi non cerca da solo le versioni nuove.
