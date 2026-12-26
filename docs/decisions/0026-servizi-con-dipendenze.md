# 0026 — Servizi con dipendenze e avvio su richiesta

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 37; roadmap, Fase 9; decisione [0011](0011-avvio-e-servizi.md)

## Contesto

La specifica approva un supervisore con dipendenze dichiarate, avvio su richiesta, controlli periodici e limiti. Il primo gestore riavviava i servizi, ma non conosceva le dipendenze e lasciava che ogni servizio si collegasse a qualsiasi altro.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Chi può collegarsi a un servizio | **Solo chi lo dichiara tra le dipendenze** | Una sola dichiarazione da controllare, e privilegi minimi |
| | Elenco separato di permessi | Più preciso, ma due elenchi possono contraddirsi |
| Cicli tra dipendenze | **Le dipendenze si definiscono prima** | Un ciclo non si può nemmeno descrivere |
| | Ricerca dei cicli | Accetta ogni ordine, con più codice da provare |
| Avvio su richiesta | **Canale consegnato subito, richieste in coda** | Chi chiede non deve riprovare, come con la socket activation indicata dalla specifica |
| | Rifiuto finché il servizio non è pronto | Obbliga ogni client a ripetere la domanda |
| Fine di un servizio su richiesta | **La chiede il servizio, la coordina il gestore** | Solo il servizio sa di non avere lavoro in corso, e nessun client si perde |
| | Il gestore dopo un tempo di inattività | Dovrebbe conoscere il traffico, che non passa da lui |
| Risorse, come le cartelle | **Chieste a chi ha definito il servizio, a ogni avvio** | Un canale ha un solo possessore: dopo un'interruzione ne serve uno nuovo |

## Decisione

Come descritto in [Gestore dei servizi](../services/gestore-dei-servizi.md). Il protocollo è provvisorio.

## Conseguenze

- Ogni servizio che accetta client deve annunciarsi e rispondere ai controlli.
- Chi definisce i servizi deve ordinarli.

## Verifica

`cargo nova run --scenario servizi` e le prove di `services/nova-service-registry`.
