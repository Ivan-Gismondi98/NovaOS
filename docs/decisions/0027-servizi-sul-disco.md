# 0027 — Servizi dichiarati sul disco

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 37; roadmap, Fase 9; decisioni [0025](0025-programma-iniziale.md) e [0026](0026-servizi-con-dipendenze.md)

## Contesto

Il gestore dei servizi funzionava solo nelle prove. Il sistema deve sapere quali servizi avviare, con quali limiti e con quali cartelle, senza ricompilare nulla.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Formato | **Righe `chiave = valore`** | Leggibile, con un lettore di poche righe e nessuna dipendenza |
| | TOML o JSON | Diffusi, ma richiedono una libreria in un programma che possiede ogni risorsa |
| Valori sconosciuti | **Errore, il servizio non parte** | Un limite scritto male non deve sparire in silenzio |
| | Ignorarli | Più tollerante con versioni future |
| Chi legge le dichiarazioni | **Il programma iniziale** | Possiede già i volumi: il gestore resta senza accesso ai file |
| | Il gestore dei servizi | Vedrebbe tutte le cartelle che consegna |
| Servizio sbagliato | **Escluso e segnalato, il sistema parte** | Un file danneggiato non impedisce di usare il computer |
| | Il sistema si ferma | Più severo, ma senza una modalità di ripristino non si potrebbe correggere |
| Identità dei client | **La comunica il gestore a ogni collegamento** | Il client non può sceglierla |

## Decisione

Come descritto in [Gestore dei servizi](../services/gestore-dei-servizi.md#dichiarazione-sul-disco). Formato e nomi delle chiavi sono provvisori.

## Conseguenze

- La cartella `servizi` va protetta come un componente del sistema. Quando i programmi saranno firmati, la firma dovrà coprire anche la dichiarazione.
- I servizi condividono la base `nova-service`, che gestisce annunci, controlli e client.

## Verifica

Prove di `services/nova-service-declaration` e `cargo nova run --scenario sistema`.
