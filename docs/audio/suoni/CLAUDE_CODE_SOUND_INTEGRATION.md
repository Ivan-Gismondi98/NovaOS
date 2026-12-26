# Istruzioni per Claude Code — integrazione NOVA OS Sound System

## Obiettivo
Integrare il pacchetto audio NOVA OS nel repository come asset e specifica di riferimento. Questo pacchetto NON dimostra che il sistema audio o gli eventi siano già implementati.

## Prima di modificare
1. Leggi `CLAUDE.md` e l'ultima specifica master NOVA OS presente nel repository.
2. Ispeziona la struttura esistente e individua il sottosistema audio, le API di eventi e le impostazioni.
3. Non sovrascrivere o eliminare revisioni/documenti esistenti.
4. Presenta un breve piano e segnala eventuali conflitti prima di modificare componenti architetturali.

## Asset
Copia la cartella `audio/` nel percorso del repository:
`assets/audio/`
Copia `docs/NOVA_SOUND_CATALOG.csv`, `docs/NOVA_SOUND_CATALOG.json` e `README.md` nella documentazione del progetto, mantenendo i file originali del pacchetto.

Non rinominare gli asset senza aggiornare manifest e riferimenti. Non ricodificare né normalizzare gli audio già forniti. Verifica formato, durata, canali, sample rate e integrità; registra hash SHA-256 nel manifest di build o in un file di checksum.

## Architettura richiesta
Progetta un NOVA Sound Manager modulare:
- catalogo eventi -> risoluzione evento -> preferenze utente -> mixer/audio output;
- mapping evento-suono dichiarativo, non hardcoded sparso nelle applicazioni;
- volume effetti di sistema separato dal volume delle app;
- mute globale e controllo per singolo evento;
- anteprima dei suoni nelle Impostazioni;
- fallback silenzioso se dispositivo audio/servizio non disponibile;
- code limitate, deduplicazione e rate limiting per evitare raffiche;
- rispetto di modalità silenziosa, Non disturbare, sessione bloccata e profili energetici;
- API versionata per app native; le app non devono poter sostituire i suoni di sistema o aggirare le preferenze;
- suoni UI brevi e facoltativi, mai necessari per comprendere un'azione;
- accessibilità: gli eventi importanti devono essere comunicati anche visivamente/testualmente.

## Impostazioni
Prevedi:
- profili Silenzioso, Minimal, Standard, Completo e Personalizzato;
- volume generale degli effetti;
- abilitazione/disabilitazione per evento;
- anteprima individuale;
- ripristino impostazioni predefinite;
- possibilità di sostituire suoni solo con file validati e con limiti di durata/formato.

Il profilo iniziale deve rispettare `default_enabled` nel catalogo. Tutti gli effetti in `audio/interface/` restano disattivati per default.

## Sicurezza e robustezza
- Gli asset sono dati non eseguibili: non caricare o eseguire contenuti esterni come codice.
- Validare formato, dimensione, durata e header prima della decodifica.
- Decodifica in processo isolato quando fattibile; gestire file corrotti e timeout.
- Limitare memoria, code e frequenza di playback.
- Non bloccare UI, kernel o servizi critici in attesa dell'audio.
- Non far fallire avvio, login, aggiornamenti o spegnimento se il servizio audio non è disponibile.
- Nessun accesso al microfono è richiesto per riprodurre gli effetti.
- Nessuna telemetria o trasmissione cloud per gli eventi audio.

## Test
Aggiungi test per:
- ogni evento catalogato e file presente;
- file mancante/corrotto/formato non supportato;
- mute globale e per evento;
- volume, anteprima, profili e reset;
- rate limiting/deduplicazione;
- audio device assente o rimosso durante playback;
- non interferenza con audio applicazioni e priorità audio;
- rispetto di DND e modalità silenziosa;
- fallback silenzioso e nessun crash.

## Modalità di lavoro
Implementa per fasi, prima inventario/validazione asset e API, poi Sound Manager e impostazioni, poi integrazione eventi. Non sviluppare tutto in un'unica modifica. Prima di ogni fase, indica file da cambiare, test e rischi. Non modificare bootloader, partizioni, firmware o configurazioni globali senza consenso esplicito.
