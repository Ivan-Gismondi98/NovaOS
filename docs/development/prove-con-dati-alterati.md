# Prove con dati alterati

NOVA OS legge dati che può preparare chiunque: chiavette, pacchetti, risposte dalla rete, dispositivi USB. `cargo nova fuzz` parte da dati validi, li modifica a caso milioni di volte e cerca quelli che:

- interrompono il codice con un errore non previsto;
- lo bloccano per più di 20 secondi;
- gli fanno occupare più di 512 MiB;
- producono un risultato incoerente, per esempio un messaggio che, riscritto, cambia significato.

Rispondere "dato non valido" è il comportamento corretto.

## Uso

Serve Linux, anche in WSL. Non serve altro oltre alla toolchain del progetto.

```sh
cargo nova fuzz                                  # tutti i bersagli, 60 secondi ciascuno
cargo nova fuzz --seconds 600 rete usb           # solo alcuni, più a lungo
cargo nova fuzz --repeat <file> rete             # ripete un errore, con il punto esatto
```

Si eseguono insieme tanti bersagli quanti sono i processori. Il seme, mostrato all'inizio, si può ripetere con `--seed`. I dati interessanti restano in `target/nova/fuzz` e la volta successiva si riparte da lì.

`cargo nova check` fa solo poche centinaia di prove per bersaglio, sempre le stesse, e ripete tutti gli errori già corretti.

## Bersagli

| Bersaglio | Che cosa legge |
|---|---|
| `partizioni`, `fat`, `exfat`, `ntfs` | Tabelle delle partizioni e dischi esterni |
| `volume-cifrato` | Intestazione di un [disco cifrato](../storage/volumi-cifrati.md) |
| `fat-scrittura`, `exfat-scrittura` | Dischi esterni, modificandoli |
| `ext4-lettura`, `ext4-scrittura` | Dischi del sistema, anche modificandoli |
| `ext4-riparazione` | Dischi del sistema danneggiati, da controllare e correggere |
| `ext4-recupero` | Gli stessi, da cui copiare i file su un altro disco |
| `ext4-eliminazione` | Gli stessi, da cui eliminare una alla volta le parti irrecuperabili |
| `rete` | Pacchetti ricevuti, con connessioni aperte |
| `certificati`, `firme` | Certificati e firme di chi si presenta con TLS |
| `vpn-configurazione`, `vpn-messaggi`, `vpn-pacchetti` | File di configurazione di una VPN, messaggi di chi si finge il server, pacchetti che arrivano dalla VPN mentre nessuno deve uscirne |
| `wifi-reti`, `wifi-collegamento`, `wifi-wpa3` | Messaggi radio, durante la ricerca delle reti e mentre ci si collega con WPA2 o WPA3 |
| `wifi-gruppi` | Accordi e messaggi a gruppi di 802.11n, in disordine, in una rete aperta |
| `hid`, `usb`, `disco-e-schermo` | Descrizioni e risposte di dispositivi USB, dischi e schermi |
| `acpi`, `pci` | Tabelle del firmware e registri delle schede |
| `manifesto`, `pacchetto`, `indice` | Applicazioni e archivi |
| `immagine-sistema`, `stato-versioni` | Aggiornamenti e scelta della versione da avviare |
| `elf`, `elf-linux`, `dati-linux` | Programmi NOVA e Linux |
| `testi`, `suoni` | Impostazioni e temi sonori |
| `schermo-terminale`, `terminale` | Testo e sequenze che i programmi scrivono in un terminale, e tasti dell'utente |
| `messaggi`, `descrizioni` | Messaggi tra programmi e servizi |

Dove una firma o una somma di controllo fermerebbe subito ogni modifica, la prova la ricalcola: un disco ostile può avere somme corrette.

## Chiamate al kernel

Lo scenario `chiamate` (`cargo nova run --scenario chiamate`) prova il confine tra programmi e kernel. In QEMU, con quattro processori, 120 programmi e altri avviati da loro chiamano il kernel con numeri e argomenti scelti a caso ma in gran parte plausibili: handle del tipo giusto, revocati o già chiusi, indirizzi al confine di una pagina, strutture che un altro thread cambia intanto. Uno su quattro riceve anche un dispositivo. Un terzo viene fermato mentre lavora.

Un programma può essere rifiutato o terminato. Il kernel invece:

- non deve interrompersi;
- alla fine deve riavere tutti gli oggetti e tutta la memoria, e il dispositivo deve essere fermo;
- non deve scrivere in memoria che nessuno gli ha indicato;
- deve ancora servire un programma corretto.

Finora non sono stati trovati errori, anche con 400 programmi.

## Quando trova un errore

1. Il programma salva i dati e ne scrive il percorso.
2. Si ripete l'errore con `--repeat` e si corregge il codice.
3. Il file si copia in `tools/nova-fuzz/errori-passati/`, con il nome `bersaglio.numero`: da quel momento `cargo nova check` lo ripete sempre.

## Errori trovati

| Bersaglio | Effetto | Correzione |
|---|---|---|
| `rete` (due casi) | Un computer remoto con una connessione aperta poteva fermare il servizio di rete, inviando più dati di quelli annunciati | [`smoltcp-0007`](../../third_party/README.md) |
| `rete` | Un computer della rete locale poteva fermare il servizio di rete, offrendo un indirizzo senza dire il proprio | [`smoltcp-0008`](../../third_party/README.md) |
| `ext4-lettura` | Un disco alterato fermava il servizio dei file alla lettura di un file | [`rsext4-0006`](../../third_party/README.md) |
| `stato-versioni` | Un numero di sequenza massimo impediva di salvare lo stato successivo | Il valore è rifiutato |
| `terminale` | Con il tasto Invio premuto a lungo e un programma che non legge, la memoria occupata cresceva senza limite | Oltre 4096 byte le righe si perdono, come in Linux |
| `messaggi` | Il nome di una scheda audio che finisce con uno spazio risultava diverso da sé stesso, una volta trasmesso | Gli spazi finali si cancellano |

## Limiti

- Si prova il codice che interpreta i dati, compilato per Linux. Driver, servizi e kernel completi restano alle prove in QEMU.
- Nessun errore trovato non significa che non ce ne siano: conta anche il tempo dedicato.
