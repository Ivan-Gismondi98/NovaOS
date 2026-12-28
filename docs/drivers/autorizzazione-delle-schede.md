# Autorizzazione delle schede

Una scheda in un alloggiamento da cui si può togliere a computer acceso **resta ferma finché un amministratore non la autorizza**. Il motivo delle scelte è nelle decisioni [0220](../decisions/0220-schede-in-attesa.md) e [0221](../decisions/0221-schede-ricordate-e-revoca.md).

Si decide nella pagina [Schede collegate](../apps/impostazioni.md#schede-collegate) delle Impostazioni, dopo un avviso della scrivania. I motivi sono nella decisione [0219](../decisions/0219-pagina-delle-schede.md).

## Che cosa significa ferma

- Nessun driver parte, quindi la scheda non riceve comandi.
- Non raggiunge la memoria e non invia interrupt: il kernel glielo concede solo quando un driver la apre.
- Se ne legge soltanto l'identità: produttore, modello e tipo. Una scheda può mentire: sono un aiuto per riconoscerla, non una prova.

Senza una risposta non succede nulla, per quanto tempo passi. Con lo schermo bloccato non si può decidere.

## Quali schede

| Scheda | Regola |
|---|---|
| In un alloggiamento fisso | Si usa subito, come prima |
| Arrivata a computer acceso | Ferma |
| Presente all'avvio in un alloggiamento da cui si può togliere | Ferma |
| Quella con il disco da cui è partito il sistema | Si usa. Si cerca lì solo se il sistema non è su un disco fisso, una scheda alla volta; le altre si restituiscono, ferme |
| Scheda grafica presente all'avvio | Si usa: senza, nessuno vedrebbe che cosa autorizzare |

I dispositivi di una stessa scheda si autorizzano insieme. Uno che compare dopo la decisione conta come una scheda nuova.

Se il computer non può limitare la memoria che la scheda raggiungerebbe (VT-d o AMD-Vi assenti o spenti), la scheda compare come `NotIsolated` e **non si può autorizzare**.

## Autorizzare

1. `watch` avvisa quando l'elenco cambia, `card` lo legge.
2. Un amministratore scrive la password. Il servizio di [identità](../services/identita.md) dà un biglietto, con `AuthorizeDevice`, che vale una volta e solo per questo.
3. `allow` attiva la scheda. Da qui in poi tutto procede come in [Gestore dei dispositivi](gestore-dei-dispositivi.md#dispositivi-collegati-e-tolti).

`refuse` la lascia ferma e non richiede la password; un amministratore può cambiare idea.

Senza `is_permanent` l'autorizzazione vale finché la scheda viene tolta o il computer si spegne. Se il sistema riparte dopo un'interruzione, va chiesta di nuovo. L'elenco appartiene al computer, non alla sessione. Un ospite non lo riceve.

Decide `nova-system`: la sessione può solo chiedere, e un'applicazione non ha neanche il canale. I componenti della sessione che ne hanno bisogno, come le Impostazioni, ne ricevono uno con `share`: quattro in tutto.

## Ricordare una scheda

Con `is_permanent` la scheda si aggiunge a un elenco e da allora si attiva da sola, all'avvio e quando si ricollega. Si riconosce dal numero di serie PCI Express insieme a produttore, modello e tipo di **tutti** i suoi dispositivi: un'altra scheda dello stesso modello, o la stessa con un dispositivo in più, resta ferma.

- Senza un numero di serie, o se un'altra scheda collegata ha lo stesso, l'errore è `NoSerial`: si può autorizzare solo per una volta.
- Se l'elenco non si può scrivere, la scheda resta ferma (`NotSaved`).
- L'elenco è `schede/autorizzate.txt` nel volume dei dati: una riga per scheda con numero di serie, data e dispositivi, 64 al massimo. Lo legge e lo scrive solo `nova-system`. Se è danneggiato vale come vuoto, e nel registro compare `schede-illeggibili`.
- `known` lo legge, `forget` toglie una scheda che non è collegata.

Il numero di serie lo dichiara la scheda, quindi si può imitare: serve a non ripetere la domanda, non a fidarsi. La memoria di una scheda ricordata resta isolata come quella delle altre.

## Revocare

`revoke` richiede un biglietto, come `allow`. La scheda esce subito dall'elenco e passa da questi stati:

| Stato | Che cosa succede |
|---|---|
| `Closing` | I suoi dischi non si aprono più; quelli in uso rendono permanenti le modifiche e si chiudono. Vale anche per i dischi dietro un controller USB |
| `Refused` | Finito: i driver sono fermi e la scheda non raggiunge più la memoria |
| `Stuck` | Dopo 10 secondi un disco non ha ancora finito. Si continua ad attendere |

Da `Stuck` si esce quando il disco finisce, oppure con `stop`, che ferma la scheda senza attendere. **Le modifiche non ancora scritte si perdono**: chi lo offre deve prima dirlo all'utente.

Il disco del sistema non si può revocare (`System`). Un programma che stava usando la scheda riceve un errore, come se fosse stata tolta.

## Prove

In QEMU, scenario `schede-a-caldo`:

- sistema avviato da un disco che si può togliere, con un altro disco prima di lui: il primo resta fermo dopo la ricerca;
- scheda audio: nessun driver prima della decisione; biglietto inventato, già usato o per un'altra operazione; rifiuto e poi autorizzazione;
- rete, disco NVMe e controller USB: fermi, poi autorizzati e usati; la stessa scheda ricollegata va autorizzata di nuovo;
- scheda tolta mentre attende una decisione.

Alla fine Linux controlla le operazioni registrate.

Scenario `schede-ricordate`:

- scheda di rete nell'elenco, attiva fin dall'avvio; tolta e ricollegata si attiva da sola, mentre un'altra dello stesso modello nello stesso alloggiamento resta ferma;
- scheda dell'elenco che non è collegata, dimenticata;
- revoca con un biglietto inventato, del disco del sistema e di una scheda ferma, rifiutate; revoca della scheda di rete in uso, poi autorizzata di nuovo;
- disco senza numero di serie: non si può ricordare;
- **revoca durante una copia**: il disco si chiude, e la copia riceve un errore;
- disco troppo lento: dopo 10 secondi compare `Stuck`, poi si ferma su richiesta;
- controller USB revocato mentre si scrive sulla sua chiavetta.

Alla fine Linux controlla l'elenco, il registro e i file del disco: quelli di prima sono intatti, e la copia contiene solo ciò che si stava scrivendo.

Scenario `schede-non-isolate`: senza isolamento della memoria il sistema parte dal proprio disco, e un'altra scheda non si può autorizzare neanche con la password.

Le finestre si provano con lo scenario [`impostazioni-schede`](../apps/impostazioni.md#prove).

## Limiti

- I programmi non vengono avvisati prima di una revoca: ciò che non hanno ancora scritto va perso, come se la scheda fosse stata tolta.
- Una tastiera collegata solo a un controller USB che si può togliere non funziona finché non si autorizza il controller con un'altra tastiera. Quelli integrati nel computer sono fissi.
- L'ambiente di recupero non chiede: non ha utenti, e usa tutte le schede presenti all'avvio.
- Un computer può dichiarare rimovibile anche un alloggiamento interno: le schede che contiene vanno autorizzate.
- **Provato solo con schede simulate da QEMU.** Le prese Thunderbolt e USB4 non sono gestite.
