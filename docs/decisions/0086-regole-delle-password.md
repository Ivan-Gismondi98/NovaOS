# 0086 — Regole delle password di RustyVault

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, cap. 23 (Password e decisioni approvate); REV15; roadmap, Fase 16

## Contesto

Prima del programma e della cifratura si possono fissare le regole che non dipendono da loro: a quale sito appartiene una password, come se ne crea una, quando avvisare, quando chiudere tutto.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| A chi si propone una password | **Solo alla stessa origine: protocollo, nome e porta** | Lo chiede la specifica. Chi vuole la stessa password per due siti li aggiunge entrambi |
| | Anche ai sottodomini | Più comodo, ma chi controlla un sottodominio la otterrebbe. Si può aggiungere come scelta esplicita per una voce |
| Lettura dell'origine | **Rifiutare ogni forma diversa da `https://nome:porta`** | Il motore del browser fornisce già questa forma. Interpretare indirizzi interi in due punti diversi produce differenze sfruttabili |
| Password creata | **20 caratteri di quattro tipi, da 12 a 128** | Circa 120 bit. Tipi e lunghezza si cambiano per i siti che li limitano |
| Password deboli | **Poche regole chiare** | L'utente capisce il motivo dell'avviso |
| | Stima con `zxcvbn` | Più precisa, ma richiede la libreria standard ed elenchi di parole quasi solo inglesi. Da riconsiderare con il programma |
| Password sottratte | **Nessun controllo** | Richiederebbe un servizio in rete, escluso dalla specifica senza una scelta dell'utente |
| Blocco automatico | **5 minuti dall'ultimo utilizzo, con l'orologio che parte all'avvio** | La durata è già decisa. Cambiare la data non lo rimanda |

## Decisione

Libreria `applications/nova-passwords`. Un avviso non impedisce mai di salvare.

## Conseguenze

- La cifratura, il programma e la proposta automatica nel browser restano da progettare. La specifica chiede per la prima una revisione esperta.
- Nessuna parte di RustyVault si può ancora usare.

## Verifica

Prove di `applications/nova-passwords`, eseguite con `cargo nova check`: siti che si somigliano, forme ambigue, tutti i caratteri ugualmente probabili, generatore guasto, blocco alla scadenza.
