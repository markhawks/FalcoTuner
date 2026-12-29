# FalcoTuner

Leggi `FalcoTuner_SPEC.md` (specifica di riferimento), `docs/ARCHITETTURA.md`
(decisioni) e `TODO.md` (stato) prima di intervenire. Controlla `git status` e
preserva le modifiche locali.

- Workspace Cargo, Rust stabile edition 2024, GTK4 0.11.5 (`v4_10`),
  `pipewire` 0.10.1: stesse versioni di Falco Mixer e Falco Recorder. Nessuna
  nuova dipendenza senza motivo documentato.
- Separazione obbligatoria: `falco-tuner-core` e `falco-pedal` senza
  dipendenze (niente GTK, niente PipeWire); PipeWire solo in `falco-pw-input`;
  GTK solo in `falco-tuner-ui` e nei binari. La logica musicale non conosce i
  thread; il motore non conosce le note.
- Percorso audio (callback PipeWire, `Pedal::process`, `Feed::push`): nessuna
  allocazione, lock bloccante, I/O, log o chiamata GTK.
- Non cambiare quantum, rate, default o volumi di PipeWire; nessuna uscita o
  ritorno audio nell'app autonoma; mai ripiegare su un'altra sorgente.
- Non modificare Falco Mixer e Falco Recorder senza autorizzazione esplicita.
  Tema e falco di Mixer sono copiati senza modifiche in
  `crates/falco-tuner-ui/assets/falcomixer/`: se cambiano in Mixer, ricopiarli.
- Non implementare i pedali futuri (Distortion, Overdrive, Chorus, Delay,
  Compressor) senza richiesta: il contratto è in `falco-pedal`.
- Prima di consegnare: `cargo fmt --all --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace --release`, `bash tests/live.sh` (server PipeWire
  privato), `falcotuner --demo` e `falco-pedal-host`. Aggiorna i test per ogni
  cambio di comportamento e `TODO.md`.
- Distingui sempre prove simulate e collaudi hardware (M-Track Duo). Non
  dichiarare collaudato ciò che è solo simulato.
- Schermate: `--snapshot FILE` (render offscreen; GNOME/Wayland non permette
  la cattura ad altri programmi). Verifica a 1366×768 e 1920×1080.
- Licenza AGPL-3.0-or-later. Nessuna installazione privilegiata, push o
  pubblicazione senza richiesta.
