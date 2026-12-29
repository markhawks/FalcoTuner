# Falco Tuner · Architettura e decisioni

Stato: Alpha 1 (29 dicembre 2026). Riferimento funzionale: `FalcoTuner_SPEC.md`.

## 1. Coerenza con la suite

Analisi di Falco Mixer e Falco Recorder (sola lettura, nessuna modifica):

| Aspetto | Suite | Falco Tuner |
|---|---|---|
| Linguaggio | Rust stabile, edition 2024 | uguale |
| GUI | GTK4 0.11.5 (`v4_10`), disegno Cairo | uguale |
| Audio | `pipewire` 0.10.1, thread dedicato, comandi via `pw::channel`, eventi via `mpsc` | uguale (`falco-pw-input`) |
| Tema | Studio Dark: `style.css` e `falcon.svg` di Mixer copiati senza modifiche e incorporati | uguale (`crates/falco-tuner-ui/assets/falcomixer/`) |
| Lingua | inglese predefinito, italiano; segue `~/.config/falcomixer/language` | uguale, scelta propria in `~/.config/falcotuner/language` |
| ID | `io.github.markhawks.*` | `io.github.markhawks.FalcoTuner` |
| RPM | `packaging/build-rpm.sh` con `cargo vendor` offline, sorgente AGPL incluso | uguale |
| Test PipeWire | server privato isolato (`tests/live.sh`) | uguale |
| Licenza | AGPL-3.0-or-later (richiesta dalle risorse incorporate) | uguale |

Differenza voluta: un **Cargo workspace** invece del crate singolo, per far
rispettare dal compilatore la separazione richiesta (un crate non può usare
ciò che non dichiara) e per riusare motore e vista nella futura pedaliera.
`FalcoStudio_IDEA.md` di Mixer propone già un workspace per la suite.

## 2. Moduli

```
crates/
  falco-tuner-core   motore DSP + logica musicale      (nessuna dipendenza)
  falco-pedal        contratto generico dei pedali     (nessuna dipendenza)
  falco-tuner-pedal  il Tuner come pedale              (core + pedal)
  falco-pw-input     ingressi PipeWire                 (pipewire)
  falco-tuner-ui     vista GTK condivisa e tema        (gtk4 + core)
  falcotuner         app autonoma                      (core + pw-input + ui)
  falco-pedal-host   host di prova della modalità pedale (tutti)
```

| Responsabilità richiesta | Dove | Non conosce |
|---|---|---|
| Rilevamento della frequenza | `falco-tuner-core::pitch` (+ `analyzer`, `ring`) | note, GTK, PipeWire |
| Logica delle accordature | `falco-tuner-core::music`, `::tuner` | GTK, PipeWire, thread |
| Ingressi PipeWire | `falco-pw-input` | note, GTK |
| Interfaccia grafica | `falco-tuner-ui` (+ finestre in `falcotuner`, `falco-pedal-host`) | PipeWire |
| Pedaliera | `falco-pedal` (generico), `falco-tuner-pedal` | GTK, PipeWire |

## 3. Percorso dei dati

```
PipeWire (thread pw) ─► sink: Feed::push ─► ring SPSC lock-free (32768 campioni)
                                              │
                         worker di analisi ◄──┘  finestra scorrevole, YIN ogni 1024 campioni
                                              │
                         coda delle misure (max 32, le vecchie si scartano)
                                              │
GUI (timer 15 ms) ─► Tuner::feed / tick ─► Reading ─► TunerDisplay (molla a 60 fps)
```

Regole sul percorso audio (callback PipeWire e `Pedal::process`): nessuna
allocazione, nessun lock bloccante, nessun I/O, nessun log, nessuna chiamata
GTK. Il ring è senza `unsafe` (campioni come bit atomici). Se il worker resta
indietro analizza solo la finestra più recente; se il ring è pieno i campioni
nuovi sono scartati e contati.

## 4. Motore (YIN)

- Funzione differenza calcolata con una correlazione FFT (radix-2 propria,
  tabelle precalcolate): O(N log N) invece di O(W·τmax).
- Basso: 28–520 Hz, finestra di integrazione 2·τmax, frame 5153 campioni
  (107 ms) a 48 kHz, FFT 8192. Chitarra: 60–1400 Hz, frame 2408, FFT 4096.
  Rientra nella forbice 4096–8192 proposta dalla specifica per il basso.
- Soglia assoluta 0,12; oltre 0,35 di aperiodicità il frame è "instabile".
- **Guardia d'ottava**: se il minimo a 2τ è nettamente più profondo
  (< 0,6×) di quello scelto a τ, si sceglie 2τ. Risolve D1/E1 con seconda
  armonica forte e fondamentale debole.
- Interpolazione parabolica sulla funzione differenza grezza.
- Gate di silenzio −56 dBFS (RMS): sotto soglia non si analizza (CPU ~0).
- La frequenza di campionamento è quella effettiva dello stream; nessun
  ricampionamento richiesto.

Misure (release, questo PC): 217 µs per analisi del basso, 98 µs per la
chitarra, cioè circa 1 % e 0,5 % di un core a 47 analisi/s.

## 5. Logica musicale e stabilità

- Cent: `1200·log2(f/f_obiettivo)`; il valore reale resta anche oltre ±50.
- Obiettivo: nota più vicina (Cromatico), corda più vicina (guidato) o corda
  fissata (rimane riferimento anche oltre ±50 cent).
- Mediana delle ultime 5 stime; un salto di oltre un semitono è accettato solo
  dopo 3 frame coerenti (elimina gli scatti d'ottava isolati).
- Isteresi: Cromatico cambia nota oltre ±60 cent; il riconoscimento della
  corda cambia corda solo se un'altra è più vicina di 0,3 semitoni.
- Verde: entro ±3 cent per 100 ms, perso oltre ±5 cent (parametri della
  specifica in `tuner::Params`, da tarare con strumenti reali).
- Silenzio o instabilità: il verde si spegne subito; la nota resta in grigio
  e scompare dopo 350 ms. Stati distinti: nessun ingresso, silenzio, segnale
  instabile, nota.

## 6. Ingressi PipeWire

- Elenco: una voce per canale di ogni `Audio/Source`, `Audio/Source/Virtual`,
  `Audio/Duplex`; mai monitor di uscite o applicazioni; esclusi i propri nodi.
  Canali nell'ordine delle porte (`port.id`).
- Identificatore persistente: `node.name#POSIZIONE` (es.
  `alsa_input.usb-…#FL`). Mai gli ID numerici del grafo.
- Cattura di **un solo canale**: lo stream chiede il layout del dispositivo
  (`stream.dont-remix`) e ne preleva un canale, senza sommare L e R.
- `target.object` = `node.name`, `node.dont-reconnect`, `node.dont-fallback`,
  `node.dont-move`: se la sorgente sparisce la cattura si ferma, l'app mostra
  la selezione e la riprende solo quando **quella** sorgente torna. Mai il
  microfono del notebook. Al primo avvio senza preferenze si propone il primo
  canale di un dispositivo USB, altrimenti nulla.
- `node.latency = 1024/48000`: il grafo usa la richiesta più piccola fra i
  nodi, quindi il Tuner non abbassa mai il quantum scelto da Mixer o Recorder
  (128) e non cambia impostazioni globali. Nessuna uscita, nessun ritorno.
- Lo stream non usa `RT_PROCESS`: la callback gira nel loop del thread
  PipeWire del Tuner, non nel thread dati del grafo.

## 7. Persistenza (XDG)

`~/.config/falcotuner/settings`, testo `chiave = valore`: ultimo ingresso e,
per porta, alias, strumento e preset. Scrittura atomica. Predefinito per una
porta nuova: primo canale → basso, altri → chitarra (caso M-Track Duo).

## 8. Pedale

### Contratto (`falco-pedal`, `API_VERSION = 1`)

```rust
pub trait Pedal: Send {
    fn info(&self) -> PedalInfo;              // id, nome, Utility/Effect
    fn tap(&self) -> Tap { Tap::Inline }      // Inline | CleanSend
    fn prepare(&mut self, rate: u32, max_block: usize); // qui si alloca
    fn process(&mut self, buf: &mut [f32]);   // tempo reale, in place, mono
    fn engaged(&self) -> bool;
    fn set_engaged(&mut self, on: bool);
    fn requests(&self) -> HostRequests { .. } // es. mute_chain
    fn release(&mut self);                    // rimozione dalla pedaliera
}
```

I futuri Distortion, Overdrive, Chorus, Delay e Compressor saranno pedali
`Inline` di tipo `Effect`; nessuno è implementato. Gli effetti stereo
richiederanno un tipo di I/O esteso (nuova `API_VERSION`).

`Chain` è una linea strumento: mandata pulita ai pedali `CleanSend`, pedali
`Inline` in ordine, presa a monte (`pre_mute`), stadio d'uscita
`ChainOutput` prima del mix comune. `Footswitch` dà una transizione per
pressione anche con l'autorepeat della tastiera.

### Punto di prelievo e punto di mute

```
ingresso ─┬──────────────────────────────► Tuner (CleanSend: copia, uscita scartata)
          └─► Drive ─► Delay ─► presa a monte ─► ChainOutput ─► mix ◄── base
                                (registrazione)   fader · mute utente · mute Tuner
```

- Il Tuner analizza una copia del segnale **prima** di distorsione e chorus.
- Il mute è applicato dall'host **dopo** gli effetti, sulla sola catena dello
  strumento, prima del mix: si spengono anche le code già presenti.
- Il mute del Tuner è un fattore separato da fader e mute utente. Le due
  richieste di mute sono smussate da **un'unica rampa di 5 ms sul loro
  prodotto**: con due rampe separate, mute utente e rimozione del Tuner nello
  stesso blocco avrebbero lasciato passare qualche millisecondo di segnale
  (trovato da un test e corretto).
- Rimozione durante TUNE: cade solo la richiesta del Tuner; un canale muto
  resta muto. Base, altre linee e presa a monte non cambiano.
- Lo stato appartiene all'host: nascondere il display non disattiva il pedale.

### Due metà del Tuner pedale (`falco-tuner-pedal`)

- `TunerPedal` (thread audio dell'host): copia i campioni nel ring solo se
  inserito, chiede `mute_chain` mentre è inserito, non tocca l'audio.
- `TunerView` (thread GUI): possiede worker e logica musicale; legge lo
  stato con atomici; ogni sessione TUNE riparte pulita.

### Limite esplicito

Un pedale messo solo all'inizio della catena non controlla le code degli
effetti successivi: per questo il mute è un servizio dell'host a fine catena.
Il monitoraggio diretto hardware della M-Track Duo e i percorsi paralleli
esterni restano indipendenti: se lo strumento si sente ancora, arriva da lì.

## 9. Display

Ispirato alla leggibilità del BOSS TU-02 senza riprodurne il guscio: arco di
21 segmenti LED da −50 a +50 cent con segmento centrale più lungo, indice
luminoso, nota molto grande con ottava piccola, frecce ▶ ◀ (calante: alza;
crescente: abbassa; entrambe verdi = accordato), cent con segno in cifre e
parola senza colore (CALANTE · ALZA, ACCORDATO). BASS/GUITAR in verticale sul
fianco destro (clic = cambio strumento). Colori di Studio Dark: vetro
verde-petrolio, ambra, ciano (colore della striscia basso in Mixer), verde LED.

Fluidità: molla a smorzamento critico (ω = 16 rad/s) sul frame clock, nessun
rimbalzo; strato statico in cache; ridisegno solo se cambia ciò che si vede.
Misure: GUI ferma ~1 % di un core; indice in movimento continuo ~8 %.

Glifi: l'API "toy" di Cairo non ha ripiego dei font, e ♭ ♯ ▲ non sono in
Noto Sans: si usano `b` e `#`.

## 10. Collaudo

Automatici (`cargo test --workspace --release`):

- tutte le corde di ogni preset a 44,1 e 48 kHz: nota, corda, < 2 cent, verde;
- D1 ed E1 pizzicati con seconda armonica forte: nessun salto d'ottava;
- −20/0/+20 cent: segno corretto, verde solo al centro;
- stesso D1 su Drop D e D Standard: quarta corda, terza A1/G1;
- Cromatico e corda fissata; silenzio e rumore senza nota residua;
- catena: bypass trasparente, mute dopo la rampa con code del delay, base
  identica, presa a monte con segnale, mute utente e rimozione;
- PipeWire **reale ma isolato** (`bash tests/live.sh`): server privato,
  tono stereo con E2 a sinistra e G3 a destra, cattura di un canale e poi
  dell'altro: frequenza esatta, nessuna contaminazione fra i canali.

Da fare su hardware: vedi `TODO.md`.
