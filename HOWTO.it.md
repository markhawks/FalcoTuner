# Come usare Falco Tuner

[Panoramica e installazione](README.it.md) · [Guide in English](HOWTO.md)

![Falco Tuner](docs/standalone-demo.png)

In alto ci sono il pulsante dell'**ingresso**, la matita per rinominarlo e il
pulsante dell'**accordatura**. Al centro il display. Sul lato destro,
dall'alto: **ON / OFF**, **BASS / GUITAR** e il pallino del **colore del
display**. Sotto il display le corde, in fondo la riga di stato.

## Scegliere l'ingresso

1. Premi il pulsante dell'**ingresso**. La lista mostra ogni canale con il
   nome completo, per esempio
   `PCM2900C Audio CODEC Analog Stereo · Ingresso 1 (FL)`. La M-Audio M-Track
   Duo si presenta con il nome del suo codec, PCM2900C.
2. Scegli un canale. Viene analizzato solo quello, mai la somma di sinistro
   e destro. Il pulsante mostra poi un nome breve, per esempio
   `PCM2900C · 1`, e lo stesso nome è scritto nel display accanto al livello
   **IN**.
3. La matita dà un nome al canale, per esempio "Basso" o "Chitarra". Il nome
   sostituisce quello breve sul pulsante e nel display.

La prima volta viene scelto il primo canale di una scheda USB: il canale 1
diventa basso e il canale 2 chitarra. Strumento, accordatura e nome sono
ricordati per ogni canale, e all'avvio successivo si riapre l'ultimo. Se
scolleghi la scheda, il display lo segnala e Falco Tuner aspetta: quando la
stessa scheda torna, riprende da solo. Non passa mai a un altro ingresso, per
esempio il microfono del notebook.

## Scegliere strumento e accordatura

- Clic su **BASS / GUITAR** a destra per cambiare strumento.
- Premi il pulsante dell'**accordatura**: **E Standard**, **Drop D**,
  **D Standard** o **Cromatico**. La lista mostra le corde di ogni
  accordatura; il pulsante solo il nome.

## Accendere e spegnere l'accordatore

Premi **ON / OFF** in alto a destra. Da spento (spia scura) l'ingresso viene
liberato, nulla viene analizzato e il display mostra **BYPASS**: utile mentre
suoni e l'accordatore non serve. Ingresso, strumento e accordatura restano
come sono; premi di nuovo per accordare. Lo stato è ricordato all'avvio
successivo.

![Accordatore spento](docs/standalone-off.png)

## Colore del display

Premi il pallino colorato in basso a destra e scegli **Studio** (verde acqua,
il colore della suite), **Arancione**, **Rosso** o **Giallo**. I segni
prendono il colore del tema; calante e crescente si riconoscono da freccia e
parola, e l'accordato è sempre **verde**. La scelta è ricordata.

## Accordare

1. Suona una corda e lasciala vibrare.
2. Il display mostra la nota con l'ottava (E1, A1 … per il basso), il numero
   della corda e la frequenza.
3. Segui frecce e indice:
   - **▶ giallo, CALANTE · ALZA**: la corda è bassa, tendila;
   - **◀ rosso, CRESCENTE · ABBASSA**: la corda è alta, allentala;
   - **verde, ACCORDATO**: entro ±3 cent per 100 ms.
4. Il numero sotto la nota è lo scostamento in cent, con il segno.
5. La riga in fondo al display mostra come va accordata ogni corda
   nell'accordatura scelta, per esempio `6·E2 5·A2 4·D3 3·G3 2·B3 1·E4`. La
   corda che stai accordando è evidenziata, verde quando è accordata. Cambia
   con l'accordatura e con lo strumento.

   ![Chitarra in Drop D, display arancione](docs/display-guitar-dropd.png)

La corda è riconosciuta da sola. Per una corda molto scordata, cliccala sotto
il display (o premi **1–6**, numero della corda): resta il riferimento anche
oltre ±50 cent. Clic di nuovo, oppure **A** o **Esc**, per tornare
all'automatico. In **Cromatico** compare la nota più vicina, qualunque sia.

Stati senza nota:

| Display | Significato |
|---|---|
| NESSUN INGRESSO · Scegli un ingresso | nessun canale scelto |
| NESSUN INGRESSO · Ingresso scollegato — in attesa che ritorni | scheda assente; riprende quando torna |
| PIZZICA UNA CORDA · In ascolto… | il canale è aperto ma non suona nulla |
| SEGNALE INSTABILE | c'è suono ma senza altezza chiara (rumore, due corde) |

## Host di prova della modalità pedale

`falco-pedal-host` mostra il Tuner come sarà sulla pedaliera Falco Effects.

![Host del pedale](docs/pedal-host-bypass.png)

- A destra il pedale: display, accordatura, corde, strumento e il
  **footswitch** rotondo con la spia. Clic, oppure **Spazio** o **F**. Una
  pressione è un solo cambio, anche tenendo premuto.
  - **BYPASS**: il segnale passa, nulla viene analizzato.
  - **TUNE · MUTE**: il Tuner ascolta il segnale pulito e la fine della
    catena tace entro 5 ms, code degli effetti comprese.
- A sinistra una catena simulata: sorgente (corda sintetica con scordatura
  regolabile, o un ingresso PipeWire), drive e delay di prova, mute utente e
  fader del Mixer, base indipendente e misuratori di livello.
- L'host non riproduce audio: i livelli si leggono sui misuratori.

Prova consigliata: attiva Test Delay, aspetta le code e premi il footswitch.
"Uscita catena" va a −∞, mentre "Presa a monte" e "Base" restano invariati.
Poi attiva il mute utente e togli il Tuner dalla pedaliera: il canale resta
muto.

Se con una scheda reale senti ancora lo strumento durante TUNE, arriva dal
monitoraggio diretto hardware della scheda o da un percorso fuori dalla
catena.

## Opzioni

| Opzione | Effetto |
|---|---|
| `--list` | elenca i canali d'ingresso ed esce |
| `--demo` | corde simulate, senza PipeWire |
| `--lang en` / `--lang it` | lingua per questa sessione |
| `--size LxA` | dimensione della finestra |
| `--theme NOME` | colore del display: `studio`, `orange`, `red`, `yellow` |
| `--off` | avvia con l'accordatore spento |
| `--snapshot FILE` | salva la finestra in PNG ed esce |

Le preferenze sono in `~/.config/falcotuner/settings`. La lingua segue
`~/.config/falcomixer/language`.

## Convive con il resto della suite

Falco Tuner legge un solo canale. Non cambia quantum, frequenza di
campionamento, dispositivi predefiniti o volumi di PipeWire e non riproduce
nulla. Il suo stream chiede una latenza ampia, quindi non impone mai un
quantum più piccolo a Mixer e Recorder.
