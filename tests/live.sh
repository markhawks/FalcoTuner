#!/usr/bin/env bash
# Capture test on a PRIVATE PipeWire server: no access to devices or to the
# session's PipeWire, nothing changes in the user's graph or settings.
# A stereo tone (E2 82.41 Hz on FL, G3 196 Hz on FR) is played into a null
# source; the test captures one channel, then the other. There is no session
# manager on the private server, so this script makes the links.
set -eu
cd "$(dirname "$0")/.."
mkdir -p target
runtime=$(mktemp -d "$PWD/target/ft-test.XXXXXXXX")
export PIPEWIRE_RUNTIME_DIR="$runtime" XDG_RUNTIME_DIR="$runtime" PIPEWIRE_REMOTE=falcotuner-test
pids=()
cleanup() { kill "${pids[@]}" 2>/dev/null || true; wait 2>/dev/null || true; rm -rf "$runtime"; }
trap cleanup EXIT
pipewire -c "$PWD/tests/pipewire.conf" &
pids+=($!)
for _ in {1..100}; do [[ -S "$runtime/falcotuner-test" ]] && break; sleep 0.02; done
test -S "$runtime/falcotuner-test"

python3 - "$runtime/tone.wav" <<'PY'
import math, struct, sys, wave
rate, secs = 48000, 30
with wave.open(sys.argv[1], "wb") as w:
    w.setnchannels(2); w.setsampwidth(2); w.setframerate(rate)
    frames = bytearray()
    for i in range(rate * secs):
        l = 0.3 * math.sin(2 * math.pi * 82.407 * i / rate)
        r = 0.3 * math.sin(2 * math.pi * 196.0 * i / rate)
        frames += struct.pack("<hh", int(l * 32767), int(r * 32767))
    w.writeframes(bytes(frames))
PY
pw-cat --playback -P '{ adapter.auto-port-config = { mode = dsp position = preserve } }' "$runtime/tone.wav" &
pids+=($!)

# Keep linking: tone → null source, null source → whatever capture stream exists.
(
    while true; do
        pw-link pw-cat:output_FL Tone-test:playback_FL 2>/dev/null || true
        pw-link pw-cat:output_FR Tone-test:playback_FR 2>/dev/null || true
        mapfile -t ins < <(pw-link -i | grep '^falcotuner-capture:' | sort)
        if (( ${#ins[@]} >= 2 )); then
            pw-link Tone-test:monitor_FL "${ins[0]}" 2>/dev/null || true
            pw-link Tone-test:monitor_FR "${ins[1]}" 2>/dev/null || true
        fi
        sleep 0.05
    done
) &
pids+=($!)

timeout 60 cargo test --offline --release -p falco-pw-input private_capture -- --ignored --nocapture
