# Falco Tuner · Stato dello sviluppo

Aggiornato: 29 dicembre 2026 · versione 0.1.0 Alpha 2

## Fatto (Alpha 1 e 2)

- [x] Workspace con crate separati: motore, pedale generico, Tuner pedale,
      ingressi PipeWire, vista GTK, app, host di prova.
- [x] Motore YIN via FFT con guardia d'ottava, gate di silenzio, worker di
      analisi con ring lock-free e scarto delle misure obsolete.
- [x] Logica musicale: preset E Standard, Drop D, D Standard, Cromatico;
      corda automatica o fissata; mediana, guardia sui salti, isteresi, verde
      ±3/±5 cent con 100 ms, cancellazione dopo 350 ms.
- [x] App autonoma: selezione dell'ingresso (un canale), alias, strumento e
      preset per porta (XDG), attesa della riconnessione, `--list`, `--demo`,
      `--snapshot`, italiano/inglese.
- [x] Display condiviso stile TU-02 / Studio Dark, animazione a molla, strato
      statico in cache.
- [x] Contratto `falco-pedal` (trait `Pedal`, `Chain`, `ChainOutput`,
      `Footswitch`) e Tuner pedale con mandata pulita e mute di fine catena.
- [x] Host di prova: catena simulata con code, base indipendente, mute
      utente, fader, rimozione, footswitch con tastiera, ingresso PipeWire.
- [x] Test: 52 automatici (unità + accettazione sintetica del §8) e cattura
      PipeWire reale su server privato (`tests/live.sh`).
- [x] Packaging RPM (`packaging/`), desktop file, icona.
- [x] Finestra compatta: ingresso e accordatura come pulsanti brevi
      (`PCM2900C · 1`, `D Standard`), sorgente scritta nel display,
      comandi della finestra; larghezza minima ~690 px.
- [x] Correzioni dal primo avvio reale: porte annunciate in ritardo
      (la M-Track compariva come `#MONO`), selettore accordatura bloccato.
- [x] Pulsante ON / OFF (spento: ingresso liberato, nessuna analisi,
      display in BYPASS) e colori del display Studio, Arancione, Rosso,
      Giallo (accordato sempre verde), ricordati nelle preferenze; colore
      anche nell'host di prova. `--demo` non scrive più le preferenze.
- [x] Legenda delle corde in fondo al display (`6·E2 5·A2 …`) secondo
      strumento e accordatura, corda in accordatura evidenziata.
- [x] README e HOWTO in inglese e italiano; pubblicazione su GitHub,
      release 0.1.0 Alpha 1 e 0.1.0 Alpha 2 con RPM per Fedora 45
      (Alpha 2 installata sulla macchina di sviluppo).

## Misurato (simulato o su server privato, non hardware)

| Misura | Risultato |
|---|---|
| Errore su sinusoidi, tutte le corde, 44,1 e 48 kHz | < 2 cent (test) |
| Cattura privata E2/G3 | 0,000 cent dopo 1–2 frame di attacco |
| Prima lettura stabile dalla richiesta di cattura (server privato) | ~130 ms |
| Costo analisi | basso 217 µs, chitarra 98 µs (≈1 % / 0,5 % di un core) |
| CPU app, indice sempre in movimento (`--demo`) | ~8 % thread GUI + ~3 % analisi/sorgente |
| CPU app ferma | ~1 % |
| Memoria (RSS) | ~120 MB (in gran parte GTK/GL) |

## Da collaudare sull'hardware (M-Track Duo, Fedora, quantum 128)

- [x] Nomi reali delle porte e ordine dei canali: `PCM2900C … Input 1 (FL)`
      e `Input 2 (FR)` (verificato con `--list` e nell'app).
- [ ] Primo uso con la chitarra su Input 2 fatto dall'utente (29/12): nessun
      problema di riconoscimento segnalato, tempi e stabilità non misurati.
- [ ] Pulsante ON/OFF sulla scheda reale: ingresso liberato da spento,
      aggancio alla riaccensione.
- [ ] Tempo di aggancio reale su E1, D1, E2, B3; stabilità della nota con
      corde reali (inarmonicità, battimenti, plettro vs dita).
- [ ] Taratura di soglia YIN (0,12), gate (−56 dBFS), chiarezza minima (0,75),
      tolleranze verde ±3/±5 e 100 ms, 350 ms di cancellazione.
- [ ] Scollegamento e ricollegamento USB durante l'uso.
- [ ] Mixer e Recorder attivi: confronto xrun e carico con e senza Tuner
      (`pw-top`), verifica che il quantum resti 128.
- [ ] Leggibilità a distanza su notebook GNOME/Wayland a 1366×768 e 1920×1080.
- [ ] Host di prova con ingresso PipeWire reale (la catena gira a tempo, non
      sincronizzata al clock della scheda: possibili piccole lacune).

## Prossimi passi

- [ ] Rendering del display con nodi GSK invece di Cairo per ridurre la CPU
      durante il movimento dell'indice.
- [ ] FFT reale (metà dei calcoli) e analisi in f32 se servisse meno CPU.
- [ ] Taratura A4 (es. 432–446 Hz) e preset personalizzati (5 corde, open
      tuning) se richiesti.
- [ ] Impostazioni della lingua nell'app e osservazione del file di Mixer.
- [ ] Riproduzione audio nell'host di prova (uscita PipeWire facoltativa).
- [ ] Integrazione nella pedaliera Falco Effects; valutare LV2 senza vincolare
      il motore al formato.
- [ ] Integrazione con Falco Mixer (apertura dalla striscia) dopo un contratto
      IPC concordato.
