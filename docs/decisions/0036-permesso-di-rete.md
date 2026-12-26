# 0036 — Permesso di rete

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 13.3 e 13.12; decisioni [0030](0030-permessi.md) e [0035](0035-collocazione-della-rete.md)

## Contesto

Il servizio di rete deve partire con il sistema e raggiungere solo le applicazioni che ne hanno il permesso. La specifica lascia aperto il modello del firewall.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Applicazione del permesso | **Canale verso il servizio consegnato solo a chi ha il permesso** | Come per i documenti: chi non lo ha non può nemmeno chiedere |
| | Controllo nel servizio a ogni connessione | Servirà per limitare gli indirizzi; da solo si può dimenticare |
| Canale di un'applicazione | **Uno proprio, chiesto dalla sessione** | Limiti e connessioni separati; la sessione può terminare prima |
| Dettaglio | **Un solo permesso, tutto o niente** | Un elenco di indirizzi richiede i nomi e un'interfaccia per sceglierli |
| Dispositivo di un servizio | **Dichiarato nel file del servizio** (`dispositivo = rete`) | Il programma iniziale consegna il driver solo a chi lo dichiara |
| Computer senza scheda utilizzabile | **Il servizio non parte, il resto funziona** | La rete non è indispensabile |

## Decisione

Come descritto in [Servizio di rete](../network/servizio-di-rete.md). Il firewall, con regole per indirizzo e profili di rete, resta una decisione aperta.

## Conseguenze

- Se il servizio di rete si interrompe, le applicazioni già avviate perdono la rete finché non ripartono. Serve un modo per ricollegarle.
- Un permesso ritirato vale dall'avvio successivo, come gli altri.

## Verifica

`cargo nova run --scenario permessi`: la stessa applicazione usa la rete solo dopo il consenso. `--scenario sistema`: il sistema parte senza scheda di rete.
