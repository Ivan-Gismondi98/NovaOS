# 0238 — Siti veri in NOVA Browser

- **Stato:** Approvata; i dettagli sono da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Il Señor ha approvato il piano della terza tappa, con le scelte consigliate e DuckDuckGo per le ricerche, il 28 dicembre 2026
- **Riferimenti:** specifica, cap. 22; decisioni [0127](0127-connessioni-cifrate.md), [0229](0229-servo-in-nova-os.md), [0236](0236-motore-di-nova-browser.md) e [0237](0237-finestra-di-nova-browser.md)

## Contesto

Fino alla seconda tappa il motore consegnava al browser ogni richiesta già pronta, e il browser rispondeva. Per i siti veri non basta: Servo non dà a chi intercetta le richieste il contenuto dei moduli, i cookie e i reindirizzamenti, e salta il controllo che impedisce a un sito di leggere i dati di un altro.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Chi fa che cosa | Servo prepara richieste e risposte. **Il browser apre, cifra e controlla ogni connessione**, e consegna al motore dati già decifrati | Le regole del web restano quelle di Servo; un motore compromesso non ha la rete e non può fingere un certificato valido |
| Servo | Una modifica a `servo-net`, conservata in `third_party` | Servo non permette di scegliere chi apre le connessioni |
| Certificato non valido | Il sito non si apre, senza «Continua comunque». L'avviso dice perché | Chi legge un avviso di fretta sceglierebbe di continuare |
| Senza cifratura | Un indirizzo scritto senza `http://` si apre solo in https. Con `http://`, o da un collegamento, si vede «Non sicura» | Nessuno passa alla versione in chiaro senza accorgersene |
| TLS 1.2 | Solo nel browser, con chiavi nuove per ogni connessione e messaggi autenticati | Molti siti non hanno ancora TLS 1.3. Le altre applicazioni restano a TLS 1.3 |
| Cookie | Solo del sito nella barra dell'indirizzo, finché la finestra è aperta | Un inserzionista non riconosce la stessa persona su siti diversi |
| Rete di casa | Nessun indirizzo privato o di questo computer, controllato **dopo** aver tradotto il nome | Un sito qualunque può dare al proprio nome l'indirizzo del router |
| Connessioni | Otto insieme, sei per server, il limite del servizio di rete. Con HTTP/2 ne basta una per server. Le altre attendono | Bastano ai siti provati |
| Memoria | Il motore può usare la memoria libera della sessione, fino a 1 GiB invece di 640 MiB, ma ne lascia sempre 60 MiB alle altre applicazioni. Nella cronologia tiene pronte solo le due pagine più vicine | Alcuni siti veri uno dopo l'altro ne richiedono più di 700. Una pagina che ne chiede sempre di più chiude il motore, e il browser permette di riaprirlo |
| Ricerca | DuckDuckGo, nella versione senza JavaScript, solo premendo Invio | Funziona meglio con Servo, e nulla parte mentre si scrive |
| Nome del browser | Quello di Servo | Non si finge un altro browser, anche se qualche sito risponderà peggio |
| Prova delle reti | Un'autorità di prova accanto al programma, che `tools/nova-dev` mette solo sui dischi degli scenari | Nessun pacchetto preparato con `cargo nova engine` la contiene |

## Differenza dal piano

Il piano diceva che il permesso di usare Internet si chiede al primo sito. NOVA OS chiede i permessi quando si apre un'applicazione, e non ha un modo per chiederli dopo: **la domanda appare quindi alla prima apertura di NOVA Browser**, come per le altre applicazioni. Chi risponde «Non consentire» usa le pagine del pacchetto, e ogni sito spiega che manca il permesso. Una domanda durante l'uso riguarda tutte le applicazioni, e merita una decisione propria.

## Dettagli da conoscere

- Il motore può essere controllato da chi scrive una pagina. Ogni sua richiesta ha limiti: 256 connessioni chieste, 256 KiB in attesa per direzione. Una richiesta sbagliata chiude quella connessione, non le altre.
- Una connessione già aperta non si accorge del cavo staccato. Dopo due secondi senza risposta il browser controlla la rete.
- Tornando indietro di più di due pagine il motore le chiede di nuovo al sito. Se una era la risposta a un modulo, il modulo viene inviato un'altra volta: gli altri browser prima lo chiedono, Servo no.
- Una pagina interrotta a metà resta visibile, come negli altri browser.
- L'avviso sul motivo di un errore lo scrive il browser: la pagina di errore di Servo non si vede.

## Alternative

- **Rispondere a ogni richiesta dal browser, come prima.** Servirebbe riscrivere cookie, reindirizzamenti e controlli tra siti, cioè le parti in cui un errore costa di più.
- **Dare la rete al motore.** È il programma più esposto: potrebbe raggiungere qualunque indirizzo, e verificherebbe i certificati da solo.
- **Una domanda per ogni sito.** Le persone smettono di leggerle.
