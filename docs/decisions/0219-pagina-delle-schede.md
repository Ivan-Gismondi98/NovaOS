# 0219 — Finestre per autorizzare le schede

- **Stato:** Piano approvato il 27 dicembre 2026; dettagli presi durante la delega della notte, da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Il Señor, il piano; dettagli da approvare
- **Riferimenti:** decisioni [0194](0194-autorizzazione-thunderbolt.md), [0220](0220-schede-in-attesa.md) e [0221](0221-schede-ricordate-e-revoca.md), che completa

## Contesto

Una scheda collegata a computer acceso resta ferma finché un amministratore non la autorizza. Mancava il modo di farlo dal desktop: senza, nessuna scheda nuova si potrebbe usare.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Avviso | Una notifica del sistema, con «Apri» | Non interrompe chi sta lavorando. Se scompare resta nell'elenco |
| Se nessuno risponde | La scheda resta ferma | Un avviso non scade mai in un sì |
| Dove si decide | Nella pagina «Schede collegate» delle Impostazioni | La password si scrive in un posto solo, e l'avviso non la chiede mai |
| Scelte | «Non autorizzare», già selezionata, «Solo questa volta» e «Autorizza sempre» | Come nel piano |
| Scheda che non si può riconoscere | «Autorizza sempre» non è disponibile, e la pagina dice perché | Non ha un numero di serie |
| Nome | Tipo, produttore e modello, con l'avvertenza che li dichiara la scheda | Una scheda può mentire |
| Revoca | Con password e conferma. Vale anche per le schede ricordate che non sono collegate | Ferma ciò che qualcuno potrebbe usare |
| Disco che non finisce di scrivere | Si attende. «Ferma lo stesso» compare dopo l'avviso sui dati che si perdono | Come nel piano |
| Altri utenti | Vedono le schede e l'avviso, ma non possono decidere | Una scheda vale per tutto il computer |
| «Apri» | Porta a questa pagina, anche con le Impostazioni già aperte (decisione [0248](0248-impostazioni-nel-launcher.md)) | La scheda si trova subito |

L'avviso scompare da solo quando la scheda viene tolta o qualcuno decide.

## Alternative

- **Una finestra con la password sopra alle altre.** Più rapida, ma abituerebbe a scrivere la password in una finestra comparsa da sola, che un'applicazione potrebbe imitare.
- **Decidere nella notifica.** Un clic sbagliato autorizzerebbe una scheda.

## Conseguenze

- Il gestore delle applicazioni dà un canale verso le schede alla scrivania e uno alle Impostazioni. Le applicazioni non lo ricevono.
- La scrivania legge l'elenco da un thread a parte, perché chi risponde può essere occupato.

## Verifica

Su Linux, prove di `rusty-settings` e `nova-desktop`. In QEMU lo scenario `impostazioni-schede`: vedere [Impostazioni](../apps/impostazioni.md#prove).
