# 0135 — Lettore dello schermo

- **Stato:** Piano approvato; piano operativo e dettagli scelti dall'autore durante la delega della notte, da rivedere. La voce è nella decisione [0172](0172-voce-italiana.md)
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13
- **Riferimenti:** decisioni [0100](0100-componenti-nelle-finestre.md), [0109](0109-gesti-in-un-servizio.md) e [0134](0134-accesso-e-blocco.md)

## Contesto

Il responsabile del progetto ha chiesto che il lettore dello schermo sia «previsto nell'architettura fin dall'inizio», e ha lasciato alla tappa 13.10 la scelta della libreria vocale. I componenti comunicano già ruolo, nome e stato, ma nessuno li leggeva.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Dove sta | In un servizio a parte, che può ripartire | Un errore nella voce non deve fermare finestre e input |
| Che cosa riceve | Frasi già pronte, una alla volta | Non vede immagini, finestre, tasti o file |
| Chi prepara la frase | Il toolkit, dentro l'applicazione | Conosce il componente, e ogni applicazione la ottiene senza scrivere codice |
| Chi può parlare | Solo la finestra che riceve la tastiera. Il servizio grafico scarta le altre | Un'applicazione sullo sfondo non può farsi sentire, né a schermo bloccato |
| Che cosa si dice | Il componente intero quando ci si arriva, poi solo ciò che cambia. Arrivando in una finestra anche il suo nome, e il testo di una domanda | Meno parole, e nulla si perde |
| Mentre si scrive | Il carattere aggiunto o cancellato | Sentire ogni volta tutto il testo rallenta |
| Password | «Campo protetto», e «un carattere» a ogni tasto | Chi è vicino non deve scoprirla |
| Frase nuova | Interrompe quella in corso | Conta dove si è adesso |
| Se il lettore si interrompe | Il gestore lo riavvia, e la frase che lo ha fermato non si ripete | Un testo che lo blocca non deve bloccarlo per sempre |
| Come si accende | Preferenza `lettore-schermo` di ogni utente | Segue la persona, non il computer |

## La voce

La [decisione 0172](0172-voce-italiana.md) ne ha poi scelta una. All'inizio mancava, e nelle Impostazioni il lettore era visibile ma non disponibile. `services/nova-screen-reader` definisce ciò che serve, il tratto `Voice`; gli scenari lo provano con una voce che scrive nel registro ciò che direbbe.

La libreria da usare resta una scelta del responsabile del progetto, perché l'unica trovata in Rust con una voce italiana completa ha la licenza GPL-3.0.

## Alternative scartate

- **Consegnare al lettore l'albero di tutti i componenti.** Permette di esplorare anche ciò che non ha il focus, ma il lettore vedrebbe il contenuto di ogni finestra. Si potrà aggiungere per la sola finestra in uso.
- **Farlo parlare dal servizio grafico.** Un processo in meno, ma la voce occuperebbe quello che muove il puntatore.

## Conseguenze

- Le applicazioni che non usano il toolkit restano mute, come quelle per Linux.
- Si sentono solo i componenti raggiungibili con la tastiera. Paragrafi, risultati di una ricerca che cambiano e notifiche non si annunciano ancora.
- Prima dell'accesso il lettore è spento: la preferenza appartiene a un utente che non è ancora noto. Lo accende una scorciatoia, vedere la [decisione 0172](0172-voce-italiana.md).
- Quanto le frasi siano comode va giudicato da chi usa davvero un lettore, con la voce.
