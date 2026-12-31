# 0383 — Le applicazioni possono fare domande al modello locale, con un permesso

- **Stato:** Da rivedere: scelte di dettaglio della sesta tappa di un piano approvato il 30 dicembre 2026
- **Data:** 30 dicembre 2026
- **Approvata da:** Il piano dal responsabile del progetto, che la sera del 30 dicembre ha chiesto di proseguire con le opzioni consigliate; i dettagli sono in attesa
- **Riferimenti:** specifica, REV5, capitoli 1 e 4 (strumenti per sviluppatori); [kit per le applicazioni](0222-kit-per-le-applicazioni.md); [modello locale](0342-ai-locale.md); [permessi e contesto](0380-permessi-e-contesto-dell-ai.md)

## Contesto

Chi scrive un'applicazione può voler riassumere un testo o rispondere a una domanda. Senza un aiuto dal sistema porterebbe con sé un modello, che occupa gigabyte, o manderebbe i testi in rete. L'utente ha già scelto e acceso il proprio modello.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Accesso | **Un permesso nuovo, `intelligenza`, che si chiede all'utente** | Il modello usa molta memoria e molto processore: non deve partire di nascosto |
| | Libero per tutte | Un'applicazione qualsiasi terrebbe occupato il computer |
| Dati dell'utente | **Nessuno: il modello riceve solo la domanda dell'applicazione** | I permessi su documenti e domande riguardano ciò che chiede l'utente. Altrimenti un'applicazione leggerebbe i documenti attraverso le risposte |
| | Quelli permessi nelle Impostazioni | Sarebbe un modo per aggirare il permesso `documenti` |
| Interfaccia | **Tre funzioni in `nova-app`: domanda, risposta finora, ferma** | Si adattano alla finestra, che non deve bloccarsi per minuti |
| | Il protocollo del servizio | È provvisorio, e lega l'applicazione alla versione del sistema |

## Decisione

- `nova_app::intelligence` nella versione 0.4.0 di `nova-app`, e un modello di progetto, `domanda`.
- Il gestore delle applicazioni consegna il canale solo con il permesso. Senza, la risposta è `Denied`. Con i profili Sistema e Standard il permesso si chiede una volta, con quello Ristretto a ogni sessione.
- Un'applicazione può fare una domanda, leggerne la risposta e fermarla. Non può accendere il modello, sceglierlo, sapere che cosa ricorda, né vedere le domande delle altre finestre.
- Le sue domande non si conservano tra quelle ricordate.
- Se l'utente tiene spenta l'intelligenza artificiale, la risposta è `Disabled`: l'applicazione deve funzionare anche così.
- I programmi per Linux e la shell non ricevono il canale.

## Conseguenze

- Il modello risponde a una domanda alla volta. Se un'applicazione lo sta usando, le altre finestre attendono o la chiudono.
- La risposta resta un testo che può essere sbagliato o seguire ordini nascosti in ciò che si è chiesto di leggere. La documentazione chiede una conferma dell'utente prima di usarla per cambiare qualcosa.
- Un permesso tolto vale dal prossimo avvio dell'applicazione, come per la rete.

## Verifica

Su Linux: con ogni permesso acceso, la domanda di un'applicazione parte senza dati dell'utente e non resta tra quelle ricordate; ogni altra richiesta è respinta; domande vuote o troppo lunghe.

In QEMU, scenario `kit`: il modello `domanda` creato, compilato, firmato e installato con il solo kit. Senza il permesso lo dice, con il permesso mostra la risposta del modello minuscolo delle prove.
