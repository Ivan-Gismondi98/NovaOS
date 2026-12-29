# 0309 — Conservare i cookie dopo la chiusura del browser

- **Stato:** Approvata; i dettagli sono da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Il Señor, che il 29 dicembre 2026 ha scelto di conservare i cookie alla chiusura
- **Riferimenti:** specifica, cap. 22; decisioni [0031](0031-segreti.md), [0238](0238-siti-veri.md) e [0300](0300-schede-e-impostazioni-del-browser.md)

## Contesto

I cookie vivevano solo nel motore: chiudendo la finestra, o se il motore si interrompeva, si usciva da ogni sito. Un cookie vale quanto una password: chi lo copia entra nel sito al posto dell'utente. I file dell'utente sul disco oggi non sono cifrati.

## Decisione

| Aspetto | Scelta | Motivo |
|---|---|---|
| Quali | Solo quelli a cui il sito ha dato una scadenza | Gli altri, per regola, finiscono con il browser. Chi li conservasse terrebbe aperti accessi che il sito dà per chiusi |
| Dove | Un file del browser, separato per ogni utente | Le altre applicazioni non lo vedono |
| Protezione | XChaCha20-Poly1305, con una chiave casuale conservata tra i segreti dell'utente | È la stessa cifratura dei segreti: senza la password dell'utente il file non si legge, nemmeno spostando il disco |
| Se i segreti non sono aperti | Non si conserva nulla, e le impostazioni lo dicono | Mai cookie leggibili sul disco |
| Chi li interpreta | Solo il motore. Il browser li riceve, li cifra e li ridà | Il browser non deve leggere testi scritti dai siti |
| Se il motore si interrompe | Il successivo riceve tutti i cookie della finestra, anche quelli senza scadenza | La finestra è ancora aperta |
| Scelta dell'utente | Un interruttore nelle impostazioni, acceso all'inizio. Spegnerlo elimina subito il file | |

L'ospite ha segreti solo in memoria: la sua chiave sparisce con la sessione.

## Conseguenze

- Il protocollo con il motore ha due messaggi in più, con al massimo 120 KiB di cookie per gruppo. Oltre, si tralasciano quelli non usati da più tempo.
- I cookie vanno al browser mezzo secondo dopo l'ultimo cambiamento, e di nuovo alla chiusura della finestra. Chi esce dalla sessione o spegne in quel mezzo secondo perde l'ultimo.
- Alcuni siti usano per l'accesso un cookie senza scadenza, a meno che si scelga «Ricordami»: lì si esce ancora chiudendo la finestra.
- I dati salvati dalle pagine (`localStorage`) spariscono ancora: i siti che tengono lì l'accesso lo richiedono di nuovo.
- Chi può scrivere sul disco può rimettere un file precedente, come per i segreti.

## Alternative

- **Conservare anche i cookie senza scadenza,** come fanno altri browser quando riaprono le schede di prima. Più comodo, ma su un computer condiviso lascia aperti accessi che dovevano finire. Si può aggiungere come scelta.
- **Mettere i cookie direttamente tra i segreti:** ogni applicazione ha 32 segreti da 768 byte, troppo pochi.
- **Lasciare il file in chiaro,** protetto solo dai permessi: chi prende il disco entrerebbe nei siti.
