# 0312 — Reti Wi-Fi nelle Impostazioni e password conservate

- **Stato:** Da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** il responsabile del progetto ha approvato il piano del Wi-Fi e le prime quattro tappe il 29 dicembre 2026. Le scelte qui sotto sono proposte con la quarta
- **Riferimenti:** Fase 10 della roadmap; specifica, cap. 13.5; decisioni [0031](0031-segreti.md), [0217](0217-pagina-vpn.md) e [0294](0294-servizio-wifi.md)

## Contesto

Il servizio Wi-Fi sa collegarsi, ma nessuna finestra permette di scegliere la rete e la password si perde allo spegnimento. La specifica vuole le credenziali nel servizio dei segreti, le reti nascoste e nessun collegamento automatico alle reti aperte.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Dove | Una pagina «Wi-Fi» tra «Rete» e «VPN», e un interruttore nei Controlli rapidi | Come per le VPN: si sceglie una volta, si accende spesso |
| Password | Tra i segreti dell'utente che la scrive, solo dopo che la rete l'ha accettata | Una password sbagliata non va conservata, e sul disco non si legge nulla |
| Chi vede le reti conservate | Solo quell'utente. La sessione ne riceve i nomi, mai le password | Il nome di una rete può rivelare dove si è stati |
| Ritorno automatico | Dopo l'accesso, verso la rete conservata con il segnale più forte. Se non riesce si riprova ogni 30 secondi | È ciò che ci si aspetta quando si riaccende il computer |
| Dopo «Scollega» | Nessun ritorno automatico fino al prossimo accesso | L'utente ha deciso di restare senza rete |
| Dopo l'uscita | Il computer resta collegato, ma il servizio non può più leggere i segreti | La rete vale per tutto il computer |
| Reti aperte | Si scelgono ogni volta, dopo un avviso, e non si conservano | Chiunque può accenderne una con lo stesso nome |
| Reti nascoste | Si scrive il nome. Il computer le chiama per nome solo se sono state aggiunte così | Chi è vicino sente quel nome: non va diffuso quello delle altre reti |
| WPA3 | Si ricorda se la rete lo offriva, e da allora non si accetta meno | Un estraneo potrebbe imitarla con il solo WPA2 |
| Chi può scegliere | Ogni utente, anche non amministratore; non l'ospite | Come nella decisione 0294 |

## Alternative

- **Password comuni a tutti gli utenti:** il computer si collegherebbe già alla schermata di accesso, ma la chiave dovrebbe stare sul disco senza la protezione di una password.
- **Una sezione della pagina Rete:** meno voci nell'elenco, ma la pagina ha già indirizzi, firewall e nomi cifrati.

## Conseguenze

- Prima dell'accesso il Wi-Fi non è collegato.
- Due utenti della stessa casa scrivono la password una volta ciascuno.
- Il gestore delle applicazioni attende un canale in più: le applicazioni aperte insieme passano da 20 a 19 al massimo.
- Nei Controlli rapidi una scelta fatta mentre lo stato si rileggeva andava persa. Ora parte appena la lettura finisce, anche per le VPN.

## Verifica

Scenari `wifi` e `impostazioni-wifi`: vedere [Prove](../network/wifi.md#prove).
