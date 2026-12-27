# Autorizzazione delle schede

Una scheda in un alloggiamento da cui si può togliere a computer acceso **resta ferma finché un amministratore non la autorizza**. Il motivo delle scelte è nella decisione [0220](../decisions/0220-schede-in-attesa.md).

**Manca ancora la finestra con cui decidere:** oggi può farlo solo un programma che usa `nova-device-access-client`, e nessuna applicazione del sistema lo fa.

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

L'autorizzazione vale finché la scheda viene tolta o il computer si spegne. Se il sistema riparte dopo un'interruzione, va chiesta di nuovo. L'elenco appartiene al computer, non alla sessione. Un ospite non lo riceve.

Decide `nova-system`: la sessione può solo chiedere, e un'applicazione non ha neanche il canale.

## Prove

In QEMU, scenario `schede-a-caldo`:

- sistema avviato da un disco che si può togliere, con un altro disco prima di lui: il primo resta fermo dopo la ricerca;
- scheda audio: nessun driver prima della decisione; biglietto inventato, già usato o per un'altra operazione; rifiuto e poi autorizzazione;
- rete, disco NVMe e controller USB: fermi, poi autorizzati e usati; la stessa scheda ricollegata va autorizzata di nuovo;
- scheda tolta mentre attende una decisione.

Alla fine Linux controlla le operazioni registrate.

Scenario `schede-non-isolate`: senza isolamento della memoria il sistema parte dal proprio disco, e un'altra scheda non si può autorizzare neanche con la password.

## Limiti

- Mancano la finestra, l'autorizzazione permanente e la revoca: sono le tappe successive.
- Una tastiera collegata solo a un controller USB che si può togliere non funziona finché non si autorizza il controller con un'altra tastiera. Quelli integrati nel computer sono fissi.
- L'ambiente di recupero non chiede: non ha utenti, e usa tutte le schede presenti all'avvio.
- Un computer può dichiarare rimovibile anche un alloggiamento interno: le schede che contiene vanno autorizzate.
- **Provato solo con schede simulate da QEMU.** Le prese Thunderbolt e USB4 non sono gestite.
