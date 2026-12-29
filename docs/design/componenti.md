# Componenti delle applicazioni

Come un programma di NOVA OS mostra pulsanti, menu, campi ed elenchi in una finestra. Le scelte e i motivi sono nella [decisione 0100](../decisions/0100-componenti-nelle-finestre.md), le regole visive nel [Design System](NOVA_DESIGN_SYSTEM.md).

| Crate | Contenuto |
|---|---|
| `graphics/nova-ui` | Applicazione, finestra, eventi e ridisegno: è l'unico da cui dipende un programma |
| `graphics/nova-ui-core` | Componenti, disposizione, focus, albero semantico |
| `graphics/nova-renderer` | Disegno e aggiornamento delle sole zone cambiate |
| `graphics/nova-icons` | Icone approvate, incluse nel programma |
| `graphics/nova-ui-test` | Elenco della spesa usato dalle prove; non è un'applicazione del sistema |

![Elenco della spesa in una finestra di NOVA OS, in QEMU: menu in NOVA Pure, domanda in Cosmic, elenco in Deep Blue](prototipo/nova-os-componenti.jpg)

## Scrivere un'applicazione

Un'applicazione implementa `nova_ui::Application`:

1. `layers` descrive la schermata a partire dallo stato: la finestra e, sopra, un eventuale menu o domanda;
2. `act` riceve ciò che l'utente ha fatto, per esempio `Activate` o `Scroll`, e cambia lo stato;
3. `restyled` riceve il tema dell'utente, prima del primo disegno e a ogni cambiamento;
4. `shortcut` riceve le combinazioni di tasti che i componenti non usano;
5. `close` decide se la finestra si può chiudere subito.

Una griglia di caratteri, come quella di [RustyTerminal](../apps/rustyterminal.md), riceve invece ogni tasto in `grid`, anche quelli che altrove spostano il focus.

`nova_ui::run` apre la finestra e si occupa del resto, anche quando il servizio grafico si interrompe. Il tema viene dalle [preferenze dell'utente](../services/preferenze.md): un'applicazione non lo sceglie. Un esempio completo è in `graphics/nova-ui-test/src/lib.rs`.

## Uso

| Azione | Mouse | Tastiera | Tocco |
|---|---|---|---|
| Usare un componente | Clic | Tab, poi Invio o Spazio | Tocco |
| Scegliere in un elenco o in un menu | Clic | Frecce, poi Invio | Tocco |
| Scorrere | Rotellina o barra | Pag su, Pag giù; il focus resta sempre in vista | Trascinamento |
| Regolare un cursore | Trascinamento | Frecce, Inizio, Fine | Trascinamento |
| Chiudere un menu o una domanda | Clic fuori dal menu | Esc | Tocco fuori dal menu |

In una domanda che elimina qualcosa il focus parte da Annulla.

## Lettore schermo

`View::semantics` descrive la schermata senza disegnarla. Ogni componente comunica:

- **ruolo**, come pulsante, interruttore, campo, voce di elenco;
- **nome**, obbligatorio per ogni controllo;
- **stato**: valore, acceso o spento, scelto, occupato, non disponibile con il motivo, errore;
- **posto** nell'elenco o nel menu, e l'elenco che lo contiene, anche per le voci fuori vista.

Quando il lettore è acceso, `View::take_description` trasforma il componente in uso in una frase, e poi dice solo ciò che cambia:

| Azione | Frase |
|---|---|
| Arrivare in una finestra | «Impostazioni. Cerca, campo di testo» |
| Tab | «Contrasto aumentato, interruttore, spento» |
| Spazio | «acceso» |
| Frecce in un menu | «Spegni, voce di menu, 6 di 6» |
| Scrivere una lettera | «s» |
| Una password | «Password, campo protetto», poi «un carattere» |

Di una finestra di dialogo si dicono tutte le righe, poi il componente a cui risponderebbe Invio. Oltre i 750 byte il testo si accorcia, il componente no.

La frase passa dal servizio grafico, che accetta solo quelle della finestra in uso, e arriva a `services/nova-screen-reader`. Un'applicazione non deve fare nulla oltre a dare un nome ai componenti. Le scelte sono nella [decisione 0135](../decisions/0135-lettore-dello-schermo.md).

La voce è in italiano, `voice/nova-voice`, un programma a parte per la sua licenza: vedere la [decisione 0172](../decisions/0172-voce-italiana.md). Un carattere da solo si dice con il suo nome, come «punto» o «B maiuscola».

Su un computer con AVX2 e almeno 4 GB le frasi le dice una voce naturale, `voice/nova-natural-voice`, a cui `nova-voice` le passa. Se non è pronta entro 700 millisecondi parla eSpeak NG: vedere la [decisione 0275](../decisions/0275-voce-naturale.md).

Il lettore si accende nelle Impostazioni, pagina Aspetto, oppure con Ctrl+Sistema+Invio, anche prima dell'accesso e dal [supporto di installazione](../boot/supporto.md#lettore-dello-schermo). In una macchina virtuale su Windows la scorciatoia apre l'Assistente vocale di Windows, che la riceve per primo: lì il lettore si accende dalle Impostazioni di NOVA OS, pagina Aspetto. Lo scenario `voce` ascolta le frasi da una scheda audio; `lettore` usa invece una voce che scrive nel registro ciò che direbbe.

## Testo nei campi

| Azione | Effetto |
|---|---|
| Trascinare, Maiusc+frecce, Maiusc+Inizio o Fine | Seleziona |
| Due clic, tre clic, Ctrl+A | Una parola, tutto il testo, tutto il testo |
| Ctrl+Sinistra o Destra | Salta una parola; con Maiusc la seleziona |
| Ctrl+C, Ctrl+X, Ctrl+V | Copia, taglia, incolla. Una password si può solo incollare |
| Ctrl+Z; Ctrl+Y o Ctrl+Maiusc+Z | Annulla; ripete. In una password no: vedere la [decisione 0320](../decisions/0320-annullare-nei-campi-di-testo.md) |

Lo gestisce `View` di `nova-ui`: l'applicazione riceve le modifiche una alla volta, come se fossero scritte. Il lettore dello schermo dice che cosa è selezionato. Le scelte sono nella [decisione 0151](../decisions/0151-selezione-e-appunti-nei-campi.md).

## Che cosa dimostrano le prove

| Verifica | Dove |
|---|---|
| Ogni dispositivo usa l'intera applicazione in ognuno dei tre temi | Linux, `nova-ui-test` |
| Testo fino al 200% senza elementi tagliati | Linux |
| Ruolo, nome e stato di ogni elemento raggiungibile con Tab | Linux |
| Il ridisegno parziale coincide con quello completo | Linux |
| La finestra vera coincide con le immagini attese: mouse in NOVA Pure, tastiera in Cosmic, tocco in Deep Blue | QEMU, scenario `componenti` |
| Dopo l'interruzione del servizio grafico la finestra torna con lo stesso contenuto e si usa ancora | QEMU, scenario `componenti` |

Il confronto in QEMU ammette una differenza di 2 su 255 per colore e al massimo 8 punti isolati oltre questa soglia: ridisegnare a zone arrotonda alcuni bordi in modo diverso. Bordo e angoli della finestra, disegnati dal servizio grafico, sono esclusi qui e controllati dallo scenario `finestre`.

**Tocco in QEMU:** uno schermo tattile virtuale invia le posizioni esatte di un dito. Sono così verificati tocco, scorrimento e trascinamento di un cursore. Il tocco annullato dal sistema e un secondo dito sono provati solo su Linux.

**Richiedono uno schermo tattile fisico, e non sono verificati:**

- dimensione comoda dei componenti per un dito reale;
- soglia di 10 punti tra tocco e scorrimento, con il tremore di una mano;
- fluidità e ritardo dello scorrimento;
- contatti involontari, come il palmo.

## Limiti attuali

- Con il tocco non si seleziona il testo di un campo, e non c'è un menu con Copia e Incolla.
- Lo scorrimento si ferma appena si solleva il dito, senza inerzia.
- I menu restano dentro la finestra.
- Le finestre sono opache.
- Mancano schede, selezione multipla e animazioni.
