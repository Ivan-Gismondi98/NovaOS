# RSCode

[RSCode](https://github.com/rokartur/rscode) è Visual Studio Code rifatto in Rust, con le stesse estensioni e licenza Apache 2.0. In NOVA OS si usa la versione ufficiale per Linux, senza modifiche e con il suo nome. Non fa parte del sistema: chi lo vuole lo installa. I siti rscode.org e rscode.dev non sono degli autori.

![RSCode in NOVA OS, con una lettera modificata nella cartella Documenti](../design/prototipo/nova-os-rscode.jpg)

*Schermata reale in QEMU.*

## Stato

La versione 1.151.0 in QEMU si apre, avvia il programma delle estensioni, apre la cartella Documenti, modifica un file e lo salva. Su un computer vero non è ancora stata provata.

## Preparare il pacchetto

```text
cargo nova craft rscode --test
cargo nova run --scenario rscode
```

Il primo comando scarica l'archivio ufficiale da GitHub, ne controlla l'impronta e crea `target/nova/artcraft/rscode.nova`, circa 855 MB. Contiene il componente grafico delle [applicazioni di ArtCraft](artcraft.md#preparare-il-pacchetto), i caratteri DejaVu e WebKitGTK, che RSCode carica per le proprie pagine. Oltre ai pacchetti di Ubuntu elencati lì servono `libwebkit2gtk-4.1-0` e `fonts-dejavu-core`.

In NOVA OS aperto con `cargo nova desktop` si trova in [RustyStore](rustystore.md#applicazioni-preparate-su-questo-computer), se il pacchetto è pronto.

## Uso

- **Documenti.** Al primo avvio chiede di aprire e di salvare i tuoi file: vede solo la cartella Documenti e la propria.
- **Aprire una cartella.** «Open Folder» apre la finestra di NOVA OS: apri la cartella che vuoi e premi «Scegli».
- **Memoria.** Può usarne fino a 2 GB.

## Limiti attuali

- Disegna con il processore, senza scheda grafica.
- L'interfaccia è in inglese.
- Non riceve la rete: niente estensioni nuove, repository remoti o intelligenza artificiale.
- All'avvio dice di non aver trovato la shell. NOVA OS non gliene dà una, quindi il suo terminale interno non funziona.
- Le password che le estensioni conservano restano in memoria e si perdono alla chiusura: NOVA OS non offre il portachiavi di Linux.
- Crea nei Documenti due cartelle nascoste, `.rscode` e `.vscode-gpui-shared`, con le proprie impostazioni.
- I file cambiati da altri programmi si vedono dopo circa un secondo: vedere [File osservati](../compat/programmi-linux.md#file-osservati).
- Pagine web interne, Git, debug ed estensioni diverse da quelle incluse non sono stati provati.
