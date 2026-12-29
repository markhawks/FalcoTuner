# Falco Tuner

Accordatore per basso a 4 corde e chitarra a 6 corde, componente della suite
**Falco Studio** per Linux (con Falco Mixer e Falco Recorder). Funziona come
app autonoma su un ingresso PipeWire e come **pedale virtuale** per la futura
pedaliera Falco Effects, con lo stesso motore e lo stesso display.

Stato: **0.1.0 Alpha 2**. [English README](README.md) ·
[Guida all'uso](HOWTO.it.md) · [How to use](HOWTO.md) ·
[Architettura e decisioni](docs/ARCHITETTURA.md) · [Stato dei lavori](TODO.md)

![App autonoma, modalità demo](docs/standalone-demo.png)

## Cosa fa

- Preset guidati **E Standard**, **Drop D**, **D Standard** e **Cromatico**;
  la sequenza delle corde compare nel selettore.
- Riconoscimento automatico della corda, oppure corda fissata con un clic
  (resta il riferimento anche oltre ±50 cent). Tasti 1–6 fissano la corda per
  numero, A o Esc tornano all'automatico.
- Nota grande con ottava, arco −50…+50 cent, frecce ▶ ◀ (calante: alza;
  crescente: abbassa), cent con segno in cifre e parola leggibile senza colore.
  Verde stabile entro ±3 cent per 100 ms, perso oltre ±5.
- In fondo al display l'elenco di come va accordata ogni corda
  (`6·E2 5·A2 4·D3 …`), con la corda in accordatura evidenziata.
- Distingue nessun ingresso, silenzio, segnale instabile; nessun verde residuo.
- Un solo canale di un dispositivo alla volta, mai la somma L+R; alias, strumento
  e preset ricordati per porta; attesa della riconnessione senza ripiegare sul
  microfono del notebook.
- Pulsante **ON / OFF**: spento libera l'ingresso e ferma ogni analisi,
  quando l'accordatore non serve; il display mostra BYPASS.
- Colori del display: **Studio** (verde acqua), **Arancione**, **Rosso**,
  **Giallo**. L'accordato è sempre verde.
- Nessuna modifica a quantum, rate o impostazioni di PipeWire; nessuna uscita
  audio; funziona anche con Mixer e Recorder chiusi.

| Arancione | Rosso | Giallo |
|---|---|---|
| ![Arancione](docs/theme-orange.png) | ![Rosso](docs/theme-red.png) | ![Giallo](docs/theme-yellow.png) |

## Installare (Fedora 45)

Scarica l'RPM dalle
[release](https://github.com/markhawks/FalcoTuner/releases) e installalo:

```bash
sudo dnf install ./falcotuner-0.1.0-0.2.alpha2.fc45.x86_64.rpm
```

Installa `falcotuner`, `falco-pedal-host` e la voce nel menu di GNOME
(**Falco Tuner**).

## Requisiti per compilare (Fedora 44/45)

```bash
sudo dnf install rust cargo gcc gtk4-devel pipewire-devel
# facoltativi: rpm-build (pacchetto), pipewire-utils (test isolato, già presente di solito)
```

GTK 4.10 o successivo. Le dipendenze Rust sono quelle di Mixer e Recorder
(gtk4 0.11.5, pipewire 0.10.1): con la cache di Cargo già popolata la build
funziona anche offline.

## Compilare

```bash
git clone https://github.com/markhawks/FalcoTuner.git
cd FalcoTuner
cargo build --release
```

Binari: `target/release/falcotuner` e `target/release/falco-pedal-host`.

## Avviare l'app autonoma

```bash
cargo run --release --bin falcotuner              # ingresso PipeWire reale
cargo run --release --bin falcotuner -- --list    # elenca le porte ed esce
cargo run --release --bin falcotuner -- --demo    # corde SIMULATE, niente PipeWire
cargo run --release --bin falcotuner -- --lang it # lingua per questa sessione
```

In alto due pulsanti compatti: **ingresso** (es. `PCM2900C · 1` o l'alias,
con la matita per rinominarlo) e **accordatura** (es. `D Standard`); le
opzioni con i nomi completi compaiono solo premendoli. La sorgente scelta è
scritta anche nel display, accanto al livello IN. Sul
fianco destro, dall'alto: **ON/OFF** con spia, **BASS/GUITAR** in verticale
(un clic cambia strumento) e il pallino del **colore del display**. Sotto il
display le corde: clic per fissare, di nuovo clic per l'automatico.

Con la M-Track Duo l'elenco mostra, per esempio,
`PCM2900C Audio CODEC Analog Stereo · Ingresso 1 (FL)` e `… Ingresso 2 (FR)`:
la M-Track si presenta con il nome del suo codec. Alla prima scelta il canale 1
diventa basso e il 2 chitarra; si cambia con il selettore e resta ricordato.
Rinomina le porte con la matita (es. "Basso", "Chitarra").

## Avviare la modalità pedale (host di prova)

```bash
cargo run --release --bin falco-pedal-host
```

![Host di prova, TUNE · MUTE](docs/pedal-host-tune.png)

- A destra il pedale: display condiviso, selettore strumento, preset e
  **footswitch** rotondo con spia. Clic o **Spazio**/**F**: una pressione = una
  transizione, anche tenendo premuto. Stati **BYPASS** e **TUNE · MUTE**.
- A sinistra la catena simulata: sorgente (corda sintetica con scordatura
  regolabile, o un ingresso PipeWire), Test Drive e Test Delay con code lunghe
  (solo per il collaudo, non sono gli effetti futuri), mute utente e fader
  "del Mixer", base indipendente, livelli di ingresso pulito, presa a monte,
  uscita catena, base e mix.
- L'host **non riproduce audio**: i livelli si leggono sui misuratori.

Prova consigliata: attiva Test Delay, aspetta le code, premi il footswitch:
"Uscita catena" va a −∞ in 5 ms (code comprese), "Presa a monte" e "Base"
restano invariati. Attiva "Mute utente", rimuovi il Tuner con "Tuner sulla
pedaliera": il canale resta muto. Nascondi il display: il pedale resta
inserito e la spia lo mostra.

## Collaudare

```bash
cargo test --workspace --release   # unità + accettazione sintetica (§8 della specifica)
bash tests/live.sh                 # cattura PipeWire reale su server PRIVATO isolato
cargo test --release -p falco-tuner-core analysis_cost -- --ignored --nocapture  # costo CPU
cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --check
```

`tests/live.sh` avvia un PipeWire privato in `target/`, senza dispositivi e
senza toccare la sessione: un tono stereo (E2 a sinistra, G3 a destra) viene
catturato un canale alla volta.

### Collaudo con lo strumento (M-Track Duo)

1. Basso su Input 1, chitarra su Input 2, Mixer e Recorder aperti come al solito.
2. `falcotuner`: scegli `… Ingresso 1 (FL)`, preset E Standard, pizzica la
   quarta corda: deve comparire **E1** con l'indicazione di direzione.
3. Prova Drop D e D Standard con la quarta corda in D1; prova la chitarra
   sull'Ingresso 2; prova Cromatico e la corda fissata.
4. Scollega e ricollega la USB: l'app deve attendere e riprendere da sola
   sulla stessa porta, senza passare al microfono.
5. Confronta gli xrun e il carico con e senza Tuner (`pw-top`).
6. Annota in `TODO.md` tempi di aggancio e parametri da ritoccare.

Se in modalità pedale lo strumento si sente ancora durante TUNE, arriva dal
monitoraggio diretto hardware della M-Track o da un percorso parallelo
esterno, che sono fuori dalla catena.

## Pacchetto RPM

```bash
bash packaging/build-rpm.sh    # richiede rpm-build; non installa nulla
ls target/rpmbuild/RPMS/x86_64/
```

## Struttura

| Crate | Ruolo |
|---|---|
| `falco-tuner-core` | motore YIN, worker di analisi, note, preset, stabilizzazione |
| `falco-pedal` | contratto generico dei pedali e catena dell'host |
| `falco-tuner-pedal` | il Tuner come pedale |
| `falco-pw-input` | ingressi PipeWire |
| `falco-tuner-ui` | display, controlli e tema condivisi |
| `falcotuner` | app autonoma |
| `falco-pedal-host` | host di prova della modalità pedale |

Licenza AGPL-3.0-or-later. Tema e falco di FalcoMixer copiati senza modifiche
(vedi `crates/falco-tuner-ui/assets/falcomixer/README.md`).
