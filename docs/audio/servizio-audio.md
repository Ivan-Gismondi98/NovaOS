# Servizio audio

Unisce i suoni dei programmi, ne regola il volume e concede il microfono. È l'unico programma che usa la [scheda audio](../drivers/schede-audio.md). Le scelte e i motivi sono nella decisione [0046](../decisions/0046-servizio-audio.md).

| Crate | Contenuto |
|---|---|
| `audio/nova-audio-protocol` | Messaggi tra programmi e servizio |
| `audio/nova-audio-core` | Unione dei suoni, volumi, effetti e permessi, senza accesso al sistema |
| `audio/nova-audio-service` | Il servizio |
| `audio/nova-audio-client` | Accesso dei programmi |

## Nel sistema completo

1. Se c'è una scheda adatta, o un controller USB a cui collegarne una, il programma iniziale avvia il suo driver e il servizio, che dichiara `dispositivo = audio`.
2. La sessione dell'utente riceve un canale con tutti i permessi, compreso il volume generale.
3. Per ogni applicazione la sessione ne chiede uno con `share` e conserva il numero ricevuto. L'applicazione può sempre riprodurre; può registrare solo con il permesso [`microfono`](../services/permessi.md).

I motivi sono nella decisione [0047](../decisions/0047-permessi-audio.md).

## Uso

| Richiesta | Effetto |
|---|---|
| `play` | Apre una porta per riprodurre |
| `record` | Apre una porta per registrare |
| `share` | Crea un canale per un altro programma, con i suoi permessi, e restituisce il numero con cui controllarlo |
| `set_volume`, `set_access`, `set_position`, `status` | Controllano un programma creato da chi chiama oppure, con `WHOLE`, l'audio di tutto il computer (`set_access` e `set_position` non accettano `WHOLE`) |
| `set_tone` | Regola bassi e acuti di tutto il computer |
| `set_role` | Dichiara che chi chiama è la voce del lettore dello schermo, oppure che si abbassa mentre lei parla |
| `devices` | Elenca i dispositivi, con il nome e che cosa fanno in questo momento |
| `choose` | Sceglie il dispositivo per riprodurre o per registrare |

Il suono ha il formato della scheda: 48000 campioni al secondo, due canali, 16 bit, in periodi da 5 millisecondi.

**Riprodurre.** `write` aggiunge un periodo e attende quando non c'è posto; `drain` attende che il servizio abbia preso tutto. Un programma in ritardo tace, senza fermare gli altri.

**Ritardo.** Il servizio prepara 20 millisecondi di suono in anticipo. Lui e il driver lavorano in tempo reale, quindi passano davanti ai programmi ordinari; un programma che suona no, e per non tacere deve scrivere in anticipo. `status`, con `WHOLE`, conta quante volte la scheda è rimasta senza suono per meno di 100 millisecondi. Le misure e i motivi sono nella decisione [0049](../decisions/0049-tempo-reale-per-l-audio.md).

**Registrare.** Tutti i programmi che registrano ricevono lo stesso suono. Chi non legge in tempo perde periodi interi.

**Fine della porta.** Quando il permesso viene tolto o il servizio si interrompe, le funzioni restituiscono `Closed`.

**Scelta del dispositivo.** Di norma decide il servizio, come descritto sotto. Chi controlla l'audio del computer può sceglierne uno, separatamente per l'uscita e per il microfono; il suono cambia dispositivo senza che i programmi debbano fare nulla, ma può perdere i 20 millisecondi già affidati a quello precedente. La scelta vale finché il dispositivo è collegato, poi torna quella automatica. Il nome viene dal dispositivo USB, quindi può essere sbagliato o mancare; le schede del computer non ne hanno. I motivi sono nella decisione [0187](../decisions/0187-scelta-del-dispositivo-audio.md).

**Schede.** Cuffie, casse e microfoni [USB](../drivers/usb.md#cuffie-casse-e-microfoni) si usano appena collegati, e quando si tolgono il suono torna alla scheda precedente: la scelta è nella decisione [0184](../decisions/0184-cuffie-e-casse-usb.md). Tra le schede del computer si usa la prima adatta. Se una si ferma si passa a un'altra, senza che i programmi debbano fare nulla. Se non ne resta nessuna, chi riproduce attende per un secondo che torni, come succede dopo una sospensione, poi continua in silenzio con gli stessi tempi; chi registra attende. Intanto il servizio chiede la scheda che manca. Il motivo è nella decisione [0048](../decisions/0048-cambio-di-scheda-audio.md).

## Volumi e permessi

- Il volume va da 0 a 100 ed è applicato al cubo: a 50 il suono si riduce a un ottavo. A 100 non viene modificato.
- Valgono insieme il volume del programma, quello di chi lo ha creato e quello generale.
- I permessi sono tre: riprodurre, registrare e controllare l'audio di tutto il computer. Un programma non può concedere ciò che non ha.
- Un programma controlla solo quelli che ha creato, direttamente o tramite altri; per ogni altro numero la risposta è la stessa, che esista o no.

## Effetti

- **Voce del lettore.** Mentre parla, i suoni di sistema scendono a un ottavo in 100 millisecondi, e risalgono mezzo secondo dopo l'ultima parola. I motivi sono nella decisione [0335](../decisions/0335-suoni-piu-bassi-mentre-parla-il-lettore.md).
- **Limite.** Se più suoni insieme superano il massimo, il volume scende in meno di un millisecondo e risale in circa un quarto di secondo. Un suono entro i limiti non cambia.
- **Toni.** Bassi, sotto circa 200 Hz, e acuti, sopra circa 4000 Hz, da -12 a +12 decibel. A zero il suono non cambia.
- **Posizione.** Da -100, tutto a sinistra, a 100. All'orecchio più lontano il suono arriva più debole e fino a 0,65 millisecondi dopo. Al centro non cambia. Gli spostamenti di un programma e di chi lo ha creato si sommano.

I motivi sono nella decisione [0051](../decisions/0051-effetti-audio.md).

## Sicurezza

- Le applicazioni non raggiungono mai il driver.
- Il microfono è acceso solo mentre un programma autorizzato registra. `status` indica se è in uso.
- Un contatore impossibile in una porta chiude solo quella porta; richieste errate vengono rifiutate.
- Al massimo 12 porte aperte, 4 per programma.

## Prove

Su Linux: messaggi, somme, limiti dei campioni, cambi graduali, volumi e permessi ereditati, limite, risposta dei toni alle varie frequenze, ritardo e attenuazione della posizione.

In QEMU, scenario `audio`, confrontando campione per campione il suono uscito:

- un brano a volume pieno esce identico, uno a volume 50 ridotto a un ottavo, uno senza volume non esce;
- due programmi suonano insieme, uno a sinistra e uno a destra, ed escono interi entrambi;
- un brano spostato a destra e con altri toni esce come calcolato su Linux dallo stesso codice;
- un brano suonato mentre parla la voce esce ridotto a un ottavo, e chi non controlla l'audio non può dichiararsi la voce;
- la scheda si ferma nel silenzio e riparte;
- due programmi registrano lo stesso suono; tolto il permesso il microfono si spegne e la scheda torna libera;
- una scheda si ferma mentre un programma suona: il programma continua in silenzio, poi con un'altra scheda, infine con quella tornata, sempre con la stessa porta;
- una pausa di 40 millisecondi viene contata tra le interruzioni;
- permessi, limiti delle porte, richieste errate e tentativi di controllare altri programmi;
- servizio interrotto mentre suona: il client lo viene a sapere e il servizio successivo riparte.

Per tutta la prova otto thread di altri programmi tengono occupati i due processori. Il registro riporta le interruzioni in due secondi di suono, senza un limite: dipendono dal computer che esegue la prova. Il file scritto da QEMU contiene solo ciò che è stato suonato, quindi dimostra contenuto e ordine, non l'assenza di pause.

Lo scenario `audio-usb` collega e toglie un paio di cuffie USB mentre un programma suona sempre con la stessa porta. Con le cuffie collegate si sceglie la scheda del computer, poi di nuovo la scelta automatica, e ogni brano deve uscire solo dal dispositivo giusto. Un programma che non controlla l'audio non può vedere i dispositivi né sceglierli.

Lo scenario `permessi` avvia un'applicazione nel sistema completo: riproduce sempre, registra soltanto con il permesso e non controlla l'audio degli altri.

## Limiti attuali

- Un solo dispositivo alla volta per direzione, uguale per tutti i programmi; un solo formato e nessuna conversione.
- La scelta del dispositivo non ha ancora un'interfaccia, e non si conserva quando lo si toglie o il servizio riparte.
- La posizione distingue solo sinistra e destra, non davanti, dietro, in alto e in basso.
- Tra i dispositivi collegati a computer acceso si riconoscono solo quelli USB. Nel sistema completo il ritorno di una scheda non è ancora provato: le prove usano gli stessi programmi, ma non il programma iniziale.
- Dopo il riavvio del servizio la sessione e le applicazioni già avviate restano senza audio.
- Volumi, toni e posizioni non si conservano, e manca l'interfaccia per sceglierli.
- I programmi scritti con la libreria standard usano `nova-audio-client`: la libreria non prevede funzioni per l'audio.
- Ritardo e interruzioni sono misurati solo in QEMU, non su hardware reale.
- Un programma che suona non può avere la priorità in tempo reale.
