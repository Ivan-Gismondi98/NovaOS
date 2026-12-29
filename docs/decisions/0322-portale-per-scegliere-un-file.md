# 0322 — Il portale di Linux per scegliere un file

- **Stato:** Da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** ancora nessuno. NotepadRR è tra le applicazioni approvate per RustyStore; questa scelta è dell'autore
- **Riferimenti:** decisioni [0205](0205-finestra-per-scegliere-un-file.md), [0232](0232-pulseaudio-per-i-programmi-linux.md) e [0321](0321-scegliere-un-file-nei-programmi-linux.md)

## Contesto

La decisione 0321 fa aprire la finestra di NOVA OS ai programmi che usano `zenity`, e rimanda il servizio di Linux, `xdg-desktop-portal`, a quando servirà. NotepadRR usa solo quello: senza, un testo nuovo non si può salvare. Lo usano anche altri programmi con finestre recenti.

Il servizio si raggiunge con D-Bus, un sistema di messaggi tra programmi.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Che cosa trova il programma | Una presa che sembra quella di D-Bus, `/tmp/bus-0`, con dietro il solo portale | Come per finestre e suono: nessun servizio in comune tra i programmi, e nessun privilegio in più |
| Dove si traduce | Nel processo del programma, in `compat/nova-linux-bus` | Un errore danneggia solo chi lo provoca. Il componente non fa chiamate al sistema, quindi si prova su Linux |
| Quale finestra | Quella della decisione 0321, con le stesse regole | L'utente ne vede una sola |
| Chi la può usare | Chi ha le finestre e il permesso di leggere i documenti. Per gli altri la presa non esiste | Dal percorso si conoscono i nomi delle cartelle |
| Che cosa risponde al resto | Che non c'è: notifiche, stampa, password e altri programmi | I programmi sanno farne a meno, e nessuna funzione risulta presente se non lo è |

## Alternative

- **Un bus vero, condiviso.** Permetterebbe ai programmi di parlarsi senza che l'utente lo sappia, e sarebbe un servizio in più da proteggere.
- **Portare in NOVA OS `dbus-daemon` e `xdg-desktop-portal`.** Sono in C, e aprirebbero comunque una finestra diversa da quella di sistema.

## Altre richieste di NotepadRR

- **Accorgersi di essere già aperto.** All'avvio il programma offre una presa locale agli altri. In NOVA OS può farlo, ma gli altri non la vedono e nessuno si collega: due finestre aperte separatamente non si conoscono.
- **Non sostituire un file.** Chi salva può chiedere che lo spostamento finale fallisca se il nome esiste già. Il servizio dei file ora offre questa richiesta, `RenameNew`: controlla ed esegue in un solo passo, quindi un file creato nel frattempo da altri non va perso.

- **Sapere il formato.** Con il file scelto il programma riceve anche il gruppo a cui appartiene, come «Documenti di Word»: WordCraft ne ricava il formato in cui salvare. La finestra di NOVA OS non fa scegliere il gruppo, quindi vale il primo a cui il nome corrisponde, altrimenti quello proposto dal programma.

## Conseguenze

- Chi conosce sia il portale sia `zenity` usa il portale, se può.
- Una richiesta che non si capisce chiude la connessione, non il programma.

## Limiti

- Una cartella si sceglie dalla [decisione 0326](0326-file-osservati-sveglie-e-prese.md) in poi. Si apre un file alla volta, come nella decisione 0321.
- Valgono al massimo quattro finestre chieste insieme dallo stesso programma. La finestra di sistema è comunque una sola.
- Non si scambiano file aperti attraverso la presa.

## Verifica

Su Linux: `RenameNew` sul volume; scelta, rinuncia, filtri, nomi proposti, richieste errate e ventimila messaggi alterati a caso; una prova a mano con `gdbus`, `dbus-send` e la libreria originale di D-Bus. In QEMU: lo scenario `notepadrr` salva un testo dalla finestra di sistema e lo rilegge; `linux` prova la presa offerta e lo spostamento che non sostituisce.
