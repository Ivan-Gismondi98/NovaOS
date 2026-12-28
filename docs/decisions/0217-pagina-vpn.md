# 0217 — Le VPN nelle Impostazioni e nei Controlli rapidi

- **Stato:** Scelte prese durante la delega della notte del 27 dicembre, da rivedere. «Chi» è confermato
- **Data:** 27 dicembre 2026
- **Approvata da:** Il piano della VPN da Il Señor il 27 dicembre 2026; «Chi» il 28 dicembre 2026; gli altri dettagli sono da approvare
- **Riferimenti:** decisioni [0195](0195-vpn-wireguard.md), [0198](0198-servizio-vpn.md), [0199](0199-chiavi-e-conferme-vpn.md) e [0205](0205-finestra-per-scegliere-un-file.md)

## Contesto

Il servizio della VPN sa collegarsi, ma nessun programma permette all'utente di usarlo. È la quarta tappa del piano approvato.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Dove | Una pagina delle Impostazioni, subito dopo «Rete», e un interruttore nei Controlli rapidi | Si aggiunge una volta, si accende spesso |
| Aggiungere | Dal file `.conf` del fornitore, scelto nella finestra di sistema | Le Impostazioni ricevono solo quel file, non i documenti |
| Prima di confermare | Si vedono server, indirizzi, che cosa passa dalla VPN e le voci del file che NOVA OS non applica. Le chiavi mai | Chi controlla la VPN vede con chi comunica l'utente |
| Chi | Un amministratore la aggiunge, riscrivendo la password. Collegarsi, scollegarsi ed eliminarla spetta a ogni utente, per le proprie | Le regole sono nella 0199 |
| Aggiungere non collega | Nessun messaggio parte prima di «Collega» | Decisione di Il Señor: nessuna trasmissione senza consenso |
| Se il server non risponde | La pagina e i Controlli rapidi dicono che il traffico è fermo e come tornare alla rete normale | Altrimenti sembrerebbe un guasto della rete |
| Controlli rapidi | Un interruttore per VPN, tre al massimo; con una in uso si vede solo quella | Non devono crescere oltre lo schermo |
| La scrivania non attende | Le richieste partono da un thread a parte | Una rete lenta non deve bloccare barra e dock |

## Alternative

- **Una sezione della pagina Rete.** Meno voci nell'elenco, ma la pagina ha già indirizzi, firewall e blocchi.
- **Scrivere a mano server e chiavi.** I fornitori danno un file, e copiare una chiave a mano porta a errori.
- **Un segno nella barra quando la VPN è in uso.** Utile, ma la barra dovrebbe chiedere di continuo lo stato al servizio. Da valutare con un avviso inviato dal servizio.

## Conseguenze

- Il gestore delle applicazioni consegna alle Impostazioni e alla scrivania un canale verso il servizio. Le applicazioni installate non lo ricevono.
- Il gestore attende un canale in più: le applicazioni aperte insieme passano da 23 a 22 al massimo.
- Il file scelto resta nei documenti dell'utente, con la chiave. La pagina non lo elimina.

## Verifica

Su Linux, prove di `rusty-settings` e `nova-desktop`. In QEMU lo scenario `impostazioni-vpn`: file scelto, riassunto, password, collegamento a un server WireGuard simulato, interruttore dei Controlli rapidi, eliminazione, utente non amministratore. Alla fine Linux controlla le operazioni registrate e che nome, server e chiavi non si leggano né nel registro né tra i segreti.
