# 0220 — Schede ferme fino all'autorizzazione

- **Stato:** Approvata; i dettagli indicati sotto sono scelti per delega, da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Il Señor, responsabile del progetto, con il piano sulle schede collegate a computer acceso
- **Riferimenti:** decisioni [0185](0185-schede-a-computer-acceso.md), [0191](0191-dischi-a-computer-acceso.md) e [0194](0194-autorizzazione-thunderbolt.md); [Autorizzazione delle schede](../drivers/autorizzazione-delle-schede.md)

## Contesto

Una scheda collegata a computer acceso si usava subito. Il piano approvato chiede che resti ferma, senza driver e senza memoria, finché un amministratore con la password non la autorizza; che senza risposta non succeda nulla; che senza isolamento della memoria non si possa attivare; che valga anche per ciò che è già in un alloggiamento rimovibile all'avvio, tranne il disco del sistema. Questa è la prima di tre tappe.

## Decisione

1. Il kernel dice al programma iniziale in quale alloggiamento si trova ogni dispositivo e se la sua memoria è isolata.
2. Il programma iniziale consegna al gestore dei dispositivi solo ciò che è fisso o autorizzato. Il gestore non cambia compito: per lui una scheda ferma non esiste.
3. Per autorizzare serve un biglietto del servizio di identità, che lo dà a un amministratore dopo la password e che vale una volta.
4. In questa tappa esiste solo l'autorizzazione «solo questa volta».

## Scelte per delega

| Tema | Scelta | Motivo |
|---|---|---|
| Scheda grafica presente all'avvio | Esclusa dalla regola | Senza uno schermo nessuno potrebbe decidere |
| Disco del sistema in un alloggiamento rimovibile | Si prova una scheda alla volta, solo se il sistema non è altrove | Non si sa quale sia prima di leggerlo. Le altre tornano ferme |
| Dispositivi della stessa scheda | Una sola decisione | Per l'utente è un oggetto solo |
| Rifiuto | Senza password | Non attiva nulla, e si può cambiare idea |
| Ripartenza del sistema dopo un'interruzione | Si chiede di nuovo | La sessione che aveva deciso non c'è più |
| Ambiente di recupero | Usa tutte le schede presenti all'avvio | Non ha utenti né password, e serve proprio a raggiungere i dischi |

## Conseguenze

- **Il piano prevedeva di autorizzare dal terminale, ma NOVA OS non ha ancora una shell propria.** Finché manca la finestra nessuno può autorizzare una scheda: questa tappa va unita insieme alla terza, o le schede a computer acceso smettono di essere utilizzabili.
- Nelle macchine di prova gli alloggiamenti dichiarano di essere fissi, tranne nello scenario che li riguarda.
- Le schede ferme compaiono nella diagnostica senza un driver.

## Verifica

Vedere [Prove](../drivers/autorizzazione-delle-schede.md#prove).
