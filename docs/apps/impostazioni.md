# Impostazioni

RustySettings, l'applicazione con cui si scelgono l'aspetto e i suoni di NOVA OS, e che cosa può usare ogni applicazione. Le scelte e i motivi sono nella [decisione 0104](../decisions/0104-rustysettings-e-applicazioni-del-sistema.md).

![Le Impostazioni di NOVA OS: pagina Aspetto in NOVA Pure e permessi di un'applicazione in NOVA Deep Blue, con il dock a sinistra](../design/prototipo/nova-os-impostazioni.jpg)

*Schermate reali in QEMU, affiancate. Le applicazioni nell'elenco dei permessi sono di prova.*

Si aprono dal launcher, dal menu dell'utente o con Sistema+I. Ogni scelta vale subito, per tutte le finestre aperte, e resta dopo il riavvio.

## Pagine

| Pagina | Contenuto |
|---|---|
| Aspetto | Modalità chiara, scura o automatica con i suoi orari; tema scuro; colore; contrasto; dimensione del testo; animazioni; trasparenza |
| Scrivania | Posizione e dimensione del dock, blocco automatico dello schermo |
| [Interazione e gesti](../design/NOVA_INTERACTION_SETTINGS.md) | Profilo, scorrimento naturale, tempo del doppio clic, operazione di ogni gesto con tre o quattro dita |
| Suoni | Volume e silenzio dei suoni di sistema, profilo, ogni evento con un interruttore e l'ascolto |
| Applicazioni e permessi | Per ogni applicazione installata, i permessi che chiede, il motivo e un interruttore |
| Account | Nome e tipo di utente, cambio della propria password; per un amministratore, gli altri utenti |
| Informazioni | Versione e architettura |

Aspetto, Scrivania e Suoni hanno un pulsante che riporta ai valori iniziali le sole scelte di quella pagina. Il campo Cerca, a sinistra, trova un'impostazione per nome o per argomento, per esempio «microfono» o «vista».

Accanto alla trasparenza la pagina mostra quanto tempo richiede un'immagine a schermo intero con e senza, misurato su quel computer, e che cosa ha deciso la scelta Auto.

![Le Impostazioni di NOVA OS in NOVA Cosmic con la trasparenza: dietro a finestra, barra e dock si intravede lo sfondo sfocato](../design/prototipo/nova-os-trasparenza.jpg)

*Schermata reale in QEMU. I tempi sono quelli della macchina virtuale, molto più lenta di un computer.*

Se una modifica non riesce, la pagina torna com'era e dice perché.

## Suoni

![Pagina Suoni: volume, silenzio, profili ed eventi in NOVA Pure, e testo al 150% in NOVA Deep Blue](../design/prototipo/nova-os-suoni.jpg)

Cambia le preferenze dei [suoni di sistema](../audio/suoni-di-sistema.md#preferenze), non musica e video.

- Accendere o spegnere un evento passa al profilo Personalizzato.
- Gli eventi che nessuna parte del sistema segnala ancora sono sotto «Non ancora in uso». Si possono già scegliere e ascoltare.
- L'altoparlante accanto a un evento ne fa sentire il suono, anche se è spento. In silenzio, o senza un'uscita audio, la pagina spiega perché non si sente.
- Tornare ai valori iniziali richiede una conferma.

I nomi degli eventi sono in `src/sounds.rs`: una prova li confronta con il catalogo dei suoni e con l'elenco ricevuto con i file. Quando un evento comincia a essere usato, lì va cambiato da `future` a `used`.

## Permessi

Un interruttore spento nega il permesso, uno acceso lo concede anche per le prossime sessioni. Vale dal prossimo avvio dell'applicazione. Se l'utente non ha ancora scelto, la pagina lo scrive. Alcuni permessi, che il [servizio dei permessi](../services/permessi.md) concede al massimo per una sessione, da qui non si possono accendere.

## Account

![Pagina Account delle Impostazioni: la password attuale è errata, poi il cambio riesce](../design/prototipo/nova-os-account.jpg)

*Schermate reali in QEMU, affiancate.*

Per cambiare la password servono quella attuale e, due volte, quella nuova. Dopo troppi tentativi errati la pagina dice quanto attendere. La controlla il [servizio delle identità](../services/identita.md), che ne conserva solo un'impronta Argon2id. Chi entra come ospite non ha una password.

![Gestione degli altri utenti: un nuovo utente amministratore, e la domanda prima di eliminarne uno](../design/prototipo/nova-os-utenti.jpg)

*Schermate reali in QEMU, affiancate.*

Un amministratore, riscrivendo la propria password, può creare ed eliminare gli altri utenti, cambiarne il tipo e sostituirne la password. Dopo 5 minuti, o cambiando pagina, va riscritta. Resta sempre almeno un amministratore. Le scelte sono nella [decisione 0150](../decisions/0150-pagina-dell-account.md).

## Diritti

È un'[applicazione del sistema](gestore-delle-applicazioni.md#applicazioni-del-sistema), isolata come le altre. In più riceve:

- l'ingresso alle [preferenze](../services/preferenze.md) dell'utente che la usa;
- un canale verso il gestore delle applicazioni, che accetta solo di valutare e scegliere i permessi;
- un canale verso i suoni di sistema, che cambia le preferenze e fa ascoltare un suono, ma non segnala eventi;
- il canale della sessione verso il servizio delle identità, con cui cambia la password di chi la usa;
- in sola lettura, l'elenco delle applicazioni installate.

Non può avviare o fermare un'applicazione, né leggere preferenze e permessi di un altro utente. Per gestire gli altri utenti serve la password di un amministratore, controllata dal servizio delle identità.

## Aggiungere una pagina

| File di `graphics/rusty-settings` | Che cosa aggiungere |
|---|---|
| `src/pages.rs` | La voce di `Page` e il suo contenuto |
| `src/search.rs` | Come trovarla |
| `src/services.rs`, `src/system.rs` | Ciò che chiede al sistema |

Un nuovo servizio va consegnato anche dal gestore, in `give_settings` di `applications/nova-app-manager`.

## Prove

Su Linux: ogni scelta salvata una volta sola, ritorno ai valori iniziali di una sola pagina, colore errato, modifica rifiutata, servizio assente, permessi, suoni, conferma prima di ripristinarli, ricerca, costo della trasparenza, cambio della password, testo al 200% nella finestra più piccola.

In QEMU, scenario `impostazioni`, con la vera sessione e la vera applicazione, confrontando ogni punto dello schermo con l'immagine attesa:

- `mario`, con il mouse: passa da NOVA Pure a NOVA Deep Blue, sceglie un colore, sposta il dock, concede un permesso e ne nega un altro, crea un utente e ne elimina uno, cerca una pagina, copia un testo e lo incolla nel launcher;
- `anna`, da NOVA Cosmic con la trasparenza accesa: apre le Impostazioni e cambia pagina con la tastiera, porta il dock in basso, sbaglia la password e poi la cambia;
- la scelta Auto di `mario` parte da una misura; i tempi mostrati sono l'unica parte dello schermo che non si confronta;
- dopo lo spegnimento, sul disco ci sono le scelte di ciascuno e, nel registro, i due tentativi di `anna`.

Nello scenario `impostazioni-suoni`, con due schede audio virtuali:

- `mario`, con il mouse e la rotellina, porta il volume a 50, sceglie Completo, spegne un evento e ne ascolta un altro;
- `anna` trova la pagina cercandola con la tastiera, sceglie Silenzioso e ascolta un suono, che si sente comunque;
- `luca`, con il tocco e il testo al 150%, mette tutto in silenzio, prova ad ascoltare e spegne il computer;
- i due suoni ascoltati escono dalla scheda per intero, al volume scelto, poi non esce più nulla. Sul disco restano le scelte di ciascuno.

## Limiti attuali

- Mancano volume generale e dispositivi audio, schermi, rete ed energia: arrivano con i rispettivi servizi.
- Le scorciatoie da tastiera non si possono ancora cambiare.
- I permessi di un'applicazione aperta cambiano solo al suo prossimo avvio.
