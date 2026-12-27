# 0152 — Pagina della rete nelle Impostazioni

- **Stato:** Piano approvato; piano operativo e dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13
- **Riferimenti:** decisioni [0121](0121-firewall.md) e [0150](0150-pagina-dell-account.md); [servizio di rete](../network/servizio-di-rete.md)

## Contesto

Il firewall funziona, ma si poteva cambiare solo da programma. Una rete resta quindi pubblica per sempre, e chi usa il computer non vede nemmeno il proprio indirizzo.

## Decisione

- Una pagina **Rete** mostra stato del cavo, indirizzi, router e server dei nomi, e li aggiorna ogni 2 secondi.
- Tutti vedono se la rete è pubblica o privata e che cosa è bloccato. Lo cambia solo un amministratore che riscrive la password.
- Per ogni applicazione che chiede la rete, un interruttore la blocca per tutti gli utenti. Le altre regole si leggono e si tolgono, ma da qui non si creano.

Dettagli da rivedere:

| Tema | Scelta | Motivo |
|---|---|---|
| Canale del firewall | Il servizio dei permessi ne dà uno nuovo, che legge le regole e accetta il biglietto di un amministratore | Quello della sessione permetterebbe anche di concedere permessi senza passare dal gestore delle applicazioni |
| Indirizzi | Li legge il gestore delle applicazioni | Un canale verso il servizio di rete permetterebbe alle Impostazioni di collegarsi a Internet |
| Blocco e permesso | Restano due scelte distinte | Il permesso è di ogni utente e vale dal prossimo avvio; il blocco vale subito e per tutti |
| Durata | Le scelte fatte qui restano dopo il riavvio | È ciò che ci si aspetta dalle Impostazioni |
| Regole con indirizzi e porte | Si vedono, non si creano | Richiedono una pagina propria, che spetta a RustySecurity |

## Alternative scartate

- **Lasciar scegliere a ogni utente se la rete è privata.** Aprirebbe il computer anche per gli altri.
- **Chiedere «pubblica o privata?» a ogni rete nuova.** Prima serve un modo per farlo dalla schermata principale senza abituare a rispondere sì.

## Verifica

Prove di `rusty-settings`, `nova-permissions` e `nova-app-protocol` su Linux. In QEMU lo scenario `impostazioni-rete`: un amministratore rende privata la rete e blocca un'applicazione, poi un utente standard vede le stesse scelte e non riesce a cambiarle. Regole e operazioni si ritrovano sul disco. Che una regola fermi davvero il traffico lo verifica lo scenario `permessi`.
