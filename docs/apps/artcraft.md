# Applicazioni di ArtCraft

[ArtCraft](https://getartcraft.com/apps) è una raccolta di applicazioni scritte in Rust per documenti, immagini, suoni e video. In NOVA OS si usano le versioni ufficiali per Linux, senza modifiche e con il loro nome. Non fanno parte del sistema: chi le vuole le installa. I motivi delle scelte sono nella [decisione 0310](../decisions/0310-programmi-linux-con-vulkan.md).

![WordCraft in NOVA OS: un documento con una parola scritta, salvato nei documenti dell'utente](../design/prototipo/nova-os-wordcraft.jpg)

*Schermata reale in QEMU.*

## Stato

| Applicazione | Versione | In NOVA OS |
|---|---|---|
| WordCraft, documenti | 0.22.0 | In QEMU si apre, scrive, copia, incolla e salva |

Le altre diciassette aprono la loro finestra su Linux con lo stesso componente grafico, e non sono ancora state provate in NOVA OS. Nessun pacchetto è pubblicato: ognuno lo prepara sul proprio computer.

## Preparare il pacchetto

```text
cargo nova craft wordcraft --test
cargo nova run --scenario wordcraft
```

Il primo comando scarica l'archivio ufficiale da GitHub, ne controlla l'impronta e crea `target/nova/artcraft/wordcraft.nova`, circa 480 MB. Servono i pacchetti di Ubuntu `mesa-vulkan-drivers`, `libvulkan1`, `libwayland-client0`, `libwayland-cursor0`, `libxkbcommon0` e `xkb-data`. Al posto di `--test`, `--key <file>` firma con una chiave vera.

| Contenuto | Origine |
|---|---|
| `programma` | Il programma ufficiale, identico |
| `radice/lib` | Librerie di Ubuntu, tra cui Mesa e LLVM, che disegnano con il processore |
| `radice/usr/share/X11/xkb` | Disposizioni della tastiera di Ubuntu |
| `licenze.txt` | Condizioni del programma e di ogni libreria |

## Uso

- **Installazione.** In NOVA OS aperto con `cargo nova desktop` è in [RustyStore](rustystore.md#applicazioni-preparate-su-questo-computer), se il pacchetto è pronto.
- **Documenti.** WordCraft chiede di aprire e di salvare i tuoi file: vede solo la cartella Documenti e la propria.
- **Copia e incolla.** Con Ctrl+C e Ctrl+V. Il pulsante «Incolla» della barra richiede anche il permesso di leggere gli appunti, che WordCraft chiede al primo avvio.
- **Memoria.** Può usarne fino a 1,5 GB; la quantità si legge prima di installare.
- **Rete.** Non la riceve, quindi non controlla da sola se c'è una versione nuova.

## Limiti attuali

- Disegna con il processore, senza scheda grafica. La velocità su un computer vero non è ancora stata misurata.
- La finestra per scegliere un file è quella di WordCraft, non quella di NOVA OS.
- L'interfaccia è in inglese: la lingua di NOVA OS non arriva ancora ai programmi per Linux.
- Stampa, dettatura e collaborazione in rete non sono state provate.
