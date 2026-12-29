# How to use Falco Tuner

[Overview and install](README.md) · [Guida in italiano](HOWTO.it.md)

![Falco Tuner](docs/standalone-demo.png)

At the top are the **input** button, the pencil to rename it and the
**tuning** button. The display fills the middle. On the right side, from the
top: **ON / OFF**, **BASS / GUITAR** and the **display colour** dot. The
strings are under the display and the status line is at the bottom.

## Choose the input

1. Press the **input** button. The list shows every input channel with its
   full name, for example `PCM2900C Audio CODEC Analog Stereo · Input 1 (FL)`.
   The M-Audio M-Track Duo shows up with the name of its codec, PCM2900C.
2. Pick a channel. Only that channel is analysed, never left and right
   summed. The button then shows a short name, for example `PCM2900C · 1`,
   and the same name is written on the display next to the **IN** level.
3. The pencil gives the channel a name, for example "Bass" or "Guitar". The
   name replaces the short name on the button and the display.

The first time, the first channel of a USB interface is chosen: channel 1
becomes bass and channel 2 guitar. Instrument, tuning and name are
remembered for each channel, and the last channel is reopened at the next
start. If the interface is unplugged, the display says so and Falco Tuner
waits: when the same interface comes back it resumes on its own. It never
switches to another input, for example the laptop microphone.

## Choose instrument and tuning

- Click **BASS / GUITAR** on the right to change instrument.
- Press the **tuning** button: **E Standard**, **Drop D**, **D Standard** or
  **Chromatic**. The list shows the strings of each tuning; the button shows
  only its name.

## Turn the tuner on and off

Press **ON / OFF** at the top right. When it is off (LED dark) the input is
released, nothing is analysed and the display shows **BYPASS**: useful when
you are playing and do not need the tuner. Your input, instrument and tuning
stay as they are; press it again to tune. The state is remembered at the
next start.

![Tuner off](docs/standalone-off.png)

## Display colour

Press the coloured dot at the bottom right and pick **Studio** (teal, the
suite's colour), **Orange**, **Red** or **Yellow**. The marks take the
theme's colour; flat and sharp are told by the arrow and the word, and in
tune is always **green**. The choice is remembered.

## Tune

1. Play one string, letting it ring.
2. The display shows the note with its octave (E1, A1 … for bass), the
   string number and the frequency.
3. Follow the arrows and the needle:
   - **▶ yellow, FLAT · TUNE UP**: the string is low, tighten it;
   - **◀ red, SHARP · TUNE DOWN**: the string is high, loosen it;
   - **green, IN TUNE**: within ±3 cents for 100 ms.
4. The number below the note is the deviation in cents, with its sign.
5. The bottom line of the display shows how every string must be tuned in
   the chosen tuning, for example `6·E2 5·A2 4·D3 3·G3 2·B3 1·E4`. The string
   you are tuning is highlighted, green when it is in tune. It changes with
   the tuning and the instrument.

   ![Guitar in Drop D, orange display](docs/display-guitar-dropd.png)

The string is recognised automatically. To tune a string that is very far
off, click it under the display (or press **1–6**, string number): it stays
the reference even beyond ±50 cents. Click it again, or press **A** or
**Esc**, to go back to automatic. In **Chromatic** the nearest note is shown,
whatever the tuning.

States without a note:

| Display | Meaning |
|---|---|
| NO INPUT · Select an input | no channel selected |
| NO INPUT · Input disconnected — waiting for it to come back | the interface is gone; it resumes when it is back |
| PLAY A STRING · Listening… | the channel is open but nothing is playing |
| UNSTABLE SIGNAL | there is sound but no clear pitch (noise, two strings) |

## Pedal Mode test host

`falco-pedal-host` shows the Tuner as it will look on the Falco Effects
pedalboard.

![Pedal host](docs/pedal-host-tune.png)

- The pedal is on the right: display, tuning, strings, instrument and the
  round **footswitch** with its LED. Click it or press **Space** or **F**.
  One press is one change, even when held down.
  - **BYPASS**: the signal passes through, nothing is analysed.
  - **TUNE · MUTE**: the Tuner listens to the clean signal and the end of
    the chain is silenced within 5 ms, effect tails included.
- On the left is a simulated chain: source (synthetic string with adjustable
  detune, or a PipeWire input), test drive and delay, the Mixer's user mute
  and fader, an independent backing track and the level meters.
- The host plays no audio: read the levels on the meters.

Suggested test: turn on Test Delay, wait for the tails and press the
footswitch. "Chain output" drops to −∞ while the upstream tap and the
backing track keep their level. Then turn on the user mute and remove the
Tuner from the board: the channel stays muted.

If you still hear the instrument during TUNE with a real interface, it comes
from the interface's hardware direct monitoring or another path outside the
chain.

## Options

| Option | Effect |
|---|---|
| `--list` | print the input channels and exit |
| `--demo` | simulated strings, no PipeWire |
| `--lang en` / `--lang it` | language for this session |
| `--size WxH` | window size |
| `--theme NAME` | display colour: `studio`, `orange`, `red`, `yellow` |
| `--off` | start with the tuner off |
| `--snapshot FILE` | save the window as PNG and exit |

Preferences are in `~/.config/falcotuner/settings`. The language follows
`~/.config/falcomixer/language`.

## Safe with the rest of the suite

Falco Tuner only reads one channel. It does not change PipeWire's quantum,
sample rate, default devices or volumes, and plays nothing. Its stream asks
for a large latency, so it never forces a smaller quantum on Mixer and
Recorder.
