# 0043 — Cavo di rete scollegato e ricollegato

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 13.1; decisioni [0033](0033-schede-di-rete.md), [0034](0034-protocolli-di-rete.md) e [0041](0041-ipv6.md)

## Contesto

La specifica chiede di gestire la perdita temporanea del collegamento. Quando il cavo torna, la rete può essere la stessa o un'altra: il computer lo scopre solo chiedendo di nuovo l'indirizzo.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Connessioni aperte quando il cavo si scollega | **Restano** | Un cavo toccato per sbaglio non interrompe un trasferimento |
| | Si chiudono subito | I programmi lo sanno prima, ma perdono tutto anche per un attimo |
| Indirizzo precedente quando il cavo torna | **Vale finché la rete risponde, al massimo 20 secondi** | Se è confermato le connessioni continuano |
| | Si abbandona subito | Le connessioni si perdono sempre |
| Come il driver avvisa | **Nella memoria della porta, con un contatore delle modifiche** | Nessun messaggio in più, e un cavo ricollegato in fretta non passa inosservato |

## Decisione

Il driver riceve dalla scheda un interrupt a ogni modifica e la comunica al servizio, che quando il cavo torna chiede di nuovo gli indirizzi IPv4 e IPv6. Lo stato del cavo fa parte della configurazione che il servizio comunica.

## Conseguenze

- Un driver può sapere quale evento ha posto fine all'attesa.
- Una quinta correzione a `smoltcp`.
- Senza cavo un programma se ne accorge solo dalle attese scadute: `std::net` non prevede altro.

## Verifica

- `cargo test -p nova-net-stack`: stessa rete, un'altra rete, nessuna risposta.
- `cargo nova run --scenario permessi`: due connessioni, IPv4 e IPv6, continuano dopo che QEMU ha scollegato e ricollegato il cavo.
