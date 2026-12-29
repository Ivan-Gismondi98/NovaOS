# 0073 — Rete dei programmi Linux

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** REV16, cap. 4 (Fase 14B); decisioni [0036](0036-permesso-di-rete.md), [0044](0044-rete-locale.md) e [0067](0067-programmi-linux.md)

## Contesto

I programmi per Linux usano prese che il kernel controlla, `epoll` per seguirne molte insieme e una libreria C che traduce i nomi parlando con un traduttore. In NOVA OS la rete appartiene a un servizio, che un programma raggiunge solo con il permesso dell'utente.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Chi realizza le prese | **Il traduttore, con il servizio di rete esistente** | Nessuna nuova parte con privilegi. Permessi e limiti valgono da sé |
| | Protocolli TCP/IP nel traduttore | Ogni programma avrebbe bisogno dei pacchetti, cioè di tutta la rete |
| Nomi | **Il traduttore delle chiamate risponde al posto di quello dei nomi** | Funziona con le librerie C non modificate e senza file di configurazione. Un programma senza il permesso `rete-locale` traduce i nomi anche se il router è il traduttore |
| | Lasciar passare le domande verso il router | Richiederebbe `rete-locale` a quasi tutti i programmi |
| `epoll` | **Controlla ogni file quando serve, e attende gli avvisi del kernel** | Semplice, adatto alle poche connessioni concesse a un programma |
| `EPOLLET` | **Un evento si ripete dopo ogni operazione sul file** | Un avviso in più è innocuo, uno perso blocca il programma |
| Prese e `fork` | **Restano al processo che le ha aperte** | Lo stato di una connessione ha un solo proprietario. I servizi che creano una copia per ogni connessione non funzionano: quelli recenti usano thread o `epoll` |

## Conseguenze

- Chi avvia un programma per Linux decide se consegnargli la rete, come per ogni altra applicazione. L'avvio dalla scrivania con il permesso `rete` arriva con la tappa 14B.5.
- Un programma può avere al massimo 8 connessioni e porte UDP, come tutti gli altri: per un servizio con molti utenti il limite del servizio di rete andrà rivisto. Dal 29 dicembre 2026 sono 32: vedere la decisione [0302](0302-connessioni-dei-siti.md).

## Verifica

`cargo nova run --scenario linux-rete` e `cargo test --package nova-linux-abi`. Il funzionamento è in [Programmi per Linux](../compat/programmi-linux.md#rete).
