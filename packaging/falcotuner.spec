%global debug_package %{nil}
%global appid io.github.markhawks.FalcoTuner
Name: falcotuner
Version: 0.1.0
Release: 0.2.alpha2%{?dist}
Summary: Bass and guitar tuner for PipeWire, part of Falco Studio
License: AGPL-3.0-or-later AND MIT AND Apache-2.0 AND (Apache-2.0 WITH LLVM-exception) AND BSD-3-Clause AND ISC AND Unicode-3.0
Source0: %{name}-%{version}.tar.gz
BuildRequires: rust cargo gcc clang-libs gtk4-devel pipewire-devel pkgconf-pkg-config desktop-file-utils
Requires: gtk4 >= 4.10
Requires: pipewire

%description
FalcoTuner tunes a 4-string bass or a 6-string guitar from one channel of a
PipeWire input, with guided presets (E Standard, Drop D, D Standard) or
chromatic mode, a large display readable from a distance and the look of
FalcoMixer. It never changes PipeWire settings and creates no audio return.
The package also contains falco-pedal-host, a test host for the Tuner as a
virtual pedal (simulated chain, footswitch, silent tuning).

%prep
%autosetup -n %{name}-%{version}

%build
# Shown in About, next to the version.
export FALCOTUNER_RPM=%{version}-%{release}
cargo build --frozen --release

%install
install -Dm755 target/release/falcotuner %{buildroot}%{_bindir}/falcotuner
install -Dm755 target/release/falco-pedal-host %{buildroot}%{_bindir}/falco-pedal-host
install -Dm644 packaging/%{appid}.desktop %{buildroot}%{_datadir}/applications/%{appid}.desktop
install -Dm644 packaging/%{appid}.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/%{appid}.svg
# Corresponding source, as the AGPL asks.
install -Dm644 %{SOURCE0} %{buildroot}%{_datadir}/%{name}/source/%{name}-%{version}.tar.gz

%check
desktop-file-validate packaging/%{appid}.desktop
cargo test --frozen --release --workspace

%files
%license LICENSE crates/falco-tuner-ui/assets/falcomixer/README.md
%doc README.md README.it.md HOWTO.md HOWTO.it.md TODO.md docs/ARCHITETTURA.md
%{_bindir}/falcotuner
%{_bindir}/falco-pedal-host
%{_datadir}/applications/%{appid}.desktop
%{_datadir}/icons/hicolor/scalable/apps/%{appid}.svg
%{_datadir}/%{name}/

%changelog
* Tue Dec 29 2026 FalcoTuner developers - 0.1.0-0.2.alpha2
- ON/OFF button: off releases the input and stops the analysis.
- Display colours Studio, Orange, Red, Yellow; in tune always green.
- String legend at the bottom of the display (6-E2 5-A2 ...).
- Compact window: input and tuning as short buttons, window controls.
- Fixes: tuning selector not responding, stereo device listed as mono,
  --demo no longer writes the preferences.

* Tue Dec 29 2026 FalcoTuner developers - 0.1.0-0.1.alpha1
- First alpha: YIN detector, guided and chromatic tuning for bass and guitar,
  PipeWire input with alias and per-port presets, Pedal Mode test host.
