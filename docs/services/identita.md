# Identità: utenti, gruppi e accesso

Il servizio `identita` conosce gli utenti, controlla le password e dice a ogni programma per conto di chi lavora. Tutto resta sul computer: non servono rete né account esterni. Le scelte e i motivi sono nella [decisione 0029](../decisions/0029-identita.md).

| Parte | Compito |
|---|---|
| `services/nova-accounts` | Elenco di utenti e gruppi, password, attese dopo gli errori; si prova su Linux |
| `services/nova-identity-protocol` | Messaggi, ruoli e motivi di rifiuto |
| `services/nova-identity` | Il servizio, unico ad avere la cartella `identita` |
| `services/nova-identity-client` | Accesso al servizio per i programmi |
| `userland/nova-session` | Sessione provvisoria |

## Utenti e ruoli

| Ruolo | Che cosa può fare |
|---|---|
| Amministratore | Ciò che fa un utente standard e, ripetendo la password, gestire utenti e gruppi per 5 minuti |
| Standard | Usare la propria sessione e cambiare la propria password |
| Ospite | Una sessione senza password, che alla fine non lascia nulla |

- Il primo utente creato è amministratore. Ne resta sempre almeno uno.
- **Essere amministratore non dà diritti alla sessione**: servono solo per il canale di amministrazione, che è separato e scade.
- Ogni utente ha un numero che non viene mai riusato, nemmeno dopo l'eliminazione.
- Un nome ha lettere minuscole, cifre e trattini. `ospite`, `sistema`, `amministratore` e `sconosciuto` sono riservati.
- Utenti e gruppi sono al massimo 64 per tipo.

## Un canale, un ruolo

Il servizio non chiede mai "chi sei?": lo dice il canale da cui arriva la richiesta.

| Canale | Lo riceve | Permette |
|---|---|---|
| Sistema | Programma iniziale | Chiedere un canale di accesso, aprire sessioni |
| Accesso | Programma che chiede nome e password | Creare il primo utente, accedere, entrare come ospite |
| Sessione | Sessione dell'utente | Sapere chi è, controllare e cambiare la propria password. Se un amministratore [lo ha scelto](#installare-senza-password), autorizzare un'installazione |
| Amministrazione | Sessione di un amministratore, dopo la password | Gestire utenti e gruppi, autorizzare l'[installazione](../apps/pacchetti.md#installazione) di applicazioni |
| Pacchetti | Servizio dei pacchetti | Sapere quale amministratore ha rilasciato un'autorizzazione |

Il ruolo di un canale non può crescere. Quello di amministrazione viene controllato a ogni richiesta: chi perde il ruolo perde subito i diritti.

## Accesso

```text
programma di accesso ── nome e password ──> identita
        │ <──────────── biglietto ─────────────┘
        └── biglietto ──> programma iniziale ── biglietto ──> identita
                                 │ <── utente e canale della sessione ──┘
                                 └── avvia la sessione
```

Il biglietto è un numero casuale di 16 byte, vale una volta sola e per un minuto. Il programma di accesso non può quindi aprire una sessione senza una password corretta, e non riceve il canale dell'utente.

Se `programmi/accesso` non è sul disco si apre una sola sessione come ospite.

### Schermata di accesso

`graphics/nova-login` è il programma `/programmi/accesso`. Il programma iniziale lo avvia prima di ogni sessione e quando l'utente blocca lo [schermo](../display/finestre.md#schermo-bloccato), e gli dice che cosa chiedere:

| Situazione | Che cosa mostra |
|---|---|
| Il computer non ha utenti | Nome e password, scritta due volte, del primo amministratore |
| Nessuno è entrato | Nome e password, "Ospite", "Riavvia" e "Spegni" |
| Lo schermo è bloccato | La sola password di chi l'ha bloccato |

La password compare come punti, anche per un lettore dello schermo. La schermata mostra la [disposizione della tastiera](../design/NOVA_INTERACTION_SETTINGS.md#disposizione-dei-tasti) in uso, che si può cambiare. Dopo ogni risposta la schermata termina: chi avvia il sistema riscatta il biglietto, e per lo sblocco controlla che sia dello stesso utente. Se la schermata si interrompe a schermo bloccato ne parte un'altra, dopo un'attesa che cresce fino a 10 secondi, e lo schermo resta bloccato. Le scelte sono nella [decisione 0134](../decisions/0134-accesso-e-blocco.md).

## Password

- Da 8 caratteri a 128 byte, diverse dal nome.
- Si conserva solo metà del risultato di Argon2id: 19 MiB di memoria, 2 passaggi, 16 byte casuali per utente. I costi sono salvati con ogni password, quindi si potranno aumentare.
- L'altra metà è la chiave che apre i [segreti](segreti.md) dell'utente: non viene mai salvata.
- Dopo 5 errori sullo stesso nome si attende: 30 secondi, poi il doppio a ogni errore, fino a 15 minuti. Gli altri utenti non sono coinvolti.
- Per un nome inventato valgono gli stessi tempi, le stesse risposte e le stesse attese: così non si scopre quali utenti esistono.
- La memoria dei messaggi viene azzerata dopo ogni risposta.

I numeri casuali arrivano dal processore o, se non li offre, [dal kernel](../kernel/processi.md#numeri-casuali). Se nessuno dei due ne ha, il servizio rifiuta di creare password e biglietti.

## Installare senza password

Un amministratore può scegliere, dal canale di amministrazione, che la propria sessione autorizzi le installazioni senza riscrivere la password. All'inizio non è così per nessuno.

- Il biglietto che si ottiene ha uno scopo a parte: il servizio dei pacchetti lo accetta solo per installare, e quello degli aggiornamenti lo rifiuta.
- La scelta è in `identita/senza-password.txt`, con il numero di chi l'ha fatta. Se il file manca o è alterato, la password serve a tutti.
- Chi perde il ruolo di amministratore o viene eliminato perde anche la scelta.

I motivi sono nella [decisione 0341](../decisions/0341-installare-senza-password.md).

## Cartelle personali

La sessione vede come `/dati` solo la cartella del proprio utente, `utenti/<numero>` sul volume. Non riceve quella degli altri, quindi non può chiederla.

La cartella dell'ospite viene eliminata prima e dopo ogni sessione. Se il computer si spegne nel mezzo, l'eliminazione si completa alla sessione successiva dell'ospite.

## File degli utenti

`identita/account.txt` è un testo. Una modifica si scrive in un secondo file, che poi sostituisce il primo: un'interruzione lascia l'elenco precedente o quello nuovo.

Un file alterato ferma il servizio. Non diventa mai un elenco vuoto, che permetterebbe a chiunque di creare un nuovo amministratore.

## Operazioni registrate

Nel [registro delle operazioni](registro-delle-operazioni.md), con l'esito: `accesso`, `sblocco`, `amministrazione`, `password-modificata`, `password-sostituita`, `account-creato`, `account-eliminato`, `ruolo-modificato`, `gruppo-creato`, `gruppo-eliminato`, `membro-aggiunto`, `membro-tolto`, `registro-letto`, `installa-senza-password`, `password-per-installare`. Un nome che non esiste compare come `sconosciuto`, perché potrebbe essere una password scritta nel posto sbagliato.

## Prove

Su Linux: nomi e password non validi, elenco salvato e riletto, file alterati in ogni riga, ultimo amministratore, numeri mai riusati, attese crescenti, messaggi errati, un risultato di riferimento di Argon2id.

In QEMU, scenario `identita`: `userland/nova-identity-test` sostituisce accesso e sessione. Crea due utenti e un gruppo, usa ogni ruolo e tenta ciò che gli è vietato, provoca le attese, presenta un biglietto falso. Alla fine Linux controlla elenco, cartelle personali e registro. Lo scenario `sistema` prova la sessione dell'ospite e i riavvii.

In QEMU, scenario `accesso`: la vera schermata, usata con mouse e tastiera e confrontata punto per punto con le immagini attese. Il primo utente si crea, scrive un testo in un'applicazione e blocca lo schermo, dove passa alla tastiera americana. Clic e tasti non raggiungono la sessione; poi si interrompono il servizio grafico e la schermata, e lo schermo resta bloccato. Con la password il testo è ancora lì. Seguono un secondo utente, un ospite e lo spegnimento dalla schermata.

## Limiti attuali

- **Il disco non è cifrato.** Chi lo legge da un altro computer vede i file di tutti, e può cambiare l'elenco degli utenti.
- Se il servizio si riavvia, le attese dopo gli errori ripartono da zero.
- Chiunque possa tentare l'accesso può far scattare l'attesa per un utente di cui conosce il nome.
- Il servizio risponde a una richiesta per volta: durante il controllo di una password, circa un quarto di secondo in QEMU, gli altri attendono.
- La cartella di un utente eliminato resta sul disco.
- Non si può recuperare una password dimenticata: solo un altro amministratore può sostituirla, e i segreti dell'utente vanno persi.
- C'è una sola sessione alla volta, senza cambio rapido.
- Gli altri servizi non possono chiedere chi è un utente. Quelli dei [permessi](permessi.md) e dei [segreti](segreti.md) lo sanno dal programma iniziale.
