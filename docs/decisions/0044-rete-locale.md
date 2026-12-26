# 0044 — Permesso per la rete locale

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 13.6; decisioni [0030](0030-permessi.md), [0036](0036-permesso-di-rete.md) e [0039](0039-connessioni-in-ingresso.md)

## Contesto

Con il solo permesso `rete` un'applicazione poteva raggiungere anche il router, le stampanti e gli altri computer di casa, che spesso si fidano di chi è vicino. La specifica chiede il controllo del traffico in uscita per applicazione, con regole senza ambiguità, temporanee e revocabili.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Controllo in uscita | **Un permesso separato, `rete-locale`** | L'utente capisce la domanda. Durata, ritiro e registro sono quelli degli altri permessi |
| | Elenco di indirizzi e porte per applicazione | Più preciso, ma pochi saprebbero compilarlo. Si può aggiungere, soltanto per restringere |
| Dove si applica | **Nel servizio di rete, sull'indirizzo** | Un nome si può associare a qualsiasi indirizzo |
| Che cos'è locale | **Gli indirizzi che non appartengono a Internet e quelli della rete collegata** | Una rete locale può usare anche indirizzi di Internet, come sempre con IPv6 |
| Chi raggiunge l'applicazione dalla rete locale | **Può ricevere risposta** | `connessioni-in-ingresso` lo permette già; senza risposta non servirebbe |
| UDP verso un dispositivo escluso | **Il messaggio si perde** | Come ogni messaggio che non può partire: con UDP l'esito non si conosce mai |

## Decisione

`rete` permette di raggiungere Internet e i programmi dello stesso computer; per i dispositivi vicini serve anche `rete-locale`. Il resto è descritto in [Servizio di rete](../network/servizio-di-rete.md).

## Conseguenze

- Le applicazioni che cercano stampanti o altri computer devono dichiararlo.
- Restano aperti le regole per indirizzo e i profili di rete, che richiedono un'interfaccia per sceglierli.
- Un servizio di casa pubblicato su Internet resta raggiungibile dal suo indirizzo pubblico.

## Verifica

- Prove di `network/nova-net-stack`: indirizzi privati, della rete collegata, di Internet e del computer.
- `cargo nova run --scenario permessi`: con il solo permesso `rete` l'applicazione comunica con un computer su Internet, simulato, e riceve `PermissionDenied` dalla rete locale, anche usando un nome; con `connessioni-in-ingresso` risponde a chi la raggiunge da lì.
