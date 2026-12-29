# 0294 — Servizio Wi-Fi e scheda radio simulata

- **Stato:** Da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** il responsabile del progetto ha approvato il piano del Wi-Fi e le prime quattro tappe il 29 dicembre 2026. Le scelte qui sotto sono proposte con la seconda
- **Riferimenti:** Fase 10 della roadmap; specifica, cap. 13.5; decisioni [0033](0033-schede-di-rete.md) e [0293](0293-wifi-wpa2.md)

## Contesto

La libreria della decisione 0293 parla con un router, ma nessun programma di NOVA OS la usa. QEMU non simula schede Wi-Fi, e la scheda del primo computer reale non è ancora nota. Il collegamento va comunque provato dentro NOVA OS, con un router che non sia stato scritto dal progetto.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Programmi | Tre, separati: driver della radio, servizio `wifi`, servizio `rete` | Il driver non vede la password; il servizio di rete non vede né la password né la radio |
| Tra driver e servizio | Un protocollo minimo, `drivers/nova-radio`: descrizione, apertura e cambio di canale. I messaggi passano come quelli di una scheda Ethernet | Un driver nuovo deve solo trasmettere e ricevere |
| Verso il servizio di rete | Una porta uguale a quella di una scheda con il cavo, «collegato» quando lo è la rete | Indirizzi, connessioni e firewall non cambiano |
| Cavo e Wi-Fi | Uno alla volta. Il cavo, se è collegato, ha la precedenza; il Wi-Fi resta collegato | Il cavo è di solito più veloce e stabile |
| Chi sceglie la rete | La sessione di un utente, mai un ospite né un'applicazione | La rete vale per tutto il computer |
| Password | Resta nella memoria del servizio, e si perde allo spegnimento | La conservazione cifrata arriva con la pagina delle Impostazioni, nella quarta tappa |
| Dopo un'interruzione | Il servizio cerca da solo la rete scelta e si ricollega | È ciò che ci si aspetta quando ci si allontana e si torna |
| Registro delle operazioni | Chi ha scelto una rete e con quale esito, non il suo nome | Il nome può rivelare dove si trova il computer |
| Radio nelle prove | Una scheda Ethernet di QEMU che porta messaggi Wi-Fi. Il suo driver c'è solo nell'immagine della prova | Un sistema vero non deve scambiare una scheda Ethernet per una Wi-Fi |
| Router nelle prove | Linux con `hostapd` in un'altra macchina virtuale | È il programma usato da molti router veri, e non condivide nulla con il codice del progetto |

## Alternative

- **Protocollo Wi-Fi nel driver:** un programma in meno, ma ogni driver conterrebbe password e chiavi, e la parte più delicata andrebbe ripetuta o collegata a ognuno.
- **Protocollo Wi-Fi nel servizio di rete:** un errore nei messaggi radio, che chiunque può inviare, darebbe accesso a tutte le connessioni.
- **Router scritto dal progetto:** più leggero, ma ripeterebbe gli stessi errori di interpretazione.

## Conseguenze

- Per una scheda vera basta un driver che segua `drivers/nova-radio`.
- Passare dal Wi-Fi al cavo, o viceversa, cambia indirizzo: le connessioni aperte si chiudono.
- La prova scarica circa 150 MB di pacchetti di Ubuntu, con impronte fissate nel codice. Restano in `target/nova/` e non entrano in NOVA OS.

## Verifica

Scenario `wifi`: vedere [Prove](../network/wifi.md#prove).
