# 0121 — Firewall: regole e reti pubbliche o private

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, cap. 13.6; decisioni [0030](0030-permessi.md), [0039](0039-connessioni-in-ingresso.md) e [0044](0044-rete-locale.md)

## Contesto

I permessi dicono se un'applicazione può usare la rete, raggiungere i dispositivi vicini e ricevere connessioni. La specifica chiede anche regole più precise, diverse per ogni rete, senza duplicati né ambiguità, revocabili e registrate.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Effetto di una regola | **Può soltanto bloccare** | L'ordine non conta e due regole non possono contraddirsi. Concedere resta compito dei permessi |
| | Consentire o bloccare, in ordine | Più flessibile, ma l'esito dipende dall'ordine e si sbaglia facilmente |
| Regole inutili | **Rifiutate, se un'altra blocca già lo stesso traffico; una più ampia sostituisce quelle che comprende** | Togliendo una regola si sa che cosa cambia |
| Chi le conserva | **Il servizio dei permessi** | È lui a decidere. Quello di rete interpreta dati di sconosciuti e non deve poterle modificare |
| Chi le applica | **Il servizio di rete** | Vede ogni connessione e messaggio |
| Rete non conosciuta | **Pubblica: nessuno raggiunge le applicazioni** | In un luogo pubblico chi è collegato alla stessa rete è uno sconosciuto |
| Come si riconosce una rete | **Dall'indirizzo della scheda del router** | L'indirizzo IP è uguale in moltissime case |
| Chi può modificare | **Un amministratore che ripete la password** | Come per le applicazioni. Il biglietto vale solo per il firewall |
| Durata | **Fino al prossimo avvio, oppure per sempre** | Una regola temporanea non richiede di ricordarsi di toglierla |

## Decisione

Una rete è pubblica finché un amministratore non la indica come privata. Le regole bloccano in base a applicazione, direzione, tipo di rete, protocollo, indirizzi e porte. Il resto è descritto in [Servizio di rete](../network/servizio-di-rete.md#firewall).

## Conseguenze

- Un'applicazione con il permesso `connessioni-in-ingresso` si raggiunge solo dopo che la rete è stata indicata come privata.
- Il servizio dei permessi dipende ora da quello di identità, e quello di rete dai permessi.
- Chi conosce l'indirizzo della scheda del router di casa può imitarlo su un'altra rete. Le reti con il solo IPv6 restano pubbliche.
- Manca l'interfaccia per scegliere, che spetta alla fase grafica.

## Verifica

- Prove di `services/nova-permissions` e `network/nova-net-stack`.
- `cargo nova run --scenario permessi`.
