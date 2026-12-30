# RustyStore

Cerca, installa e aggiorna le applicazioni degli [archivi](archivi.md) che l'utente ha aggiunto. Le scelte e i motivi sono nella [decisione 0225](../decisions/0225-rustystore.md). Il nome è provvisorio.

![RustyStore in NOVA OS: le applicazioni di un archivio con un aggiornamento, e una da installare con ciò che le serve](../design/prototipo/nova-os-rustystore.jpg)

*Schermate reali in QEMU, affiancate.*

## Uso

1. In **Archivi** scrivi indirizzo, `https` o `http`, e chiave, che ricevi da chi gestisce l'archivio. L'archivio si aggiunge solo se il suo elenco è firmato con quella chiave.
2. Nella pagina iniziale scegli un'applicazione, anche con la ricerca. Vedi editore dichiarato, firma, grandezza, permessi che chiederà e che cos'altro serve.
3. Con la password di un amministratore si installa insieme a ciò che le serve. Intanto puoi sceglierne altre: **ne arrivano fino a quattro nello stesso momento**, e le altre aspettano in fila. Ognuna mostra a che punto è e si può annullare da sola.
4. Se ci sono versioni nuove delle applicazioni installate, **Vedi gli aggiornamenti** le elenca e le installa, una dopo l'altra.

Se a due applicazioni serve lo stesso pacchetto, la seconda aspetta che sia installato e poi non lo scarica di nuovo. Un'installazione non riuscita non ferma le altre.

## Senza riscrivere la password

All'inizio la password serve a ogni installazione. Un amministratore può toglierla per sé nelle [Impostazioni](impostazioni.md#installare-senza-password), pagina «Account». I motivi e i limiti sono nella [decisione 0341](../decisions/0341-installare-senza-password.md).

Un'applicazione installata si può trascinare dall'elenco al [dock](scrivania.md#trascinare-dalle-finestre), con il mouse o tenendola ferma un istante con un dito. Quelle non ancora installate non si trascinano.

Ogni applicazione chiede i permessi a chi la usa. Le notifiche e la scheda grafica sono concesse dall'inizio: la finestra lo dice prima, e ognuno può toglierle. Per rimuoverne una si usano le [Impostazioni](impostazioni.md), pagina «Applicazioni e permessi», da cui si installa anche un singolo file.

**Nessun archivio è già presente**: NOVA OS non ne ha ancora uno proprio. Fa eccezione il sistema aperto con `cargo nova desktop`, vedere sotto.

## Applicazioni preparate su questo computer

`cargo nova desktop` offre in RustyStore i pacchetti già preparati con `cargo nova craft`, `cargo nova claude-code` e `cargo nova model`. L'archivio si chiama «Questo computer», si aggiorna a ogni apertura e lo vede solo quella macchina virtuale: niente passa dalla rete. Il primo utente lo trova già aggiunto. I pacchetti si conservano anche in `~/.local/share/nova-os/pacchetti`, così li trova chi apre NOVA OS da un'altra copia del repository. Se non ce n'è nessuno, RustyStore dice che l'archivio non ha ancora applicazioni. I motivi sono nella [decisione 0315](../decisions/0315-archivio-di-questo-computer.md).

![RustyStore in NOVA OS: WordCraft e Claude Code nell'archivio di questo computer, e la pagina di Claude Code prima di installarlo](../design/prototipo/nova-os-archivio-locale.jpg)

*Schermate reali in QEMU, affiancate.*

RustyStore qui chiede un permesso in più, «Raggiungere i dispositivi vicini», perché l'archivio risponde a un indirizzo della rete locale simulata da QEMU.

## Che cosa può fare il programma

| Riceve | Per |
|---|---|
| Rete, se l'utente la consente al primo avvio | Scaricare elenchi e pacchetti |
| Servizio `pacchetti` | Leggere le applicazioni installate e proporne altre |
| Servizio `identita` | Chiedere l'autorizzazione a un amministratore, con la sua password se non l'ha tolta |
| La propria cartella | Conservare gli archivi in `archivi.txt`, diversi per ogni utente |

Non vede documenti, schermo o altre applicazioni. Non può installare un pacchetto alterato: firma, contenuto e chiave li controlla di nuovo il servizio `pacchetti`.

Di ogni archivio conserva il numero dell'ultimo elenco: il server non può offrirne uno più vecchio, per esempio per nascondere un aggiornamento.

## Prove

- **Su Linux:** la finestra con tastiera e mouse e con archivi finti. Campi errati, chiave sbagliata, server spento, disco pieno, password errata, utente non amministratore, applicazione di un altro autore, dipendenza mancante, aggiornamento interrotto a metà, annullamento, sei installazioni di cui due in attesa, una non riuscita tra le altre, installazione senza password, testo al 200% nella finestra più piccola.
- **In QEMU, scenario `archivio`:** due applicazioni da 300 file si scaricano e si installano insieme, e una terza subito dopo.
- **In QEMU, scenario `rustystore`:** `mario` prova un server con un certificato sconosciuto, che viene rifiutato, aggiunge l'archivio pubblicato da un server di prova, sbaglia la password, installa un'applicazione con ciò che le serve, ne aggiorna un'altra, apre quella nuova e la trascina nel dock. `anna` non vede i suoi archivi. Ogni punto dello schermo si confronta con l'immagine attesa, poi Linux controlla il disco e il registro delle operazioni.

## Limiti attuali

- Con un indirizzo `http` chi osserva la rete vede che cosa si scarica. Con `https` vede solo il nome del server e quanti dati passano.
- Gli aggiornamenti si cercano solo quando la finestra è aperta, e nulla avvisa se ce ne sono.
- Non ci sono immagini, categorie o valutazioni: gli elenchi non le contengono.
- Al massimo otto archivi per utente.
- Un archivio nella rete locale non si può usare: servirebbe un altro permesso, che si chiede solo con `cargo nova desktop`.
- Le installazioni si fermano se si chiude RustyStore. Quelle in corso ricominciano da capo.
- Un pacchetto interrotto ricomincia da capo. Quelli già installati restano.
- Provato solo con un server di prova dentro QEMU, mai con uno in rete.
