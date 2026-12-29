//! Standalone window: wires the PipeWire adapter (or the demo source) to the
//! analyser, the musical logic and the shared display.
//!
//! Data path: PipeWire thread → `Feed` (lock-free ring) → analysis worker →
//! GUI timer (every 15 ms) → `Tuner` → `TunerDisplay`.
use crate::demo::{self, Demo};
use crate::settings::{PortPrefs, Settings};
use crate::{APP_ID, APP_NAME, Args, STAGE};
use falco_pw_input::{self as pwi, Port};
use falco_tuner_core::{
    Analyzer, AnalyzerConfig, Feed, Instrument, Preset, Status, Tuner, detector_for, music,
};
use falco_tuner_ui::i18n::{self, tr};
use falco_tuner_ui::{
    InstrumentSwitch, PowerButton, StringRow, ThemeButton, TunerDisplay, View, compact_dropdown,
    picker_items, theme,
};
use gtk4::{self as gtk, glib, prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub fn pw_options() -> pwi::Options {
    pwi::Options {
        app_name: APP_NAME.into(),
        app_id: APP_ID.into(),
        node_prefix: "falcotuner".into(),
        // Never ask the graph for a smaller quantum than Mixer/Recorder use.
        latency: Some("1024/48000".into()),
        extra: vec![],
    }
}

/// `"M-Track Duo · Input 1 (FL)"`, or the alias instead of the device.
pub fn port_label(p: &Port, alias: Option<&str>) -> String {
    let chan = if p.channels > 1 {
        format!(
            " · {} {} ({})",
            tr("Input", "Ingresso"),
            p.channel + 1,
            p.position
        )
    } else {
        String::new()
    };
    match alias {
        Some(a) => format!("{a} — {}{chan}", p.description),
        None => format!("{}{chan}", p.description),
    }
}

/// Short name for buttons and the display: the alias, or the first word of
/// the device ("PCM2900C") with the channel number.
pub fn port_short(p: &Port, alias: Option<&str>) -> String {
    if let Some(a) = alias {
        return a.to_string();
    }
    let dev: String = p
        .description
        .split_whitespace()
        .next()
        .unwrap_or(&p.node_name)
        .chars()
        .take(14)
        .collect();
    if p.channels > 1 {
        format!("{dev} · {}", p.channel + 1)
    } else {
        dev
    }
}

/// Mutable state (no widgets: GTK signals may re-enter while it is borrowed).
struct State {
    settings: Settings,
    /// Preferences are written to disk (not in --demo).
    persist: bool,
    ports: Vec<Port>,
    /// Keys shown in the input list, in order (may include a missing port).
    listed: Vec<String>,
    selected: Option<String>,
    tuner: Tuner,
    analyzer: Analyzer,
    feed: Arc<Feed>,
    pw: Option<pwi::Handle>,
    demo: Option<Demo>,
    session: u32,
    capturing: bool,
    rate: u32,
    message: Option<String>,
    fatal: Option<String>,
    started_at: Option<Instant>,
}

impl State {
    fn prefs(&mut self, key: &str) -> PortPrefs {
        let channel = self
            .ports
            .iter()
            .find(|p| p.key() == key)
            .map_or(0, |p| p.channel);
        self.settings.port(key, channel).clone()
    }

    fn save(&self) {
        if !self.persist {
            return;
        }
        if let Err(e) = self.settings.save(&Settings::path()) {
            eprintln!("falcotuner: saving preferences: {e}");
        }
    }

    fn port(&self, key: &str) -> Option<&Port> {
        self.ports.iter().find(|p| p.key() == key)
    }

    /// Stop the current line and start `key` (if present).
    fn start(&mut self) {
        self.pw_stop();
        self.demo = None;
        self.capturing = false;
        self.session += 1;
        self.analyzer.reset();
        self.tuner.set_input(false);
        let Some(key) = self.selected.clone() else {
            self.message = None;
            return;
        };
        if !self.settings.enabled {
            // Off: input released, nothing analysed; the choices stay.
            self.message = None;
            let prefs = self.prefs(&key);
            self.tuner.configure(prefs.instrument, prefs.preset);
            return;
        }
        let prefs = self.prefs(&key);
        self.tuner.configure(prefs.instrument, prefs.preset);
        self.reconfigure_analyzer();
        if let Some(port) = self.port(&key).cloned() {
            if self.pw.is_some() {
                self.message = Some(tr("Connecting…", "Collegamento…").into());
                let feed = self.feed.clone();
                if let Some(pw) = &self.pw {
                    pw.send(pwi::Cmd::Capture(Box::new(pwi::Capture {
                        session: self.session,
                        port,
                        sink: Box::new(move |s| feed.push(s)),
                    })));
                }
            } else {
                // Demo: notes of the preset (or a chromatic walk).
                let strings = self.tuner.strings();
                let notes = if strings.is_empty() {
                    match prefs.instrument {
                        Instrument::Bass => vec![30, 35, 40],
                        Instrument::Guitar => vec![61, 54, 69],
                    }
                } else {
                    strings.to_vec()
                };
                self.demo = Some(Demo::start(notes, self.feed.clone()));
                self.rate = demo::RATE;
                self.capturing = true;
                self.tuner.set_input(true);
                self.message = None;
                self.started_at = Some(Instant::now());
            }
        } else {
            self.message = Some(
                tr(
                    "Input not connected — waiting for it to come back",
                    "Ingresso non collegato — in attesa che ritorni",
                )
                .into(),
            );
        }
    }

    fn pw_stop(&self) {
        if let Some(pw) = &self.pw {
            pw.send(pwi::Cmd::Stop);
        }
    }

    fn reconfigure_analyzer(&self) {
        let want = AnalyzerConfig::new(detector_for(self.tuner.instrument(), self.rate));
        if self.analyzer.config() != want {
            self.analyzer.reconfigure(want);
        }
    }
}

#[derive(Clone)]
struct Ui {
    win: gtk::ApplicationWindow,
    display: TunerDisplay,
    strings: StringRow,
    instrument: InstrumentSwitch,
    input: gtk::DropDown,
    preset: gtk::DropDown,
    alias: gtk::Entry,
    status: gtk::Label,
    updating: Rc<Cell<bool>>,
    /// Instrument the preset list was built for.
    preset_inst: Rc<Cell<Option<Instrument>>>,
}

type Shared = Rc<RefCell<State>>;

pub fn build(app: &gtk::Application, args: &Args) {
    theme::install();
    let demo_mode = args.demo;
    let mut settings = if demo_mode {
        Settings::default()
    } else {
        Settings::load(&Settings::path())
    };
    if let Some(t) = args.theme {
        settings.theme = t;
    }
    if args.off {
        settings.enabled = false;
    }
    let rate = 48_000;
    let (analyzer, feed) =
        Analyzer::spawn(AnalyzerConfig::new(detector_for(Instrument::Bass, rate)));
    let ports = if demo_mode {
        let p = |channel, position: &str| Port {
            node_name: "falcotuner-demo".into(),
            description: tr("Demo (simulated strings)", "Demo (corde simulate)").into(),
            channel,
            channels: 2,
            position: position.into(),
        };
        let ports = vec![p(0, "FL"), p(1, "FR")];
        settings.last = Some(ports[0].key());
        ports
    } else {
        vec![]
    };
    let state = Rc::new(RefCell::new(State {
        settings,
        persist: !demo_mode,
        ports,
        listed: vec![],
        selected: None,
        tuner: Tuner::new(Instrument::Bass, Preset::EStandard),
        analyzer,
        feed: Arc::new(feed),
        pw: (!demo_mode).then(|| pwi::spawn(pw_options())),
        demo: None,
        session: 0,
        capturing: false,
        rate,
        message: None,
        fatal: None,
        started_at: None,
    }));

    let win = gtk::ApplicationWindow::builder()
        .application(app)
        .title(if demo_mode {
            "FalcoTuner · Demo"
        } else {
            "FalcoTuner · PipeWire"
        })
        .default_width(args.size.0)
        .default_height(args.size.1)
        .build();
    let bar = theme::titlebar(
        &win,
        "FalcoTuner",
        if demo_mode {
            "Demo"
        } else {
            "PipeWire · Standalone"
        },
        STAGE,
    );

    // Top bar: input (with alias) and tuning.
    let input_box = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let input = compact_dropdown(16);
    input.set_hexpand(false);
    i18n::bind(&input, |w| {
        let t = tr("Input", "Ingresso");
        w.update_property(&[gtk::accessible::Property::Label(t)]);
    });
    let alias_button = gtk::MenuButton::new();
    alias_button.set_icon_name("document-edit-symbolic");
    alias_button.add_css_class("file");
    let alias_pop = gtk::Popover::new();
    alias_pop.add_css_class("rename");
    alias_pop.add_css_class("bass");
    let alias_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let alias_title = gtk::Label::new(None);
    alias_title.add_css_class("rename-title");
    alias_title.set_halign(gtk::Align::Start);
    i18n::bind(&alias_title, |l| {
        l.set_text(tr("Name of this input", "Nome di questo ingresso"))
    });
    let alias = gtk::Entry::new();
    i18n::bind(&alias, |e| {
        e.set_placeholder_text(Some(tr("e.g. Bass, Guitar", "es. Basso, Chitarra")))
    });
    let alias_save = gtk::Button::new();
    alias_save.add_css_class("suggested-action");
    i18n::bind(&alias_save, |b| b.set_label(tr("Save", "Salva")));
    alias_box.append(&alias_title);
    alias_box.append(&alias);
    alias_box.append(&alias_save);
    alias_pop.set_child(Some(&alias_box));
    alias_button.set_popover(Some(&alias_pop));
    i18n::bind(&alias_button, |b| {
        let t = tr(
            "Rename this input (alias)",
            "Rinomina questo ingresso (alias)",
        );
        b.set_tooltip_text(Some(t));
        b.update_property(&[gtk::accessible::Property::Label(t)]);
    });
    // Two compact buttons: the options appear only when pressed.
    let input_row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    input_row.append(&input);
    input_row.append(&alias_button);
    input_box.append(&input_row);
    let preset = compact_dropdown(14);
    i18n::bind(&preset, |w| {
        w.update_property(&[gtk::accessible::Property::Label(tr(
            "Tuning",
            "Accordatura",
        ))])
    });
    input_box.append(&preset);
    input_box.set_valign(gtk::Align::Center);
    input_box.set_margin_start(18);
    bar.append(&input_box);

    // Body: display and strings, instrument selector on the right side.
    let display = TunerDisplay::new();
    let st = state.clone();
    let strings = StringRow::new(move |pin| st.borrow_mut().tuner.pin(pin));
    let body = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    body.add_css_class("tuner-body");
    let column = gtk::Box::new(gtk::Orientation::Vertical, 12);
    column.set_hexpand(true);
    column.append(display.widget());
    column.append(strings.widget());
    body.append(&column);

    let status = gtk::Label::new(None);
    status.set_xalign(0.);
    status.add_css_class("statusline");
    status.set_ellipsize(gtk::pango::EllipsizeMode::End);

    let updating = Rc::new(Cell::new(false));
    // The instrument switch needs the Ui: built with a late-bound handler.
    let ui_cell: Rc<RefCell<Option<Ui>>> = Rc::default();
    let (st, uc) = (state.clone(), ui_cell.clone());
    let instrument = InstrumentSwitch::new(move |i| {
        let Some(ui) = uc.borrow().clone() else {
            return;
        };
        if ui.updating.get() {
            return;
        }
        {
            let mut s = st.borrow_mut();
            let preset = s.tuner.preset();
            s.tuner.configure(i, preset);
            if let Some(k) = s.selected.clone() {
                s.prefs(&k);
                if let Some(p) = s.settings.ports.get_mut(&k) {
                    p.instrument = i;
                }
                s.save();
            }
            s.reconfigure_analyzer();
            if s.demo.is_some() {
                s.start();
            }
        }
        defer_controls(&ui, &st);
    });
    // Right side: ON/OFF on top, instrument in the middle, display colour
    // at the bottom (no extra width).
    let st = state.clone();
    let uc = ui_cell.clone();
    let power = PowerButton::new(move |on| {
        {
            let mut s = st.borrow_mut();
            if s.settings.enabled == on {
                return;
            }
            s.settings.enabled = on;
            s.save();
            s.start();
        }
        if let Some(ui) = uc.borrow().clone() {
            defer_controls(&ui, &st);
        }
    });
    let st = state.clone();
    let theme_button = ThemeButton::new(move |t| {
        let mut s = st.borrow_mut();
        s.settings.theme = t;
        s.save();
    });
    // Read first: setting the toggle runs its handler, which borrows.
    let (saved_theme, enabled) = {
        let s = state.borrow();
        (s.settings.theme, s.settings.enabled)
    };
    theme_button.set(saved_theme);
    power.widget().set_active(enabled);
    let side = gtk::Box::new(gtk::Orientation::Vertical, 10);
    side.append(power.widget());
    side.append(instrument.widget());
    side.append(theme_button.widget());
    body.append(&side);

    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.append(&body);
    root.append(&status);
    body.set_vexpand(true);
    win.set_child(Some(&root));

    let ui = Ui {
        win: win.clone(),
        display,
        strings,
        instrument,
        input,
        preset,
        alias,
        status,
        updating,
        preset_inst: Rc::default(),
    };
    *ui_cell.borrow_mut() = Some(ui.clone());

    // Input chosen.
    let (st, u) = (state.clone(), ui.clone());
    ui.input.connect_selected_notify(move |dd| {
        if u.updating.get() {
            return;
        }
        {
            let mut s = st.borrow_mut();
            let key = s.listed.get(dd.selected() as usize).cloned();
            if key.is_none() || key == s.selected {
                return;
            }
            s.selected = key.clone();
            s.settings.last = key;
            s.save();
            s.start();
        }
        refresh_inputs(&u, &st);
        defer_controls(&u, &st);
    });
    // Preset chosen.
    let (st, u) = (state.clone(), ui.clone());
    ui.preset.connect_selected_notify(move |dd| {
        if u.updating.get() {
            return;
        }
        let Some(&p) = Preset::ALL.get(dd.selected() as usize) else {
            return;
        };
        {
            let mut s = st.borrow_mut();
            let inst = s.tuner.instrument();
            s.tuner.configure(inst, p);
            if let Some(k) = s.selected.clone() {
                s.prefs(&k);
                if let Some(x) = s.settings.ports.get_mut(&k) {
                    x.preset = p;
                }
                s.save();
            }
            if s.demo.is_some() {
                s.start();
            }
        }
        defer_controls(&u, &st);
    });
    // Alias saved.
    let (st, u, pop) = (state.clone(), ui.clone(), alias_pop.clone());
    let save_alias = move || {
        {
            let mut s = st.borrow_mut();
            let Some(k) = s.selected.clone() else { return };
            let text = u.alias.text().trim().to_string();
            s.prefs(&k);
            if let Some(p) = s.settings.ports.get_mut(&k) {
                p.alias = (!text.is_empty()).then_some(text);
            }
            s.save();
        }
        pop.popdown();
        refresh_inputs(&u, &st);
    };
    let sa = save_alias.clone();
    alias_save.connect_clicked(move |_| sa());
    ui.alias.connect_activate(move |_| save_alias());
    let (st, u) = (state.clone(), ui.clone());
    alias_pop.connect_show(move |_| {
        let s = st.borrow();
        let alias = s
            .selected
            .as_ref()
            .and_then(|k| s.settings.ports.get(k))
            .and_then(|p| p.alias.clone())
            .unwrap_or_default();
        u.alias.set_text(&alias);
    });

    // Keyboard: 1–6 pin a string by number, A or Escape back to automatic.
    let keys = gtk::EventControllerKey::new();
    let (st, u) = (state.clone(), ui.clone());
    keys.connect_key_pressed(move |_, key, _, _| {
        use gtk::gdk::Key;
        let pin = {
            let s = st.borrow();
            let n = s.tuner.strings().len();
            match key {
                Key::Escape | Key::a | Key::A => Some(None),
                k => k
                    .to_unicode()
                    .and_then(|c| c.to_digit(10))
                    .map(|d| d as usize)
                    .filter(|&d| d >= 1 && d <= n)
                    .map(|d| Some(n - d)),
            }
        };
        match pin {
            Some(p) => {
                st.borrow_mut().tuner.pin(p);
                refresh_controls(&u, &st);
                glib::Propagation::Stop
            }
            None => glib::Propagation::Proceed,
        }
    });
    win.add_controller(keys);

    // Initial selection.
    {
        let mut s = state.borrow_mut();
        s.selected = s.settings.last.clone();
        if demo_mode {
            s.start();
        }
    }
    refresh_inputs(&ui, &state);
    refresh_controls(&ui, &state);

    // Poll the PipeWire events and the analyser; update the display.
    let (st, u) = (state.clone(), ui.clone());
    glib::timeout_add_local(Duration::from_millis(15), move || {
        let (inputs_changed, controls_changed) = poll(&st);
        if inputs_changed {
            refresh_inputs(&u, &st);
        }
        if controls_changed {
            refresh_controls(&u, &st);
        }
        refresh_display(&u, &st);
        glib::ControlFlow::Continue
    });

    // Stop capture before the window goes (frees the PipeWire stream).
    let st = state.clone();
    win.connect_close_request(move |_| {
        let mut s = st.borrow_mut();
        s.demo = None;
        s.pw = None;
        glib::Propagation::Proceed
    });

    win.present();
    if let Some(path) = args.snapshot.clone() {
        let delay = std::env::var("FALCO_SNAPSHOT_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(if demo_mode { 3200 } else { 1500 });
        theme::snapshot_then_quit(&win, app, path, delay);
    }
}

/// Handle PipeWire events and analysis frames. Returns whether the input
/// list and the controls need refreshing.
fn poll(st: &Shared) -> (bool, bool) {
    let mut s = st.borrow_mut();
    let (mut inputs, mut controls) = (false, false);
    let events: Vec<pwi::Event> =
        s.pw.as_ref()
            .map(|pw| pw.events.try_iter().collect())
            .unwrap_or_default();
    for e in events {
        match e {
            pwi::Event::Ports(p) => {
                s.ports = p;
                inputs = true;
                if s.selected.is_none() {
                    // First start: prefer the first channel of a USB device,
                    // never a laptop microphone.
                    s.selected = s
                        .ports
                        .iter()
                        .find(|p| p.node_name.contains("usb") && p.channel == 0)
                        .map(Port::key);
                    if s.selected.is_some() {
                        s.settings.last = s.selected.clone();
                        s.save();
                        s.start();
                        controls = true;
                    }
                } else if !s.capturing
                    && let Some(k) = s.selected.clone()
                    && s.port(&k).is_some()
                    && s.message.as_deref() != Some(tr("Connecting…", "Collegamento…"))
                {
                    // The chosen input is back: resume on it only.
                    s.start();
                    controls = true;
                }
            }
            pwi::Event::Started { session, rate } if session == s.session => {
                s.capturing = true;
                if rate > 0 {
                    s.rate = rate;
                }
                s.reconfigure_analyzer();
                // Drop anything left from the previous line.
                s.analyzer.reset();
                s.tuner.set_input(true);
                s.message = None;
                s.started_at = Some(Instant::now());
            }
            pwi::Event::Stopped { session, reason } if session == s.session => {
                s.capturing = false;
                s.tuner.set_input(false);
                s.message = Some(match reason {
                    pwi::StopReason::Disconnected => tr(
                        "Input disconnected — waiting for it to come back",
                        "Ingresso scollegato — in attesa che ritorni",
                    )
                    .to_string(),
                    pwi::StopReason::Error(e) => format!("PipeWire: {e}"),
                });
            }
            pwi::Event::Fatal(e) => {
                s.capturing = false;
                s.tuner.set_input(false);
                s.fatal = Some(e);
            }
            _ => {}
        }
    }
    let frames = s.analyzer.drain();
    for f in &frames {
        s.tuner.feed(&f.measure, f.at);
    }
    s.tuner.tick(Instant::now());
    (inputs, controls)
}

fn refresh_display(u: &Ui, st: &Shared) {
    let s = st.borrow();
    let reading = *s.tuner.reading();
    u.display.set(View {
        reading,
        instrument: s.tuner.instrument(),
        preset: s.tuner.preset(),
        pinned: s.tuner.pinned(),
        bypass: !s.settings.enabled,
        message: if s.settings.enabled {
            s.fatal.clone().or_else(|| s.message.clone())
        } else {
            Some(
                tr(
                    "Tuner off · press ON to tune",
                    "Accordatore spento · premi ON per accordare",
                )
                .into(),
            )
        },
        theme: s.settings.theme,
        source: s.selected.as_ref().map(|k| {
            let alias = s.settings.ports.get(k).and_then(|p| p.alias.as_deref());
            s.port(k)
                .map(|p| port_short(p, alias))
                .unwrap_or_else(|| alias.unwrap_or(k).to_string())
        }),
    });
    u.strings.update(&reading, s.tuner.pinned());
    let line = if let Some(f) = &s.fatal {
        format!("PipeWire: {f}")
    } else {
        let src = s
            .selected
            .as_ref()
            .map(|k| {
                let alias = s.settings.ports.get(k).and_then(|p| p.alias.as_deref());
                s.port(k)
                    .map(|p| port_label(p, alias))
                    .unwrap_or_else(|| alias.unwrap_or(k).to_string())
            })
            .unwrap_or_else(|| tr("no input selected", "nessun ingresso scelto").into());
        let state = if !s.settings.enabled {
            tr("OFF, input released", "SPENTO, ingresso libero")
        } else {
            match reading.status {
                Status::NoInput => tr("waiting", "in attesa"),
                Status::Silence => tr("silence", "silenzio"),
                Status::Unstable => tr("unstable signal", "segnale instabile"),
                Status::Pitched => tr("listening", "in ascolto"),
            }
        };
        let mode = if !s.persist {
            tr("SIMULATED signal", "segnale SIMULATO")
        } else {
            "PipeWire"
        };
        format!(
            "{mode} · {} Hz · {src} · {state} · {}",
            s.rate,
            music::sequence(s.tuner.instrument(), s.tuner.preset())
        )
    };
    if u.status.text() != line {
        u.status.set_text(&line);
    }
}

/// Input list from the known ports, keeping a missing selected port visible.
fn refresh_inputs(u: &Ui, st: &Shared) {
    let (labels, index) = {
        let mut s = st.borrow_mut();
        let mut keys: Vec<String> = s.ports.iter().map(Port::key).collect();
        let mut labels: Vec<(String, String)> = s
            .ports
            .iter()
            .map(|p| {
                let alias = s
                    .settings
                    .ports
                    .get(&p.key())
                    .and_then(|x| x.alias.as_deref());
                (port_label(p, alias), port_short(p, alias))
            })
            .collect();
        if let Some(k) = s.selected.clone()
            && !keys.contains(&k)
        {
            let alias = s.settings.ports.get(&k).and_then(|p| p.alias.clone());
            let name = alias.unwrap_or_else(|| k.clone());
            let full = format!("⚠ {name} ({})", tr("not connected", "non collegato"));
            labels.insert(0, (full, format!("⚠ {name}")));
            keys.insert(0, k);
        }
        if keys.is_empty() {
            let none = tr("No input found", "Nessun ingresso trovato").to_string();
            labels.push((none.clone(), none));
        }
        let index = s
            .selected
            .as_ref()
            .and_then(|k| keys.iter().position(|x| x == k));
        s.listed = keys;
        (labels, index)
    };
    u.updating.set(true);
    u.input.set_model(Some(&picker_items(&labels)));
    u.input
        .set_selected(index.map_or(gtk::INVALID_LIST_POSITION, |i| i as u32));
    u.updating.set(false);
}

/// Refresh the controls after the current signal handler has returned: a
/// drop-down must not get a new model while it is notifying its selection.
fn defer_controls(u: &Ui, st: &Shared) {
    let (u, st) = (u.clone(), st.clone());
    glib::idle_add_local_once(move || refresh_controls(&u, &st));
}

/// Instrument switch, preset list (with the string sequence) and strings.
fn refresh_controls(u: &Ui, st: &Shared) {
    let (inst, preset, has_input) = {
        let s = st.borrow();
        (s.tuner.instrument(), s.tuner.preset(), s.selected.is_some())
    };
    u.updating.set(true);
    u.instrument.set(inst);
    // Labels depend only on the instrument: rebuild the list only then.
    if u.preset_inst.replace(Some(inst)) != Some(inst) {
        let labels: Vec<(String, String)> = Preset::ALL
            .iter()
            .map(|&p| {
                if p.is_chromatic() {
                    let c = tr("Chromatic", "Cromatico").to_string();
                    (c.clone(), c)
                } else {
                    let name = p.label().to_string();
                    (format!("{name} — {}", music::sequence(inst, p)), name)
                }
            })
            .collect();
        u.preset.set_model(Some(&picker_items(&labels)));
    }
    let index = Preset::ALL.iter().position(|&p| p == preset).unwrap_or(0) as u32;
    if u.preset.selected() != index {
        u.preset.set_selected(index);
    }
    u.preset.set_sensitive(has_input);
    u.updating.set(false);
    u.strings.configure(inst, preset);
    let s = st.borrow();
    u.strings.update(s.tuner.reading(), s.tuner.pinned());
    let _ = &u.win;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        let p = Port {
            node_name: "alsa_input.usb-x".into(),
            description: "M-Track Duo".into(),
            channel: 1,
            channels: 2,
            position: "FR".into(),
        };
        let l = port_label(&p, Some("Chitarra"));
        assert!(l.starts_with("Chitarra — M-Track Duo"));
        assert!(l.contains("2 (FR)"));
        let mono = Port {
            channels: 1,
            channel: 0,
            position: "MONO".into(),
            ..p
        };
        assert_eq!(port_label(&mono, None), "M-Track Duo");
    }
}
