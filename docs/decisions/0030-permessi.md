# 0030 — Permessi delle applicazioni

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 6.3-6.5, 36, 38 e 40; roadmap, Fase 9; decisioni [0010](0010-handle-e-messaggi.md), [0019](0019-servizio-dei-file.md) e [0029](0029-identita.md)

## Contesto

La specifica chiede un motore dei permessi deterministico e tre profili: System, Standard e Restricted. L'Application Manager completo appartiene alla Fase 14.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Applicazione delle risposte | **Consegnare solo gli handle concessi** | Il divieto non dipende da un controllo che si può dimenticare |
| | Verificare ogni operazione nel servizio dei permessi | Permette la revoca immediata, ma ogni servizio dovrebbe ricordarsene, e ogni operazione rallenta |
| Profilo | **Deciso dalla provenienza** | L'applicazione non può scegliersi quello più comodo |
| | Dichiarato nel manifesto | Più flessibile, da riconsiderare con le firme |
| Regole | **Tabella fissa nel codice, con prove** | Prevedibile e verificabile |
| | File di configurazione | Utile alle organizzazioni; potrà solo restringere |
| Risorse più delicate | **Consenso valido per la sessione** | Una distrazione non dura per sempre |
| File delle scelte alterato | **Si riparte da nessuna scelta** | Diverso dagli utenti: qui il vuoto toglie permessi, non li dà |
| Chi pone la domanda | **La sessione** | L'applicazione non può rispondere al posto dell'utente |
| Funzioni in `std` | **`CommandExt::folder`, propria di NOVA OS** | Un programma ordinario può avviarne altri con meno diritti |

## Decisione

Come descritto in [Permessi](../services/permessi.md). Protocollo, formati e tabella delle regole sono provvisori.

## Conseguenze

- Ogni nuova risorsa (rete, audio, schermo) dovrà essere consegnata solo a chi ha il permesso.
- L'interfaccia dovrà mostrare motivo, durata possibile e scelte già fatte.
- L'Application Manager della Fase 14 prenderà il posto di `nova-launcher`, con firme e regole dell'amministratore.
- La revoca immediata è possibile con le capability derivate, quando un componente terrà traccia delle applicazioni avviate.

## Verifica

Prove di `services/nova-permissions` e `userland/nova-launcher`; `cargo nova run --scenario permessi` e `--scenario sistema`.
