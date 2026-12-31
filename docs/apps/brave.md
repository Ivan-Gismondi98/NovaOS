# Brave

[Brave](https://brave.com) è un browser che blocca annunci e tracciatori, costruito su Chromium. In NOVA OS si usa la versione ufficiale per Linux, senza modifiche e con il suo nome. Non fa parte del sistema: chi lo vuole lo installa. Il browser predefinito resta NOVA Browser.

![Brave in NOVA OS: la sua pagina interna indica quali protezioni sono attive](../design/prototipo/nova-os-brave.jpg)

*Schermata reale in QEMU.*

## Stato

La versione 1.101.68 in QEMU si apre in italiano, mostra un sito di prova, scarica un file nei Documenti e riproduce un film con il suono. La sua pagina `brave://sandbox` conferma che le pagine sono isolate. Un sito che presenta un certificato falso è rifiutato. In QEMU su un computer Windows, con KVM, il 30 dicembre 2026 ha aperto siti veri e riprodotto video di quattro minuti. Su un computer fisico non è ancora stato provato.

## Preparare il pacchetto

```text
cargo nova craft brave --test
cargo nova run --scenario brave
```

Il primo comando scarica il pacchetto ufficiale da GitHub, ne controlla l'impronta e crea `target/nova/artcraft/brave.nova`, circa 740 MB. Servono gli stessi pacchetti di Ubuntu di [VSCodium](vscodium.md#preparare-il-pacchetto).

Il pacchetto resta sul computer di chi lo prepara. Prima di pubblicarlo va chiarito l'uso del marchio: la licenza MPL-2.0 riguarda il codice, non il nome e il logo.

## Uso

- **Permessi.** Al primo avvio chiede di aprire i siti e di usare i tuoi file: vede solo la cartella Documenti e la propria.
- **File scaricati.** Brave chiede ogni volta dove salvarli, con la finestra di NOVA OS. Nelle sue impostazioni si può scegliere di non chiederlo: vanno allora in Documenti, nella cartella Scaricati.
- **Memoria.** Può arrivare a 4 GB.

## Che cosa cambia rispetto a Linux

Le opzioni e le regole con cui NOVA OS lo avvia sono in `tools/nova-dev/src/crafts.rs`. Non modificano il programma: sono quelle che Brave offre a chi lo amministra, e si leggono in `brave://policy`.

| Scelta | Motivo |
|---|---|
| JavaScript interpretato, senza tradurlo in istruzioni del processore (`--jitless`) | NOVA OS non permette memoria scrivibile ed eseguibile. I siti sono più lenti, e WebAssembly non funziona |
| Disegno con il processore (`--disable-gpu`) | I programmi Linux non usano ancora la scheda grafica |
| Password non salvate | Brave non può ancora usare la cassaforte dei segreti di NOVA OS |
| Nessun dato sull'uso inviato a Brave | Lo decide l'utente, e finora nessuno gliel'ha chiesto |
| Si chiude con l'ultima finestra | Un programma chiuso non deve continuare a lavorare |
| Nessun modello di intelligenza artificiale scaricato da solo | Occupa diversi gigabyte |

## Protezione

Ogni pagina si legge in un processo che ha rinunciato a file, rete e finestre, e il kernel di NOVA OS non glieli restituisce: vedere [Processi senza permessi](../compat/programmi-linux.md#processi-senza-permessi). I processi per la grafica, la rete e il suono hanno una difesa più debole. Restano chiusi nell'applicazione, che vede solo ciò che le hai permesso.

La pagina `brave://sandbox` indica «No» per Yama, che su Linux impedisce a un processo di controllarne un altro. In NOVA OS nessun programma Linux può farlo.

## Aggiornamenti

I browser correggono difetti di sicurezza quasi ogni settimana, e questo pacchetto non si aggiorna da solo. Trenta giorni dopo la data della versione, a ogni avvio si apre una pagina che invita a installarne una nuova. Per prepararla si cambiano versione, impronta e data in `crafts.rs`, dopo averle controllate sul sito ufficiale.

## Limiti attuali

- Mentre un altro programma usa molto il disco, una lettera può impiegare più del solito a comparire: in QEMU senza KVM 0,4 secondi invece di 0,15, [prima erano più di cinque](../decisions/0361-attese-del-disco-nei-programmi-linux.md).
- È lento ad avviarsi: un centinaio di librerie per ogni processo. La parte che dipendeva dal servizio dei file è [stata ridotta](../decisions/0364-servizio-dei-file-piu-pronto.md).
- Non sono stati provati: accesso a un account, videochiamate, stampa, estensioni e film protetti.
- La sua barra ha un proprio pulsante per chiudere, oltre a quelli della finestra.
- Le notifiche dei siti non arrivano a NOVA OS.
- Se si interrompe non prepara un rapporto sul guasto.
