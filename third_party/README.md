# Componenti di terze parti modificati

Qui si conservano solo i componenti che NOVA OS ha dovuto correggere o adattare. Le altre arrivano da crates.io, senza modifiche. Licenze e fonti sono nell'[inventario](../LICENSES/README.md).

| Componente | Versione | Origine | Modifiche |
|---|---|---|---|
| `rsext4` | 0.9.2 | [crates.io](https://crates.io/crates/rsext4/0.9.2), Apache-2.0 | [`rsext4-0001`](patches/rsext4-0001-conteggio-blocchi-cartelle.patch), [`rsext4-0002`](patches/rsext4-0002-riuso-dei-blocchi.patch), [`rsext4-0003`](patches/rsext4-0003-ordine-del-ripristino.patch), [`rsext4-0004`](patches/rsext4-0004-chiusura.patch), [`rsext4-0005`](patches/rsext4-0005-immagini-superate.patch), [`rsext4-0006`](patches/rsext4-0006-estensioni-alterate.patch), [`rsext4-0007`](patches/rsext4-0007-spazio-dei-file-incompleti.patch), [`rsext4-0008`](patches/rsext4-0008-memoria-delle-eliminazioni.patch), [`rsext4-0009`](patches/rsext4-0009-memoria-delle-modifiche.patch), [`rsext4-0010`](patches/rsext4-0010-mappa-degli-inode.patch), [`rsext4-0011`](patches/rsext4-0011-memoria-dell-apertura.patch), [`rsext4-0012`](patches/rsext4-0012-crc-su-arm64.patch) e [`rsext4-0013`](patches/rsext4-0013-blocchi-liberati-insieme.patch); tolti esempi e test, che non servono alla compilazione |
| `hexyl` | 0.17.0 | [crates.io](https://crates.io/crates/hexyl/0.17.0), MIT OR Apache-2.0 | [`hexyl-0001`](patches/hexyl-0001-nova-os.patch); tolti esempi, prove e materiale della documentazione; librerie aggiornate |
| `brush-core` | 0.6.0 | [crates.io](https://crates.io/crates/brush-core/0.6.0), MIT | [`brush-core-0001`](patches/brush-core-0001-nova-os.patch), [`-0002`](patches/brush-core-0002-uso-dal-vivo.patch), [`-0003`](patches/brush-core-0003-applicazioni.patch); tolti esempi e prove |
| `brush-builtins` | 0.3.0 | [crates.io](https://crates.io/crates/brush-builtins/0.3.0), MIT | [`brush-builtins-0001`](patches/brush-builtins-0001-nova-os.patch); tolte le prove |
| `argon2` | 0.6.0 | [crates.io](https://crates.io/crates/argon2/0.6.0), MIT OR Apache-2.0 | [`argon2-0001`](patches/argon2-0001-senza-sse2.patch); tolti i test, che richiedono altre librerie |
| `gotatun-crypto` | 0.1.0 | [crates.io](https://crates.io/crates/gotatun-crypto/0.1.0), MPL-2.0 | [`gotatun-crypto-0001`](patches/gotatun-crypto-0001-motore-in-rust.patch); aggiunto il testo della licenza |
| `gotatun-noise` | 0.1.0 | [crates.io](https://crates.io/crates/gotatun-noise/0.1.0), MPL-2.0 | [`gotatun-noise-0001`](patches/gotatun-noise-0001-nova-os.patch), [`gotatun-noise-0002`](patches/gotatun-noise-0002-orologio-indietro.patch); aggiunto il testo della licenza |
| `smoltcp` | 0.14.0 | [crates.io](https://crates.io/crates/smoltcp/0.14.0), 0BSD | [`smoltcp-0001`](patches/smoltcp-0001-numeri-imprevedibili.patch), [`smoltcp-0002`](patches/smoltcp-0002-messaggi-in-attesa.patch), [`smoltcp-0003`](patches/smoltcp-0003-indirizzi-ipv6.patch), [`smoltcp-0004`](patches/smoltcp-0004-questo-computer.patch), [`smoltcp-0005`](patches/smoltcp-0005-cavo-ricollegato.patch), [`smoltcp-0006`](patches/smoltcp-0006-traduttori-ipv6.patch), [`smoltcp-0007`](patches/smoltcp-0007-finestra-superata.patch), [`smoltcp-0008`](patches/smoltcp-0008-server-dhcp-senza-indirizzo.patch), [`smoltcp-0009`](patches/smoltcp-0009-reti-in-un-tunnel.patch) e [`smoltcp-0010`](patches/smoltcp-0010-computer-lontani.patch); tolti esempi, prove separate e misure |
| `servo-net` | 0.9.0 | [crates.io](https://crates.io/crates/servo-net/0.9.0), MPL-2.0 | [`servo-net-0001`](patches/servo-net-0001-connessioni-e-cookie.patch); tolte le prove, aggiunto il testo della licenza. Serve solo al motore di NOVA Browser |
| `servo-layout` | 0.9.0 | [crates.io](https://crates.io/crates/servo-layout/0.9.0), MPL-2.0 | [`servo-layout-0001`](patches/servo-layout-0001-icone-e-righe.patch); tolte le prove, aggiunto il testo della licenza. Serve solo al motore di NOVA Browser |
| `servo-script` | 0.9.0 | [crates.io](https://crates.io/crates/servo-script/0.9.0), MPL-2.0 | [`servo-script-0001`](patches/servo-script-0001-fogli-e-icone.patch). Pesa 14 MB: nel repository c'è solo la modifica, e `cargo nova engine` la applica a una copia. Serve solo al motore di NOVA Browser |
| Libreria standard di Rust | 1.100.1 | Componente `rust-src` della toolchain, MIT OR Apache-2.0 | [Supporto di NOVA OS](rust-std/README.md); nel repository ci sono solo le modifiche |

## `rsext4-0001`: conteggio dei blocchi delle cartelle

Quando una cartella con indice cresce, `append_directory_block` calcola il nuovo numero di blocchi prima di aggiornare l'albero delle estensioni e lo scrive dopo. I blocchi che l'albero aggiunge nel frattempo non vengono contati e `e2fsck` segnala un errore. I dati restano leggibili.

La correzione scrive il conteggio prima dell'aggiornamento, come fa già l'altra funzione che allunga le cartelle, in `dir/insert.rs`. Senza, la prova `large_directories_are_listed_completely` fallisce.

Gli autori hanno già corretto il difetto allo stesso modo nel [ramo di sviluppo](https://github.com/rcore-os/tgoskits/blob/dev/fs/rsext4/src/hashtree/mutation.rs) della versione 0.10.0, non ancora pubblicata il 26 dicembre 2026. La modifica si potrà togliere passando a quella versione.

## `rsext4-0002`: riuso dei blocchi eliminati

Eliminare un file o una cartella rende subito liberi i suoi blocchi in memoria, ma sul disco l'eliminazione vale solo quando il registro la conclude. La libreria poteva scrivere nel frattempo un nuovo file negli stessi blocchi: dopo un'interruzione ricompariva la vecchia cartella, con dentro i dati del nuovo file. NOVA OS non riusciva più ad avviarsi.

La modifica rimanda il riuso alla conclusione, come fa Linux. Lo spazio risulta libero subito, quindi un'operazione può non trovarne: `nova-filesystem` in quel caso conclude le modifiche e riprova.

## `rsext4-0003`: ordine del ripristino

Dopo aver completato le modifiche interrotte, la libreria svuotava il registro senza attendere che fossero permanenti sul disco. Uno spegnimento durante l'avvio poteva perderle. La modifica attende prima lo svuotamento del disco.

Senza una di queste due correzioni la prova `moved_directories_survive_interruptions` fallisce. Il 26 dicembre 2026 il ramo di sviluppo degli autori aveva ancora entrambi i difetti. Si potrebbero segnalare: lo decide il responsabile del progetto.

## `rsext4-0004`: ordine della chiusura

Alla chiusura la libreria indicava che il registro non serviva più prima di aver riportato al loro posto le ultime modifiche. Un'interruzione in quel momento le faceva ignorare all'avvio successivo, anche se erano già permanenti nel registro. La modifica le riporta tutte, svuota il registro e solo dopo segna il disco come chiuso, come fa Linux.

Senza, la prova `interrupted_closing_keeps_changes` fallisce. Lo stesso ordine errato resta nel passaggio a sola lettura di un disco in uso, che NOVA OS non adopera. Non è stato controllato se gli autori lo abbiano già corretto.

## `rsext4-0005`: memoria del registro

Dopo ogni salvataggio la libreria conservava in memoria una copia di ogni blocco modificato, finché il registro sul disco non era pieno: fino a diversi MiB, anche se si modificava sempre lo stesso file. Il servizio dei file esauriva la propria memoria e il sistema ripartiva.

La modifica scarta le copie superate da una più recente, che nessuno leggeva o scriveva più. Le scritture sul disco e il loro ordine non cambiano. Senza, la prova `saved_changes_do_not_accumulate_in_memory` fallisce.

## `rsext4-0006`: estensioni alterate

Un file ext4 elenca le parti del disco che occupa. Se un disco alterato ne contiene due sovrapposte, fuori ordine o oltre la dimensione massima, la lettura superava lo spazio previsto e si interrompeva, fermando il servizio dei file. Ora risponde che il disco è danneggiato. Il difetto è stato trovato dalle [prove con dati alterati](../docs/development/prove-con-dati-alterati.md), che conservano il caso.

## `rsext4-0007`: spazio dei file incompleti

Prima di scrivere, la libreria riserva i blocchi del file. Se il disco è pieno la scrittura non riesce, ma i blocchi già riservati restano al file. Eliminandolo venivano liberati solo quelli con un contenuto: gli altri restavano occupati per sempre, senza appartenere a nessuno, finché un controllo del disco non li recuperava. I dati degli altri file non erano in pericolo.

La modifica li libera tutti. Senza, la prova `a_file_that_does_not_fit_leaves_nothing_behind` fallisce. Il difetto è stato trovato copiando i file recuperati su un disco troppo piccolo.

## `rsext4-0008`: memoria per eliminare un file

Per eliminare un file la libreria elencava in memoria ogni suo blocco: con un file di 640 MB servivano 3 MB. Il servizio dei file finiva la memoria e si fermava, e nessun programma poteva più salvare nulla fino al riavvio.

La modifica elenca le parti contigue invece dei singoli blocchi. Senza, la prova `deleting_a_large_file_needs_little_memory` fallisce.

## `rsext4-0009`: memoria delle modifiche salvate

Dopo un salvataggio la libreria conservava in memoria ogni blocco modificato finché il registro sul disco non era pieno. Il registro cresce con il disco: con 9 GiB, installare un'applicazione da quasi 4000 file esauriva la memoria del servizio dei file. [`rsext4-0005`](#rsext4-0005-memoria-del-registro) scarta le copie superate, ma qui i blocchi sono tutti diversi.

La modifica riporta al loro posto i blocchi più vecchi appena quelli conservati superano 256, cioè 1 MiB, con lo stesso ordine di scritture usato quando il registro è pieno. Aggiunge anche `uncommitted_blocks`, con cui chi usa la libreria sa quanti blocchi attendono il prossimo salvataggio. Senza, la prova `installation` di `storage/nova-filesystem` fallisce.

## `rsext4-0010`: mappa degli inode

Ogni gruppo del disco ha una mappa degli inode occupati, più grande del necessario: i bit oltre l'ultimo inode devono essere a uno. Usando per la prima volta un gruppo la libreria li lasciava a zero. Nessun dato era in pericolo, ma il controllo del disco di Linux lo segnalava come errore.

La modifica li imposta come fa Linux. Senza, la stessa prova fallisce nel controllo con `e2fsck`. Non è stato controllato se gli autori abbiano già corretto i due difetti.

## `rsext4-0011`: memoria per aprire un disco grande

Aprendo un disco la libreria elencava in memoria ogni blocco del registro delle modifiche, più volte. Linux lo crea lungo 1 GiB sui dischi da 128 GiB in su: servivano oltre 14 MB, più di quanti ne ha il servizio dei file, che quindi si fermava prima di aprire il disco.

La modifica costruisce un solo elenco, a partire dai pochi tratti di blocchi vicini in cui il registro è diviso, e non lo copia. Per un disco da 1 TiB bastano 4,5 MB, o 6,6 se l'uso precedente si è interrotto. Senza, falliscono la prova `opening_a_large_disk_needs_little_memory` di `storage/nova-filesystem` e lo scenario `copie`. Non è stato controllato se gli autori abbiano già corretto il difetto.

## `rsext4-0012`: somme di controllo su ARM64

Su ARM64 la libreria legge un registro del processore per sapere se può calcolare le somme di controllo con istruzioni apposite. Un programma non può leggerlo: Linux simula la lettura, NOVA OS ferma il programma.

La modifica legge il registro solo su Linux. Altrove usa il calcolo ordinario, più lento e con lo stesso risultato. Senza, lo scenario `arm64-file` fallisce.

## `rsext4-0013`: blocchi liberati insieme

Per ogni blocco di un file accorciato o eliminato la libreria controllava e ricalcolava la somma di controllo di tutta la mappa del suo gruppo, 4 KiB alla volta. Con un file da 500 MB erano 128.000 blocchi, quindi circa un gigabyte da sommare. In QEMU senza KVM il servizio dei file restava fermo per dieci secondi, e con lui ogni programma che lo stava usando.

La modifica libera insieme i blocchi vicini dello stesso gruppo, con un solo controllo e una sola somma. Su Linux svuotare quel file passa da 146 a 1,6 millisecondi. La prova `a_file_across_groups_gives_back_its_space` di `storage/nova-filesystem` controlla con `e2fsck` un file che attraversa più gruppi. Non è stato controllato se gli autori abbiano già corretto il difetto.

## `argon2-0001`: programmi senza registri vettoriali

`argon2` compila sempre, su x86, una parte in AVX2 da scegliere durante l'esecuzione. I programmi di NOVA OS non usano registri vettoriali e il compilatore avvisa che in futuro rifiuterà quella parte.

La modifica la include solo quando il sistema di destinazione usa SSE2, come fa Linux. Il calcolo non cambia: una prova in `services/nova-accounts` lo confronta con un risultato di riferimento.

## `smoltcp-0001`: numeri imprevedibili

`smoltcp` sceglie i numeri iniziali TCP, e i numeri e le porte delle domande DNS, con una formula veloce ma prevedibile: chi osserva qualche connessione può calcolare i numeri successivi e falsificare le risposte DNS senza trovarsi sul percorso.

La modifica usa ChaCha20, con 32 byte casuali forniti da chi usa la libreria. Il motivo è nella decisione [0038](../docs/decisions/0038-nomi-di-rete.md).

## `smoltcp-0002`: messaggi UDP in attesa

`smoltcp` cerca per sempre un computer della rete locale che non risponde, e intanto trattiene tutti i messaggi della stessa porta UDP. La modifica permette a chi la usa di conoscere il destinatario del prossimo messaggio e di scartarlo. Il motivo è nella decisione [0040](../docs/decisions/0040-messaggi-udp.md).

## `smoltcp-0003`: indirizzi IPv6

- L'indirizzo conteneva quello della scheda, che permette di riconoscere il computer su ogni rete. Ora chi usa la libreria può fornire un'altra parte finale.
- Un annuncio con una rete di oltre 128 bit, o con indirizzi non assegnabili a un computer, interrompeva il programma. Chiunque sulla stessa rete poteva inviarlo.
- Senza router IPv6 la libreria chiedeva di essere richiamata subito, per sempre.
- Quando IPv6 non aveva scadenze si perdevano anche quelle di TCP e DHCP.

Gli ultimi tre sono difetti che si potrebbero segnalare agli autori: lo decide il responsabile del progetto. Il contesto è nella decisione [0041](../docs/decisions/0041-ipv6.md).

## `smoltcp-0004`: pacchetti per questo stesso computer

Con una scheda Ethernet `smoltcp` cerca sulla rete anche chi ha un indirizzo del computer stesso, e non lo trova mai. La modifica indirizza quei pacchetti alla scheda del computer, così chi la usa li riconosce e li restituisce, e mantiene aperte le connessioni con `::1`. Il motivo è nella decisione [0042](../docs/decisions/0042-collegamenti-locali.md).

Corregge anche un difetto: una richiesta di connessione ripetuta poteva essere presa da chi era ancora in attesa sulla stessa porta, che poi riceveva i pacchetti della connessione già aperta e la interrompeva. Chiunque poteva provocarlo falsificando il mittente.

Con l'opzione `any_ip`, che risponde per qualunque indirizzo, nessun indirizzo si considera del computer stesso solo per questo. La usa la rete simulata delle prove; NOVA OS no.

## `smoltcp-0005`: cavo ricollegato

La libreria non prevede che la scheda passi a un'altra rete. La modifica permette a chi la usa di farle dimenticare i vicini e cercare di nuovo i router IPv6, con un tempo massimo entro cui confermare gli indirizzi. Il motivo è nella decisione [0043](../docs/decisions/0043-cavo-di-rete.md).

## `smoltcp-0006`: traduttori dei nomi indicati dai router IPv6

La libreria ignorava i traduttori dei nomi negli annunci dei router (RFC 8106), quindi una rete con il solo IPv6 non aveva nomi. La modifica li legge, ne conserva al massimo tre finché sono validi e li rende noti a chi la usa.

## `smoltcp-0007`: più dati di quelli annunciati

Chi riceve annuncia quanti dati può ancora accettare. `smoltcp` ne accetta anche qualcuno in più, se c'è spazio, ma poi calcolava una differenza negativa e si interrompeva, in due punti diversi. **Un computer remoto con una connessione aperta poteva così fermare la rete di NOVA OS.** Ora lo spazio annunciato diventa zero. Il difetto è stato trovato dalle [prove con dati alterati](../docs/development/prove-con-dati-alterati.md), che conservano i due casi.

## `smoltcp-0008`: server DHCP senza indirizzo

Un'offerta DHCP inviata dall'indirizzo `0.0.0.0` veniva accettata. Al momento di rinnovarla la libreria scriveva a quell'indirizzo e si interrompeva: **chiunque nella rete locale poteva così fermare la rete di NOVA OS.** Ora le risposte senza un mittente valido si ignorano. Trovato dalle stesse prove.

## `smoltcp-0009`: reti raggiunte attraverso un tunnel

`smoltcp` sceglie dove inviare un pacchetto guardando solo la rete locale e il router. Con la modifica l'interfaccia può avere anche un tunnel, cioè reti, indirizzi propri e dimensione massima dei pacchetti: ciò che è diretto lì esce con una destinazione Ethernet riservata, mai assegnata a una scheda, e chi usa la libreria lo riconosce e lo cifra. Gli indirizzi del tunnel non si rivelano a chi li cerca sul cavo. DHCP, ricerca dei vicini e i messaggi già cifrati continuano a usare la scheda. La usa la [VPN](../docs/network/vpn-wireguard.md).

## `smoltcp-0010`: computer lontani

Le file dei dati di una connessione avevano una dimensione fissa, e con un computer lontano poche decine di KB per viaggio la rendono lenta. Con la modifica possono crescere a connessione aperta, senza perdere i dati già arrivati fuori ordine, e chi usa la libreria conosce il tempo di viaggio. All'inizio l'invio accelera in base ai byte confermati, come nella [RFC 3465](https://www.rfc-editor.org/rfc/rfc3465), e non al numero di conferme: `smoltcp` ne manda una sola per molti pacchetti. Quando crescere è nella decisione [0402](../docs/decisions/0402-connessioni-con-computer-lontani.md).

## `gotatun-crypto-0001`: cifratura in Rust

La libreria affida ChaCha20-Poly1305 a `aws-lc-rs` o a `ring`, che contengono C e assembly. La modifica usa `chacha20poly1305`, già presente nel sistema, dietro la stessa interfaccia. Contiene solo il collegamento, nessun algoritmo, e tre prove con i dati di RFC 8439. Il motivo è nella decisione [0197](../docs/decisions/0197-protocollo-wireguard.md).

## `gotatun-noise-0001`: supporto di NOVA OS

Toglie la scelta tra le due librerie di prima e le dipendenze per i browser. Su NOVA OS usa l'orologio della libreria standard, come fa già su Windows.

## `gotatun-noise-0002`: orologio riportato indietro

Ogni richiesta di collegamento contiene l'ora, e il server rifiuta quelle meno recenti dell'ultima accettata. Se l'orologio del computer torna indietro non ci si può più collegare. La modifica permette di leggere l'ora della prossima richiesta e di farla avanzare fino a quella già usata. Non cambia la cifratura.

## `brush-core-0001`: supporto di NOVA OS

brush separa già il codice di ogni sistema: la modifica aggiunge quello di NOVA OS, quasi tutto ripreso dalle parti che il progetto usa per i sistemi senza segnali né terminale.

- `/dev/null` esiste solo dentro la shell, come flusso che scarta tutto ed è sempre vuoto.
- Il numero del processo, `$$`, dà un errore: un programma di NOVA OS non conosce il proprio. `BASHPID` non è definita.
- I comandi li avvia `terminal/nova-brush`, con la sola libreria standard.

Nulla è stato inviato agli autori: lo decide il responsabile del progetto. Le differenze rispetto a bash che non dipendono da NOVA OS non sono corrette qui, ma [elencate](../docs/apps/shell.md#differenze-da-bash).

## `brush-core-0002`: uso dal vivo

- Chi avvia i comandi può dire che l'utente ha premuto Ctrl+C: la shell abbandona ciò che sta eseguendo, cicli compresi, con il codice 130 e senza un messaggio.
- Un flusso della shell può dichiararsi un terminale, così `[ -t 0 ]` risponde il vero.

## `brush-core-0003`: applicazioni

Un nome che non è un comando arriva a chi avvia i programmi, che può riconoscerlo: `terminal/nova-brush` lo cerca tra le applicazioni installate. Di suo non riconosce nulla, e la shell si comporta come prima.

## `brush-builtins-0001`: supporto di NOVA OS

Rende disponibile `printf` e sceglie le funzioni di `tokio` adatte.

## `hexyl-0001`: supporto di NOVA OS

`hexyl` mostra il contenuto di un file in esadecimale. È il primo programma di terze parti per NOVA OS.

- Per sapere se un file permette di spostarsi, l'originale confronta un codice di errore di Unix. La modifica usa l'errore equivalente della libreria standard, valido su ogni sistema.
- Senza quel confronto la libreria `libc` non serve più ed è stata tolta.

`Cargo.lock` contiene versioni più recenti dell'originale: la vecchia `terminal_size` non si compila su sistemi diversi da Unix e Windows.

Limiti su NOVA OS: la larghezza del terminale non è nota, quindi vale 80 colonne.

## Aggiornare un componente

1. Copiare `src`, `Cargo.toml`, licenza, README e registro delle modifiche della nuova versione.
2. Applicare le correzioni in `patches/` ancora necessarie: `patch -p1 < ../patches/<file>` dalla cartella del componente.
3. Eseguire `cargo nova check`.
4. Cercare il componente tra le [vulnerabilità note](https://rustsec.org/advisories/): `cargo nova dependencies` non riconosce le copie modificate.
5. Se non serve più nessuna correzione, eliminare la copia e la voce in `[patch.crates-io]`.

Per un programma, aggiornare anche il suo `Cargo.lock` ed eseguire `cargo nova run --scenario std`.

## `servo-net-0001`: connessioni e cookie

`servo-net` è la parte di Servo che usa la rete. Nel motore di NOVA Browser la rete non c'è: le connessioni le apre e le cifra il browser. Le modifiche sono in `nova.rs` e nei punti che lo usano.

- `connector.rs` e `websocket_loader.rs` chiedono ogni connessione a chi usa la libreria, invece di aprirla.
- `cookie_storage.rs`, `http_loader.rs` e `websocket_loader.rs` accettano e mandano cookie solo per il sito mostrato nella scheda da cui parte la richiesta.
- `http_loader.rs` ripete su un'altra connessione una richiesta di sola lettura rimasta senza risposta, o che il server chiede di mandare altrove, tranne quando l'utente ha fermato la pagina.
- `http_loader.rs` consegna a chi usa la libreria i file da salvare, invece di mostrarli come pagine.
- `fetch/methods.rs` e `resource_thread.rs` avvisano quando una pagina intera non arriva, anche dopo un reindirizzamento.
- `cookie_storage.rs` avvisa quando i cookie cambiano, e `nova.rs` li consegna, li rimette e sostituisce quelli di un sito: chi usa la libreria li può conservare. Con la data di nascita completa, altrimenti cambierebbe l'ordine in cui partono.
- `nova.rs` accetta che una pagina sia dichiarata come arrivata da un collegamento di un altro sito: i cookie `SameSite=Strict` non partono.
- `image_cache.rs` segnala a `servo-layout` le immagini SVG senza misure proprie, e conserva un disegno finché lo usa almeno un elemento: prima, togliendo un'icona dalla pagina sparivano tutte quelle uguali.
- `http_loader.rs` non conserva audio e video, che possono essere più grandi della memoria, e di una pagina fatta solo da un film non scarica il contenuto: il lettore lo chiede a parte.
- `request_interceptor.rs` consegna l'indirizzo attuale di una richiesta, non quello prima dei reindirizzamenti.

I motivi sono nelle decisioni [0238](../docs/decisions/0238-siti-veri.md), [0300](../docs/decisions/0300-schede-e-impostazioni-del-browser.md), [0302](../docs/decisions/0302-connessioni-dei-siti.md), [0304](../docs/decisions/0304-scaricare-i-file.md), [0305](../docs/decisions/0305-uso-quotidiano-del-browser.md), [0307](../docs/decisions/0307-icone-da-altri-file.md) , [0309](../docs/decisions/0309-conservare-i-cookie.md), [0324](../docs/decisions/0324-audio-e-video.md) e [0371](../docs/decisions/0371-un-motore-per-ogni-sito.md).

## `servo-layout-0001`: icone, righe strette ed elenchi

`servo-layout` è la parte di Servo che decide dove va ogni elemento di una pagina.

- Un'icona `<svg>` scritta nella pagina si disegna da una copia, che non conosceva i fogli di stile: molte icone erano nere o invisibili. `svg_style.rs` scrive nella copia i valori già calcolati di colori, tratti, visibilità e opacità, e `traversal.rs` la rifà quando cambiano. Toglie anche gli attributi scritti due volte, per cui la copia era rifiutata, legge i colori presi dalle variabili della pagina e aggiunge le misure e gli elementi che `<use xlink:href>` prende dal resto della pagina.
- `counters.rs` calcola i contatori del CSS e i numeri degli elenchi, che erano sempre zero. `lists.rs` e `dom_traversal.rs` li scrivono.
- `display_list/painted_text.rs` disegna il testo sfumato, `display_list/mask.rs` le icone ritagliate da un'immagine e `display_list/ellipsis.rs` i puntini di un testo che non ci sta. Le proprietà CSS che servono si accendono in `layout_impl.rs`.
- `relative_selectors.rs` ricalcola gli elementi con una regola `:has()` quando cambia ciò che contengono.
- `replaced.rs` tratta come sole proporzioni quelle di un'immagine SVG senza misure: la segnala `image_cache.rs` di `servo-net`.
- `flexbox/layout.rs` calcola la larghezza minima di una riga che non va a capo come somma di quelle degli elementi, non come la più grande.

I motivi sono nelle decisioni [0239](../docs/decisions/0239-memoria-e-resa-di-nova-browser.md) e [0301](../docs/decisions/0301-resa-dei-siti.md). I casi non corretti sono nei [limiti del browser](../docs/browser/nova-browser.md#limiti).

## `servo-script-0001`: fogli di stile annunciati e icone

Un sito può accettare solo i fogli di stile che annuncia con una parola scelta ogni volta, ripetuta nell'attributo `nonce`. Servo non riportava la parola nella richiesta, e bloccava anche i fogli annunciati: il sito restava senza stile. La modifica la riporta. Un foglio senza la parola giusta resta bloccato.

Un sito può anche tenere le icone in un file SVG e richiamarle con `<use>`. Servo capisce solo quelle scritte nella pagina. `external_use.rs` legge il file, solo dallo stesso sito, e copia nel disegno le parti richieste. Le icone dentro a un componente si cercano nel suo albero. Dalla copia del disegno, che è in XML, si tolgono commenti e attributi che XML rifiuta: prima bastava un `xmlns` ripetuto per non vedere l'icona. Scelte e limiti: [decisione 0307](../docs/decisions/0307-icone-da-altri-file.md).

Quando arrivano molti messaggi insieme, per esempio cento foto dalla copia sul computer, Servo ridisegnava la pagina solo dopo l'ultimo. Ora lo fa anche nel mezzo. Un riquadro che nasce mentre la pagina intorno sparisce non ferma più il motore.

Nei browser `document.all` esiste, ma dice di essere `undefined`: può farlo solo una classe del motore di JavaScript. Quando il programma del browser aggiunge `document.all`, `userscripts.rs` lo mette dietro a un oggetto di quella classe, prima dei programmi della pagina. Vedere la [decisione 0308](../docs/decisions/0308-funzioni-mancanti.md).

Un video con il suono parte da solo soltanto dopo un clic o un tasto nella pagina: Servo lo lasciava partire sempre. Un video finito, inoltre, riparte se si torna indietro. Tra i comandi che Servo disegna sul video, la barra del tempo e quella del volume ora si spostano con il mouse; il pulsante dello schermo intero, che non faceva nulla, non c'è più. `offsetX` e `offsetY` dicevano il punto nella finestra invece che nell'elemento, e nelle barre del tempo di molti siti si finiva nel punto sbagliato: ora sono giusti. Vedere la [decisione 0324](../docs/decisions/0324-audio-e-video.md).

Un video che resta senza dati ora lo dice alla pagina con l'evento `waiting`: Servo controllava l'errore al contrario, e non lo mandava mai. Inoltre Servo fermava un video quando la pagina chiamava `play` mentre già andava, come fa YouTube dopo ogni salto: ora continua. Lo fermava anche appena il tempo raggiungeva la durata, e a volte la pagina non sapeva che era finito: ora la fine la dice il lettore.

Quando una pagina porta a un altro sito, NOVA Browser la può aprire in un altro motore, tranne se una finestra aperta da lei conta di parlarle: `nova.rs` dice se una scheda è libera di spostarsi. Vedere la [decisione 0371](../docs/decisions/0371-un-motore-per-ogni-sito.md).

In un riquadro modificabile che non è un campo, come quello in cui molti siti fanno scrivere i messaggi, Ctrl+V non faceva nulla se il sito non se ne occupava da sé: Servo non lo faceva ancora. Ora il testo entra dov'è il cursore.

`performance.timeOrigin` e `performance.timing` danno alla pagina la data vera: Servo dava il tempo dall'accensione del computer, e zero per l'inizio della navigazione. I momenti che Servo non registra, come l'invio della richiesta, prendono il più vicino tra quelli noti.

I programmi che il browser aggiunge a ogni pagina partono solo nei documenti mostrati. Servo li faceva ripartire, nella finestra della pagina, per ogni documento preparato con `DOMParser` e simili: in una pagina di Wikimedia 98 volte.

Un disegno SVG si ridisegna anche quando cambia qualcosa al suo interno: Servo se ne accorgeva solo se cambiava l'elemento `svg` o un suo figlio diretto. Il pulsante di YouTube restava per questo sempre su ▶.

`nova.rs` permette al motore di aggiungere funzioni proprie alla pagina, prima dei suoi programmi: così i siti possono [consegnare un film a tratti](../docs/decisions/0325-film-a-tratti.md). Per questo il motore si compila solo con la modifica, cioè con `cargo nova engine`.

Lo stesso file aggiunge [WebAssembly](../docs/decisions/0329-webassembly.md) anche ai programmi in secondo piano. In `script_thread.rs` le pagine dentro ad altre pagine ricevono ciò che il browser aggiunge alle altre: Servo le lasciava senza.
