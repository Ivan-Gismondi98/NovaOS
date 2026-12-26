# NOVA OS — Complete Sound Pack

Questo pacchetto contiene tutti gli effetti sonori NOVA OS attualmente catalogati:
- 9 asset già approvati in precedenza, copiati senza modificarne l'audio;
- nuovi effetti concept per completare l'inventario;
- suoni realistici e discreti per le interazioni desktop, disattivati per default.

## Struttura
- `audio/boot/` e `audio/shutdown/`: avvio e spegnimento.
- `audio/system/`: sessione, notifiche, dispositivi, rete, batteria, file/backup, aggiornamenti.
- `audio/interface/`: feedback facoltativi per finestre e controlli.
- `docs/NOVA_SOUND_CATALOG.csv` e `.json`: catalogo degli eventi e stato predefinito.

Formato degli asset generati in questo pacchetto: WAV stereo, PCM 16-bit, 48 kHz.
I nove asset preesistenti mantengono il loro formato originale.

## Politica predefinita
- Suoni essenziali attivi: avvio, spegnimento, blocco/sblocco, notifica, errore, USB, cestino, avvisi importanti, batteria scarica/critica, rete persa, errore dispositivo, fallimenti di aggiornamento/backup.
- Suoni secondari disattivati: accesso/disconnessione, sospensione/risveglio, Bluetooth, alimentatore, rete ripristinata, batteria carica, backup riuscito, aggiornamento disponibile, conferme e cestino svuotato.
- Tutti i suoni di interfaccia sono disattivati per default.

La configurazione effettiva deve essere controllabile dall'utente, evento per evento.
