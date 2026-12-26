# 0028 — Registro locale delle operazioni

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 38.2 e requisiti trasversali di sicurezza; roadmap, Fase 9; decisione [0027](0027-servizi-sul-disco.md)

## Contesto

La specifica chiede un audit locale delle operazioni sensibili, senza segreti e senza invii all'esterno.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Contenuto | **Solo nomi brevi, con caratteri limitati** | Righe false e contenuti riservati non trovano posto |
| | Testo libero | Più espressivo, ma ogni servizio dovrebbe filtrarlo |
| Formato | **Testo, una riga per operazione** | Si legge con qualsiasi strumento, anche da un disco recuperato |
| | Formato binario | Più compatto, ma richiede un programma dedicato |
| Dimensione | **Due file da 256 KiB e un limite per servizio** | Spazio certo, e nessuno può far scomparire le tracce degli altri |
| | Conservazione senza limiti | Può riempire il disco |
| Registro non disponibile | **Il sistema continua e lo segnala** | Un guasto non blocca il computer |
| | Il sistema si ferma | Adatto ad ambienti regolamentati; potrà diventare una scelta dell'amministratore |
| Firma o concatenazione delle righe | **Rinviata** | Senza una chiave protetta non fermerebbe chi può modificare il file |

## Decisione

Come descritto in [Registro delle operazioni](../services/registro-delle-operazioni.md). Protocollo, formato e limiti sono provvisori.

## Conseguenze

- I servizi per identità e permessi segnaleranno qui accessi, rifiuti e modifiche.
- Gli oggetti sono nomi, non percorsi: chi ha bisogno di maggior dettaglio dovrà proporre un nuovo campo.

## Verifica

Prove di `services/nova-audit-log` e `cargo nova run --scenario sistema`.
