# Falco Tuner

Tuner for 4-string bass and 6-string guitar, part of the **Falco Studio**
suite for Linux, with [Falco Mixer](https://github.com/markhawks/FalcoMixer)
and [Falco Recorder](https://github.com/markhawks/FalcoRecorder). It runs as
a standalone app on one PipeWire input and as a **virtual pedal** for the
future Falco Effects pedalboard, with the same engine and the same display.

Status: **0.1.0 Alpha 2**. [Italiano](README.it.md) ·
[How to use](HOWTO.md) · [Guida all'uso](HOWTO.it.md) ·
[Architecture and decisions (it)](docs/ARCHITETTURA.md) · [TODO (it)](TODO.md)

![Standalone app, demo mode](docs/standalone-demo.png)

## Features

- Guided presets **E Standard**, **Drop D**, **D Standard**, plus **Chromatic**.
- Automatic string recognition, or a pinned string (click a string, keys
  1–6; A or Esc go back to automatic). A pinned string stays the reference
  even beyond ±50 cents.
- Large note with octave, −50…+50 cent arc, ▶ ◀ direction arrows (flat:
  tune up; sharp: tune down), signed cents and a word that is readable
  without colour. Green when within ±3 cents for 100 ms, lost beyond ±5.
- The bottom of the display lists how every string must be tuned
  (`6·E2 5·A2 4·D3 …`), with the string being tuned highlighted.
- No input, silence and unstable signal are told apart; no stale green.
- One channel of one device at a time, never L+R summed. Alias, instrument
  and preset are remembered per port. When the device is unplugged it waits
  for the same device to come back and never falls back to the laptop
  microphone.
- Compact window: input and tuning are two small buttons; the selected
  source is also written on the display.
- **ON / OFF** button: off releases the input and stops all analysis, for
  when the tuner is not needed; the display shows BYPASS.
- Display colours: **Studio** (teal), **Orange**, **Red**, **Yellow**. In
  tune is always green.
- Never changes PipeWire quantum, rate or settings; no audio output; works
  with Mixer and Recorder open or closed.
- English and Italian, following Falco Mixer's language setting.

| Orange | Red | Yellow |
|---|---|---|
| ![Orange](docs/theme-orange.png) | ![Red](docs/theme-red.png) | ![Yellow](docs/theme-yellow.png) |

## Install (Fedora 45)

Download the RPM from the
[releases](https://github.com/markhawks/FalcoTuner/releases) and install it:

```bash
sudo dnf install ./falcotuner-0.1.0-0.2.alpha2.fc45.x86_64.rpm
```

It installs `falcotuner`, `falco-pedal-host` and the desktop entry. Start
**Falco Tuner** from GNOME, or `falcotuner` from a terminal.

## Build from source

```bash
sudo dnf install rust cargo gcc gtk4-devel pipewire-devel
git clone https://github.com/markhawks/FalcoTuner.git
cd FalcoTuner
cargo build --release
./target/release/falcotuner             # real PipeWire input
./target/release/falcotuner --list      # list input ports and exit
./target/release/falcotuner --demo      # SIMULATED strings, no PipeWire
./target/release/falcotuner --lang it   # language for this session
./target/release/falcotuner --theme orange  # display colour (studio, orange, red, yellow)
./target/release/falco-pedal-host       # Pedal Mode test host
```

GTK 4.10 or later. Same Rust dependencies as Mixer and Recorder (gtk4
0.11.5, pipewire 0.10.1).

## Pedal Mode test host

![Pedal test host, TUNE · MUTE](docs/pedal-host-tune.png)

`falco-pedal-host` simulates a pedalboard line around the Tuner pedal: a
clean instrument source (synthetic string or a PipeWire input), test drive
and delay with long tails, the Mixer's user mute and fader, an independent
backing track, and meters at every point. The round footswitch (or
**Space**/**F**) toggles **BYPASS** and **TUNE · MUTE**: one press is one
transition. The host plays nothing back; levels are shown on the meters.
The test effects are fixtures, not the future Falco Effects pedals.

## Tests

```bash
cargo test --workspace --release   # unit and synthetic acceptance tests
bash tests/live.sh                 # real capture on a PRIVATE, isolated PipeWire server
cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all --check
bash packaging/build-rpm.sh        # RPM in target/rpmbuild/RPMS/x86_64/
```

`tests/live.sh` starts a private PipeWire server under `target/`, with no
devices and without touching your session.

Alpha 2 has been tested with simulated signals and on the private server;
tests with a real bass and guitar on an M-Audio M-Track Duo are listed in
[TODO.md](TODO.md).

## Layout

| Crate | Role |
|---|---|
| `falco-tuner-core` | YIN engine, analysis worker, notes, presets, stabilisation |
| `falco-pedal` | generic pedal contract and host chain |
| `falco-tuner-pedal` | the Tuner as a pedal |
| `falco-pw-input` | PipeWire inputs |
| `falco-tuner-ui` | shared display, controls and theme |
| `falcotuner` | standalone app |
| `falco-pedal-host` | Pedal Mode test host |

## License

AGPL-3.0-or-later. Theme and falcon from Falco Mixer, copied unchanged (see
`crates/falco-tuner-ui/assets/falcomixer/README.md`).
