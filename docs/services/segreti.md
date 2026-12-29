# Segreti degli utenti

Il servizio `segreti` conserva password, chiavi e altre credenziali che sessione e applicazioni gli affidano. Sul disco sono cifrati: senza la password dell'utente non si leggono, nemmeno spostando il disco in un altro computer. Le scelte e i motivi sono nella [decisione 0031](../decisions/0031-segreti.md).

| Parte | Compito |
|---|---|
| `services/nova-secrets` | Cifratura e formato del file; si prova su Linux |
| `services/nova-secrets-protocol` | Messaggi, ruoli e motivi di rifiuto |
| `services/nova-secrets-service` | Il servizio, unico ad avere la cartella `segreti` |
| `services/nova-secrets-client` | Accesso al servizio per i programmi |

## Dalla password ai segreti

```text
password ── Argon2id ──┬── metà salvata, per controllare la password
                       └── chiave dell'utente, mai salvata ──> apre la chiave dei segreti ──> segreti
```

- Il servizio di [identità](identita.md) controlla la password e consegna la chiave al servizio dei segreti, che non conosce la password. Dalla metà salvata la chiave non si ricava.
- I segreti hanno una chiave casuale propria. Al cambio della password si cifra di nuovo solo quella: i segreti restano leggibili. Durante il cambio valgono la chiave precedente e la nuova, così un'interruzione non li fa perdere.
- Alla fine dell'ultima sessione dell'utente il servizio azzera chiavi e segreti in memoria. Lo fa anche se dopo un accesso, per due minuti, non si apre una sessione.
- Se il file è alterato, o il servizio si interrompe dopo l'avvio, l'utente accede lo stesso.

La cifratura è XChaCha20-Poly1305, che riconosce anche ogni modifica. Un file non si può copiare da un utente a un altro.

## Chi vede che cosa

| Canale | Lo riceve | Permette |
|---|---|---|
| Identità | Servizio di identità | Aprire i segreti di un utente, aggiungere una chiave, eliminarli con l'utente |
| Sistema | Programma iniziale | Aprire e chiudere sessioni, anche per un servizio |
| Servizio | Servizio che agisce per l'utente, come la [VPN](../network/vpn-wireguard.md) | Usare soltanto i segreti che ha salvato per quell'utente. La sessione non li vede |
| Sessione | Sessione dell'utente | Usare i propri segreti, chiedere il canale di un'applicazione, eliminare tutto |
| Applicazione | Applicazione avviata con `nova-launcher` | Usare soltanto i propri segreti |

**Un'applicazione non vede i segreti delle altre, né quelli della sessione.** Un'applicazione scaricata è diversa da una installata con lo stesso nome. Poiché trova soltanto ciò che ha salvato lei, non serve un permesso. La risorsa `credenziali` dei [permessi](permessi.md) riguarderà quelle condivise, che ancora non esistono.

L'ospite ha segreti solo in memoria, che spariscono con la sessione.

## Stato

| Stato | Significato |
|---|---|
| Aperti | Si possono usare |
| Chiusi | Serve la password, per esempio perché il servizio è ripartito |
| Illeggibili | La password è corretta, ma non li apre: un amministratore l'ha sostituita, oppure il file è alterato |

Un amministratore che sostituisce la password di un altro utente non ottiene quindi i suoi segreti. Se sono illeggibili si può solo ricominciare, eliminandoli: il servizio non lo fa mai da solo.

## Limiti

Un nome ha fino a 64 byte e un segreto fino a 768. Ogni applicazione ne ha al massimo 32, e quelli di un utente occupano fino a 128 KiB.

## File e registro

`segreti/<numero dell'utente>.txt` contiene la chiave cifrata e il contenuto cifrato. Una modifica si scrive in un secondo file, che poi sostituisce il primo. Il file rivela solo quanto spazio occupano i segreti, non i loro nomi.

Nel [registro delle operazioni](registro-delle-operazioni.md) finiscono `segreti-illeggibili` e `segreti-eliminati`, con il numero dell'utente. Nomi e contenuti non vengono mai registrati.

## Prove

Su Linux: ogni byte alterato viene riconosciuto, chiave errata, file di un altro utente, cambio della chiave, limiti, separazione delle applicazioni, messaggi errati.

In QEMU:

- scenario `permessi`: il primo utente trova un file illeggibile e ricomincia. Sessione e applicazioni salvano un segreto e lo ritrovano nella sessione successiva e dopo il cambio della password, senza vedere quelli altrui. Alla fine Linux cerca i loro testi in tutto il volume e non li trova;
- scenario `identita`: eliminando un utente si eliminano anche i suoi segreti.

## Limiti attuali

- Si proteggono solo i segreti: gli altri file dell'utente non sono cifrati.
- I numeri casuali arrivano dal processore o [dal kernel](../kernel/processi.md#numeri-casuali). Se nessuno dei due ne ha, il servizio non salva nulla.
- Chi può scrivere sul disco può rimettere un file precedente, o eliminarlo, senza che il servizio lo riconosca.
- Chi ha una password debole ha segreti deboli: Argon2id rallenta i tentativi, non li impedisce.
- Se il servizio si riavvia, la sessione aperta perde i segreti fino al prossimo accesso.
- I segreti restano aperti per tutta la sessione, anche a schermo [bloccato](../decisions/0134-accesso-e-blocco.md).
- Per usare una credenziale l'applicazione deve leggerla. Un servizio che firmi al suo posto arriverà con la rete.
- Il chip di sicurezza del computer (TPM) non viene usato.
