# 0357 — Installazione con i dati cifrati e frase all'accensione

- **Stato:** Piano approvato, dettagli da rivedere
- **Data:** 30 dicembre 2026
- **Approvata da:** Responsabile del progetto, 30 dicembre 2026: frase all'accensione diversa dalla password, chiave di recupero su carta, cifratura spenta all'inizio
- **Riferimenti:** [formato](0354-disco-cifrato-luks2.md), [chiave in un processo a parte](0355-chiave-del-disco-in-un-processo.md), [supporto](../boot/supporto.md)

## Contesto

Un volume cifrato si apre già nelle prove, ma nessuno lo può creare. Va deciso quando si sceglie la frase, chi la chiede all'accensione e con quale programma: utenti, preferenze e registro sono tutti nei dati, che in quel momento sono chiusi.

## Alternative

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Frase chiesta dal programma di avvio | Si potrebbe cifrare anche il sistema | Tastiera e schermo del firmware, nessuna memoria isolata, codice nuovo nel punto più delicato |
| Frase uguale alla password di chi entra | Una sola da ricordare | Con più utenti servirebbe una chiave per ognuno, e cambiare la password toccherebbe il disco |
| **Frase chiesta dal sistema, prima dei servizi** | Stessa schermata, stessa tastiera e stesso isolamento dell'accesso | Il volume del sistema resta in chiaro |

## Decisione

- **Si cifra la partizione dei dati**: utenti, documenti, applicazioni, preferenze e registro. Il volume del sistema è uguale per tutti e non contiene nulla di personale; resta controllato dalle sue impronte.
- **La scelta è nel riepilogo dell'installazione, spenta.** Accanto c'è scritto che è sperimentale.
- **La frase** ha almeno 12 caratteri, di cui 5 diversi, e si scrive due volte.
- **La chiave di recupero** la genera il computer: 28 caratteri, 140 bit, senza lettere che si confondono. Va copiata su carta e riscritta **prima** che il disco cambi. Non viene salvata da nessuna parte.
- **Prima di finire l'installazione prova tutte e due** sul disco appena scritto. Se una non apre i dati, l'installazione non riesce.
- **Il costo di una frase si misura sul computer:** circa un secondo, con una memoria tra 64 e 256 MiB e almeno tre passaggi.
- **All'accensione** partono solo lo schermo e ciò che gli serve. La schermata di accesso, con un compito diverso, chiede la frase e la consegna a un processo che la prova e poi finisce, restituendo la memoria. Con la chiave giusta il sistema ricomincia da capo, questa volta con i dati.
- **La chiave non resta al programma iniziale.** Se il sistema deve ricominciare, chiede di nuovo la frase.
- **Il supporto di riparazione** riconosce i dati cifrati, non li tocca e può reinstallare il sistema. Controllarli o copiarli da lì richiede la frase, e non è ancora possibile.
- **Un'intestazione rovinata non sembra un disco vuoto:** si cerca anche la seconda copia, prima di considerare i dati in chiaro o danneggiati.

## Conseguenze

- **Chi perde frase e chiave di recupero perde i dati.** Nessuno può aiutarlo.
- Chi installa sopra vecchi dati in chiaro non li cancella tutti: le parti non ancora riscritte restano leggibili a chi esamina il disco. La cifratura protegge ciò che si scrive dopo.
- Chi può modificare il disco può sostituire il sistema con uno che ruba la frase, finché l'avvio non è protetto da Secure Boot.
- Se si spegne il computer davanti alla frase mentre si prova una nuova versione, quel tentativo conta come non riuscito.
- Restano da fare: cambiare frase e chiave di recupero nelle Impostazioni, riparare e copiare documenti cifrati dal supporto, riconoscere in RustySecurity un disco cifrato.

## Verifica

Scenario `installazione-cifrata`: una persona sceglie la cifratura, sbaglia la frase e la chiave di recupero, installa e riavvia. Il computer chiede la frase, rifiuta quella sbagliata, apre i dati con quella giusta e lascia creare il primo utente, che entra ed esce. Alla fine, sulla partizione non si leggono il nome dell'utente, il registro né le cartelle; con la chiave di recupero si trovano tutti, e Linux controlla il filesystem.

Su Linux: ogni interruzione dell'installazione cifrata lascia un disco che non si avvia, oppure uno completo che si apre con i due segreti.
