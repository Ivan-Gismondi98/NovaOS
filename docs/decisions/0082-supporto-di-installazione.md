# 0082 — Supporto di installazione e di recupero

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** REV6, cap. 4; roadmap, Fase 15; decisioni [0079](0079-installazione-su-disco.md) e [0081](0081-riparazione.md)

## Contesto

Installazione e riparazione richiedono un ambiente che non dipenda dal disco su cui lavorano.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Ambiente | **Stesso kernel, con un programma iniziale proprio e pochi moduli** | Funziona anche se tutto il disco è rovinato, e chi scrive sui dischi ha pochissimo codice intorno |
| | Sistema completo avviato dal supporto | Permetterebbe di provare NOVA OS prima di installarlo, ma porta con sé servizi che qui non servono. Si può aggiungere in seguito |
| | Partizione di recupero sul disco | Non aiuta se il disco è vuoto o rovinato |
| Installazione e riparazione | **Un solo supporto** | Usano la stessa immagine e gli stessi driver |
| Accesso ai dischi | **`nova-rescue` consegna i dischi interi all'assistente, tranne il supporto** | Serve la tabella delle partizioni. Il supporto resta in sola lettura, così non lo si può cancellare per errore |
| Formato | **Partizione propria, senza filesystem** | Il contenuto non cambia mai e si legge in ordine: un filesystem aggiungerebbe solo codice |
| Dopo un errore | **Fermarsi** | Ripetere da soli un'operazione sui dischi può peggiorare la situazione |

## Decisione

Come descritto in [Supporto di installazione](../boot/supporto.md). Le parti comuni a `nova-system` e `nova-rescue` stanno in `services/nova-startup`.

## Conseguenze

- Il programma per l'utente si può scrivere senza toccare il resto: riceve i dischi e un protocollo di tre messaggi. Ha bisogno di schermo e tastiera, quindi segue la Fase 12.
- Creare un supporto vero e usarlo su un computer vero richiede un'autorizzazione esplicita.

## Verifica

Prove di `boot/nova-install-medium`; `cargo nova run --scenario supporto` e `--scenario recupero`.
