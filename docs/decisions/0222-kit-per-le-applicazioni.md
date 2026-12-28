# 0222 — Kit per scrivere applicazioni

- **Stato:** Approvata per delega, da rivedere
- **Data:** 2026-12-28
- **Approvata da:** Claude, su delega di Ivan Gismondi per la notte del 27 dicembre
- **Riferimenti:** REV10, cap. 2 e 4; REV16, cap. 3.2; REV15

## Contesto

La specifica prevede un NOVA SDK, a partire da Rust, utilizzabile senza rete, con interfacce versionate. Finora un'applicazione si poteva scrivere soltanto dentro il repository del sistema: la libreria standard di NOVA OS non è distribuita con Rust, e le librerie della finestra hanno nomi e dipendenze pensati per chi sviluppa il sistema.

Restano aperte la licenza di NOVA OS e la distribuzione pubblica. Questa decisione riguarda solo il kit da usare in proprio.

## Alternative

1. **Una cartella autonoma, con i sorgenti delle librerie e quelle di terze parti.** Funziona senza rete e senza installazione, si può spostare e più versioni convivono. Occupa circa 215 MB e la prima compilazione di un progetto dura un minuto.
2. **Pubblicare le librerie su crates.io.** L'esperienza più comoda, ma è una distribuzione pubblica: serve prima la licenza.
3. **Distribuire le librerie già compilate.** Più veloce, ma Rust le accetta solo con lo stesso compilatore e le stesse opzioni, e non si combinano con altre versioni delle stesse dipendenze.
4. **Aggiungere NOVA OS alla toolchain ufficiale di Rust.** È l'obiettivo a lungo termine. Richiede un sistema pubblico e chi lo mantenga.

## Decisione

La prima.

- `cargo nova sdk <cartella>` prepara il kit. La libreria standard è già compilata, quindi il kit vale per una sola versione di Rust, che `nova-sdk` controlla prima di ogni comando.
- Una sola libreria nuova, `nova-app`, riunisce ciò che serve a un'applicazione: finestra, file scelti dall'utente e segreti. I protocolli dei servizi restano interni e possono cambiare senza rompere i sorgenti di chi usa il kit.
- `nova-app` ha una versione propria e parte da 0.1.0, dichiarata sperimentale. Le regole sono in [Kit per scrivere applicazioni](../development/kit-applicazioni.md#versioni).
- Il programma `nova-sdk` crea, prova, compila, firma. Usa lo stesso codice di `cargo nova package`, quindi i pacchetti sono identici.
- I progetti sono normali progetti Rust: gli editor e `cargo add` funzionano.
- Le librerie di terze parti si usano dalla copia nel kit. La rete si usa solo se chi sviluppa la chiede con `--online`.

## Conseguenze

- Un'applicazione non contiene i percorsi del computer su cui è stata compilata.
- Il kit contiene i sorgenti di alcune librerie di NOVA OS: **non va distribuito finché la licenza non è scelta**.
- Il formato delle chiamate al kernel e dei messaggi ai servizi non è ancora garantito tra versioni del sistema. Un'applicazione può andare ricompilata.
- Restano da fare: interfacce per suono, appunti e schermo, un simulatore, modelli per i servizi, altri linguaggi, documentazione generata dal codice.
- Il kit si può togliere senza conseguenze per il sistema, che non lo usa.

## Verifica

Lo scenario `kit` prepara il kit, crea un progetto da un modello, ne esegue le prove, lo compila e lo firma senza usare la rete, con i soli file del kit. Poi installa il pacchetto in NOVA OS con la password dell'amministratore, usa la finestra con la tastiera, chiude, riapre e controlla sul disco ciò che l'applicazione ha salvato.
