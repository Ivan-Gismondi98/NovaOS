# 0382 — Un riordino sposta solo ciò che l'utente ha visto e confermato

- **Stato:** Da rivedere: scelte di dettaglio della quinta tappa di un piano approvato il 30 dicembre 2026
- **Data:** 30 dicembre 2026
- **Approvata da:** Il piano dal responsabile del progetto, che la sera del 30 dicembre ha chiesto di proseguire con le opzioni consigliate; i dettagli sono in attesa
- **Riferimenti:** specifica, REV5, capitoli 1 e 4 (automazioni); [NOVA Assistant](0381-nova-assistant.md); [permessi e contesto](0380-permessi-e-contesto-dell-ai.md)

## Contesto

La specifica chiede automazioni, e vuole una conferma esplicita per ciò che è distruttivo o delicato. Un'automazione che parte da una frase può sbagliare cartella, e un documento può contenere ordini scritti per un'intelligenza artificiale. La prima automazione è il riordino di una cartella.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Chi decide dove va ogni file | **Regole fisse, per tipo o per mese** | Stesso risultato ogni volta, comprensibile, anche ad AI spenta |
| | Il modello, dal nome o dal contenuto | Più flessibile, ma i modelli piccoli sbagliano, e un file potrebbe dare ordini |
| Chi sposta | **RustyFiles, che può già scrivere nei documenti** | L'assistente resta senza accesso ai file, e «Annulla» è quello di sempre |
| | L'assistente | Servirebbe un permesso di scrittura in più |
| Conferma | **L'elenco esatto, prima di ogni riordino** | Si sa che cosa succede, e non serve fidarsi |
| | Solo il numero dei file | Non dice dove andrebbero |
| Cartella poco chiara | **Lo si dice, senza scegliere** | Due cartelle con lo stesso nome non si possono distinguere da qui |

## Decisione

- «Riordina la cartella Viaggi per data» fa aprire RustyFiles su quella cartella, con l'elenco degli spostamenti. Senza dire come, si riordina per tipo. Fino a «Sposta» non cambia nulla, e il pulsante in evidenza è «Annulla».
- Si spostano solo i file che stanno direttamente nella cartella, in sottocartelle. Restano dove sono le cartelle, i nomi nascosti, i collegamenti e i tipi sconosciuti. Nulla si elimina e nulla si sostituisce: se il nome è occupato, se ne usa uno con un numero.
- Prima di ogni spostamento si controlla che il file sia quello dell'elenco. Se è cambiato, il riordino si ferma lì e lo dice. Ciò che è arrivato dopo l'elenco non si tocca.
- Il registro `.riordini.txt`, tra i documenti, si scrive prima di spostare: se il computer si spegne a metà, si sa che cosa si stava facendo. Se non si può scrivere, non si sposta nulla. L'elenco successivo ricorda l'ultimo riordino.
- «Annulla» riporta tutto dov'era e toglie le cartelle create, se sono vuote.
- Dalle risposte del modello un riordino non parte e non si propone. La scrivania lo accetta solo da NOVA Assistant, come una pagina da mostrare: è la quarta richiesta che può fare, oltre alle tre della [decisione 0381](0381-nova-assistant.md).

## Conseguenze

- Al massimo 200 file per volta: di più non si leggerebbero. L'elenco lo dice, e si può ripetere.
- Il registro contiene nomi di file, e resta tra i documenti dell'utente. Oltre 64 kB si perdono le righe più vecchie.
- Non ci sono automazioni a orario, né regole scritte dall'utente.

## Verifica

Su Linux: nulla cambia finché non si conferma, con un documento che contiene l'ordine di cancellare tutto; nomi occupati; un file cambiato dopo l'elenco; cartelle con lo stesso nome o fuori dai documenti; annullamento.

In QEMU, scenario `riordino`: un elenco rifiutato, un riordino confermato e annullato, uno che resta. Alla fine si controllano i file sul disco e il registro.
