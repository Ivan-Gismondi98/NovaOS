# 0118 — Cambio della chiave di chi pubblica

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, sezioni sulle chiavi di firma; decisioni [0060](0060-formato-dei-pacchetti.md), [0061](0061-installazione-dei-pacchetti.md) e [0064](0064-archivi-di-pacchetti.md)

## Contesto

Un'applicazione resta legata alla prima chiave che l'ha firmata. La specifica chiede che le chiavi si possano sostituire e revocare.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Chi autorizza | **La vecchia chiave firma quella nuova** | Non serve nessun'altra autorità, e funziona anche senza rete |
| | Una seconda chiave di riserva, dichiarata prima | Copre anche la perdita, ma quasi nessuno la conserverebbe bene |
| Dove | **Nel manifesto, dentro la firma del pacchetto** | Il formato non cambia, e l'indice degli archivi contiene già i manifesti |
| Validità | **Una sola applicazione** | Chi cede un'applicazione non cede anche le altre |
| Più cambi | **Tutte le dichiarazioni restano, fino a 8** | Chi ha una versione vecchia passa direttamente all'ultima |
| Consenso | **L'amministratore accetta la nuova chiave** | Il servizio segnala il cambio, che va mostrato prima di installare |

## Decisione

Come descritto in [Pacchetti](../apps/pacchetti.md#cambiare-chiave).

## Conseguenze

- Su ogni computer la vecchia chiave smette di valere dopo il primo pacchetto con quella nuova.
- **Una chiave rubata resta pericolosa** finché il computer non ha installato una versione con la nuova, e il ladro può cedere l'applicazione a sé stesso.

## Da decidere

Chi può revocare una chiave persa o rubata: l'archivio da cui viene l'applicazione, NOVA OS con un elenco firmato, oppure nessuno, chiedendo all'utente di reinstallare. Riguarda la fiducia di tutto il sistema, quindi spetta al responsabile del progetto.

## Verifica

Prove di `applications/nova-package`, `nova-packages`, `nova-repository` e `tools/nova-dev`; scenario `pacchetti` in QEMU.
