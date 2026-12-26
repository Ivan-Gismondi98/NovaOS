# 0025 — Programma iniziale

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 37 e 40; roadmap, Fase 9; decisioni [0011](0011-avvio-e-servizi.md), [0013](0013-gestore-dei-dispositivi.md) e [0024](0024-gestore-dei-volumi.md)

## Contesto

Gestori, driver e servizi dei file funzionavano solo nelle prove, ognuna con il proprio avvio. Serve un avvio unico, che parta dal kernel e arrivi a un programma letto dal disco.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Chi avvia i componenti | **Un programma iniziale isolato** | Il kernel non contiene regole sui servizi, e un errore del programma non ne altera la memoria |
| | Il kernel | Un passaggio in meno, ma più codice con pieni privilegi |
| | Il gestore dei servizi | Dovrebbe conoscere dispositivi e volumi, e possederli tutti |
| Componenti necessari al disco | **Caricati dal loader insieme al kernel** | Servono prima di poter leggere un file |
| Volume di sistema | **Indicato nei parametri di avvio** | Scelta esplicita, che non dipende dai dischi collegati |
| | Il primo che contiene la sessione | Basterebbe collegare un altro disco per sostituire il sistema |
| Interruzione di un componente | **Riavvio completo e ordinato** | Un solo percorso, facile da provare. Chi dipende da ciò che si è interrotto dovrebbe comunque ripartire |
| | Riavvio del solo componente | Meno disturbo, ma ogni combinazione va gestita. Si potrà valutare quando i servizi dichiareranno le dipendenze |

## Decisione

Come descritto in [Avvio del sistema](../services/avvio-del-sistema.md). Il protocollo è provvisorio.

## Conseguenze

- Il programma iniziale possiede tutte le risorse: deve restare piccolo e non accettare richieste dai programmi ordinari.
- Se rinuncia, il computer si ferma. Una modalità di ripristino resta da progettare.

## Verifica

`cargo nova run --scenario sistema`.
