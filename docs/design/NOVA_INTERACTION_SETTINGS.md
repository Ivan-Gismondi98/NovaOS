# Impostazioni di interazione

La pagina "Interazione e gesti" di [RustySettings](../apps/impostazioni.md). I requisiti sono nella REV17, cap. 3 e 8, le scelte nella [decisione 0130](../decisions/0130-gesti-scelti-dall-utente.md).

![Pagina "Interazione e gesti" di NOVA OS: elenco dei gesti in NOVA Pure e scelta di un'operazione in NOVA Deep Blue](prototipo/nova-os-gesti.jpg)

*Schermate reali in QEMU, affiancate.*

## Che cosa si può scegliere

| Voce | Nome nel file | Valori | Iniziale |
|---|---|---|---|
| Profilo | `profilo` | `standard`, `macos`, `tocco`, `minimo` | `standard` |
| Scorrimento naturale | `scorrimento-naturale` | `attivo`, `spento` | Dal profilo |
| Tempo del doppio clic | `doppio-clic` | Millisecondi | `500` |
| Solo gesti semplici | `solo-gesti-semplici` | `attivo`, `spento` | `spento` |
| Tre o quattro dita, in quattro direzioni | `gesto` | Una delle dodici operazioni | Dal profilo |

Il file è `preferenze/<numero dell'utente>-gesti.txt`. Contiene soltanto le righe `gesto` che l'utente ha cambiato rispetto al profilo. `durate` e `movimento`, che allungano le pressioni e tollerano un movimento più ampio, sono già nel formato: la pagina non li mostra perché nessuna applicazione li usa ancora.

## Dalla scelta al gesto

```text
Impostazioni ── cambia ──> preferenze ── avviso ──> programma iniziale ──> servizio grafico ──> servizio dei gesti
```

Se il servizio dei gesti si interrompe, il servizio grafico gli consegna di nuovo le scelte alla ripartenza.

## Tornare indietro

- Scegliere un profilo toglie le modifiche fatte a mano.
- **Ctrl+Alt+Esc** riporta al profilo Standard fino alla fine della sessione, anche se una finestra non risponde. Le scelte salvate restano.
- Ogni operazione assegnabile a un gesto si raggiunge anche con il mouse o con la tastiera.

## Prove

Su Linux: formato, valori errati, modifiche tutte o nessuna, pagina con ogni profilo e con il testo grande, ricerca.

In QEMU, scenario `gesti`, con uno schermo tattile virtuale:

- `mario` assegna le Applicazioni a tre dita verso l'alto e il gesto apre subito il launcher;
- `anna` non trova le scelte di `mario`: per lei lo stesso gesto non fa nulla, finché non gli assegna le notifiche;
- con Ctrl+Alt+Esc il gesto di `anna` torna senza effetto;
- dopo lo spegnimento, sul disco ci sono le scelte di ciascuno.

**Servono dispositivi fisici** per giudicare comodità, tempi e soglie, e per il touchpad, che QEMU non offre.

## Limiti attuali

- Clic e pressione prolungata non si possono riassegnare.
- Mancano un'area di prova, i profili con un nome proprio, l'esportazione e l'importazione.
- Il tempo del doppio clic vale per la barra del titolo delle finestre. I componenti delle applicazioni usano ancora quello iniziale.
