//! Falco Pedal Host: an independent test host for Falco Studio virtual
//! pedals, until the Falco Effects pedalboard exists. It runs one simulated
//! instrument chain with the Falco Tuner pedal, two test effects with tails
//! and an independent backing track, and shows where the Tuner listens
//! (clean send) and where it mutes (chain output, before the mix).
//!
//! The sound is simulated or taken from a PipeWire input; nothing is played
//! back: levels are shown on meters.
mod engine;
mod testfx;

use engine::{Cmd, Meters, SLOT_DELAY, SLOT_DRIVE, SLOT_TUNER, Source};
use falco_pedal::Footswitch;
use falco_pw_input as pwi;
use falco_tuner_core::{Instrument, Note, Preset, music, ring};
use falco_tuner_pedal::TunerView;
use falco_tuner_ui::i18n::{self, Lang, tr};
use falco_tuner_ui::{
    FootswitchView, InstrumentSwitch, StringRow, TunerDisplay, View, compact_dropdown,
    picker_items, theme,
};
use gtk4::{self as gtk, glib, prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

const APP_ID: &str = "io.github.markhawks.FalcoPedalHost";

struct Args {
    size: (i32, i32),
    snapshot: Option<std::path::PathBuf>,
    engage: bool,
}

fn parse() -> Result<Args, String> {
    let mut a = Args {
        size: (1180, 720),
        snapshot: None,
        engage: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() {
        match x.as_str() {
            "--lang" => i18n::set(
                it.next()
                    .as_deref()
                    .and_then(Lang::parse)
                    .ok_or("--lang: en|it")?,
            ),
            "--size" => {
                let v = it.next().ok_or("--size WIDTHxHEIGHT")?;
                a.size = v
                    .split_once('x')
                    .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
                    .ok_or("--size WIDTHxHEIGHT")?;
            }
            "--snapshot" => a.snapshot = Some(it.next().ok_or("--snapshot FILE")?.into()),
            // Development: start with the Tuner engaged (for snapshots).
            "--engage" => a.engage = true,
            "-h" | "--help" => {
                println!(
                    "Usage: falco-pedal-host [--lang en|it] [--size WxH]\n\n\
                     Test host for the Falco Tuner pedal: simulated chain, footswitch on\n\
                     screen or with Space / F. Source: simulated string or a PipeWire input.\n\
                     Nothing is played back; levels are shown on meters."
                );
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(a)
}

fn main() -> glib::ExitCode {
    i18n::set(i18n::from_config());
    let args = match parse() {
        Ok(a) => Rc::new(a),
        Err(e) => {
            eprintln!("falco-pedal-host: {e}");
            return glib::ExitCode::from(2);
        }
    };
    let app = gtk::Application::builder()
        .application_id(APP_ID)
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(move |app| build(app, &args));
    app.run_with_args(&["falco-pedal-host"])
}

/// Notes offered by the synthetic string: every open string of the presets.
fn synth_notes() -> Vec<i32> {
    let mut v: Vec<i32> = [Instrument::Bass, Instrument::Guitar]
        .into_iter()
        .flat_map(|i| {
            [Preset::EStandard, Preset::DropD, Preset::DStandard]
                .into_iter()
                .flat_map(move |p| music::strings(i, p).iter().copied())
        })
        .collect();
    v.sort();
    v.dedup();
    v
}

struct Host {
    view: TunerView,
    cmd: mpsc::SyncSender<Cmd>,
    meters: Arc<Meters>,
    stop: Arc<AtomicBool>,
    audio: Option<std::thread::JoinHandle<()>>,
    pw: Option<pwi::Handle>,
    producer: Arc<ring::Producer>,
    ports: Vec<pwi::Port>,
    session: u32,
    footswitch: Footswitch,
    /// Source shown on the display next to the input level.
    source: String,
    theme: falco_tuner_ui::DisplayTheme,
    levels: [f64; 5],
    ticks: u32,
}

impl Host {
    fn send(&self, c: Cmd) {
        let _ = self.cmd.try_send(c);
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.audio.take() {
            let _ = t.join();
        }
    }
}

fn panel(title: (&'static str, &'static str)) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 6);
    b.add_css_class("host-panel");
    let l = gtk::Label::new(None);
    l.add_css_class("host-title");
    l.set_xalign(0.);
    i18n::bind(&l, move |l| l.set_text(tr(title.0, title.1)));
    b.append(&l);
    b
}

fn row(
    label: (&'static str, &'static str),
    w: &(impl IsA<gtk::Widget> + IsA<gtk::Accessible>),
) -> gtk::Box {
    let r = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let l = gtk::Label::new(None);
    l.set_xalign(0.);
    l.set_hexpand(true);
    i18n::bind(&l, move |l| l.set_text(tr(label.0, label.1)));
    r.append(&l);
    r.append(w);
    w.update_property(&[gtk::accessible::Property::Label(label.0)]);
    r
}

fn build(app: &gtk::Application, args: &Args) {
    theme::install();
    let (pedal, view) =
        falco_tuner_pedal::tuner_pedal(Instrument::Bass, Preset::EStandard, engine::RATE);
    let (producer, consumer) = ring::ring(16_384);
    let meters = Arc::new(Meters::default());
    let (cmd, rx) = mpsc::sync_channel(64);
    let stop = Arc::new(AtomicBool::new(false));
    let eng = engine::Engine::new(pedal, Some(consumer), meters.clone());
    let audio = engine::spawn(eng, rx, stop.clone());
    let host = Rc::new(RefCell::new(Host {
        view,
        cmd,
        meters,
        stop,
        audio: Some(audio),
        pw: None,
        producer: Arc::new(producer),
        ports: vec![],
        session: 0,
        footswitch: Footswitch::default(),
        source: tr("Test string", "Corda di prova").into(),
        theme: Default::default(),
        levels: [0.; 5],
        ticks: 0,
    }));
    if args.engage {
        host.borrow().send(Cmd::Footswitch(SLOT_TUNER));
    }

    let win = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Falco Pedal Host · TEST")
        .default_width(args.size.0)
        .default_height(args.size.1)
        .build();
    let bar = theme::titlebar(
        &win,
        "Falco Pedal Host",
        "Test host · Pedal Mode",
        "Alpha 2",
    );
    let legend = gtk::Label::new(None);
    legend.add_css_class("legend");
    i18n::bind(&legend, |l| {
        l.set_text(tr(
            "TEST HOST · SIMULATED CHAIN · NO PLAYBACK",
            "HOST DI PROVA · CATENA SIMULATA · NESSUNA RIPRODUZIONE",
        ))
    });
    bar.append(&legend);

    // ---- Left: host controls ----
    let left = gtk::Box::new(gtk::Orientation::Vertical, 10);
    left.set_size_request(400, -1);

    let source = panel((
        "SOURCE (clean instrument signal)",
        "SORGENTE (segnale pulito dello strumento)",
    ));
    let src_dd = compact_dropdown(24);
    source.append(&row(("Signal", "Segnale"), &src_dd));
    let notes = synth_notes();
    let labels: Vec<String> = notes.iter().map(|&m| Note::new(m).label()).collect();
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    let note_dd = gtk::DropDown::from_strings(&refs);
    note_dd.set_selected(notes.iter().position(|&n| n == 28).unwrap_or(0) as u32);
    let pluck = gtk::Button::new();
    i18n::bind(&pluck, |b| b.set_label(tr("Pluck", "Pizzica")));
    let note_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    note_row.append(&note_dd);
    note_row.append(&pluck);
    source.append(&row(("Synthetic string", "Corda sintetica"), &note_row));
    let detune = gtk::Scale::with_range(gtk::Orientation::Horizontal, -60., 60., 0.5);
    detune.set_value(-12.);
    detune.set_size_request(200, -1);
    detune.set_draw_value(true);
    detune.set_digits(1);
    detune.add_mark(0., gtk::PositionType::Bottom, None);
    source.append(&row(("Detune (cents)", "Scordatura (cent)"), &detune));
    let auto = gtk::CheckButton::new();
    auto.set_active(true);
    source.append(&row(("Re-pluck every 3 s", "Ripizzica ogni 3 s"), &auto));

    let chain = panel((
        "CHAIN (one instrument line)",
        "CATENA (una linea strumento)",
    ));
    let present = gtk::Switch::new();
    present.set_active(true);
    present.set_halign(gtk::Align::End);
    chain.append(&row(
        ("Tuner on the board", "Tuner sulla pedaliera"),
        &present,
    ));
    let drive = gtk::ToggleButton::with_label("ON");
    chain.append(&row(
        (
            "Test Drive (after the tap)",
            "Test Drive (dopo il prelievo)",
        ),
        &drive,
    ));
    let delay = gtk::ToggleButton::with_label("ON");
    chain.append(&row(
        ("Test Delay, long tails", "Test Delay, code lunghe"),
        &delay,
    ));
    let user_mute = gtk::ToggleButton::with_label("MUTE");
    user_mute.add_css_class("mute");
    chain.append(&row(
        ("User mute (Mixer)", "Mute utente (Mixer)"),
        &user_mute,
    ));
    let fader = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0., 1., 0.01);
    fader.set_value(1.);
    fader.set_size_request(160, -1);
    chain.append(&row(("Fader (Mixer)", "Fader (Mixer)"), &fader));
    let backing = gtk::Switch::new();
    backing.set_active(true);
    backing.set_halign(gtk::Align::End);
    chain.append(&row(
        ("Independent backing track", "Base indipendente"),
        &backing,
    ));
    let show_display = gtk::Switch::new();
    show_display.set_active(true);
    show_display.set_halign(gtk::Align::End);
    chain.append(&row(
        ("Show the pedal display", "Mostra il display del pedale"),
        &show_display,
    ));

    let meter_panel = panel(("LEVELS (peak)", "LIVELLI (picco)"));
    let names = [
        ("Clean input → Tuner", "Ingresso pulito → Tuner"),
        ("Upstream tap (recording)", "Presa a monte (registrazione)"),
        ("Chain out (downstream)", "Uscita catena (a valle)"),
        ("Backing", "Base"),
        ("Mix", "Mix"),
    ];
    let bars: Vec<(gtk::LevelBar, gtk::Label)> = names
        .iter()
        .map(|&n| {
            let bar = gtk::LevelBar::for_interval(0., 1.);
            bar.set_size_request(150, 10);
            bar.set_valign(gtk::Align::Center);
            // Block class = first offset at or above the value.
            bar.add_offset_value("low", 0.9);
            bar.add_offset_value("high", 0.97);
            bar.add_offset_value("full", 1.0);
            let value = gtk::Label::new(Some("−∞ dB"));
            value.add_css_class("host-meter-label");
            value.set_width_chars(8);
            let b = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            b.append(&bar);
            b.append(&value);
            meter_panel.append(&row(n, &b));
            (bar, value)
        })
        .collect();
    let gain_label = gtk::Label::new(None);
    gain_label.add_css_class("host-meter-label");
    gain_label.set_xalign(0.);
    meter_panel.append(&gain_label);
    let note = gtk::Label::new(None);
    note.add_css_class("host-note");
    note.set_wrap(true);
    note.set_xalign(0.);
    note.set_max_width_chars(52);
    i18n::bind(&note, |l| {
        l.set_text(tr(
            "The Tuner listens to a copy of the clean signal before the effects and asks the host to mute this chain at its output, after the effects, so delay tails are silenced too. The backing and the upstream tap are not affected. Hardware direct monitoring and external parallel paths are outside the chain: if you still hear the instrument, that is where it comes from.",
            "Il Tuner ascolta una copia del segnale pulito prima degli effetti e chiede all'host di silenziare questa catena alla sua uscita, dopo gli effetti, così si spengono anche le code del delay. Base e presa a monte non cambiano. Il monitoraggio diretto hardware e i percorsi paralleli esterni sono fuori dalla catena: se senti ancora lo strumento, arriva da lì.",
        ))
    });
    meter_panel.append(&note);

    left.append(&source);
    left.append(&chain);
    left.append(&meter_panel);
    let left_scroll = gtk::ScrolledWindow::new();
    left_scroll.set_child(Some(&left));
    left_scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
    left_scroll.set_propagate_natural_width(true);

    // ---- Right: the pedal ----
    let pedal_body = gtk::Box::new(gtk::Orientation::Vertical, 10);
    pedal_body.add_css_class("pedal-body");
    pedal_body.set_hexpand(true);
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let pname = gtk::Label::new(Some("FALCO TUNER"));
    pname.add_css_class("pedal-name");
    pname.set_hexpand(true);
    pname.set_xalign(0.);
    let preset_dd = compact_dropdown(14);
    head.append(&pname);
    head.append(&preset_dd);
    let h = host.clone();
    let theme_button = falco_tuner_ui::ThemeButton::new(move |t| h.borrow_mut().theme = t);
    theme_button.widget().add_css_class("compact");
    head.append(theme_button.widget());
    let display = TunerDisplay::new();
    let h = host.clone();
    let strings = StringRow::new(move |p| h.borrow_mut().view.pin(p));
    let face = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let face_col = gtk::Box::new(gtk::Orientation::Vertical, 8);
    face_col.set_hexpand(true);
    face_col.append(display.widget());
    face_col.append(strings.widget());
    face.append(&face_col);
    let updating = Rc::new(Cell::new(false));
    let refresh_presets: Rc<dyn Fn()> = {
        let (h, dd, s, u) = (
            host.clone(),
            preset_dd.clone(),
            strings.clone(),
            updating.clone(),
        );
        let built: Cell<Option<Instrument>> = Cell::new(None);
        Rc::new(move || {
            let (inst, preset) = {
                let h = h.borrow();
                (h.view.tuner().instrument(), h.view.tuner().preset())
            };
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
            u.set(true);
            // Labels depend only on the instrument.
            if built.replace(Some(inst)) != Some(inst) {
                dd.set_model(Some(&picker_items(&labels)));
            }
            let index = Preset::ALL.iter().position(|&p| p == preset).unwrap_or(0) as u32;
            if dd.selected() != index {
                dd.set_selected(index);
            }
            u.set(false);
            s.configure(inst, preset);
        })
    };
    let (h, rp) = (host.clone(), refresh_presets.clone());
    let instrument = InstrumentSwitch::new(move |i| {
        {
            let mut h = h.borrow_mut();
            let p = h.view.tuner().preset();
            h.view.configure(i, p);
        }
        rp();
    });
    face.append(instrument.widget());
    let (h, rp, u) = (host.clone(), refresh_presets.clone(), updating.clone());
    preset_dd.connect_selected_notify(move |dd| {
        if u.get() {
            return;
        }
        if let Some(&p) = Preset::ALL.get(dd.selected() as usize) {
            {
                let mut h = h.borrow_mut();
                let i = h.view.tuner().instrument();
                h.view.configure(i, p);
            }
            // After the handler: no model change while the list notifies.
            let rp = rp.clone();
            glib::idle_add_local_once(move || rp());
        }
    });
    refresh_presets();
    let h = host.clone();
    let foot = FootswitchView::new(move || h.borrow().send(Cmd::Footswitch(SLOT_TUNER)));
    pedal_body.append(&head);
    pedal_body.append(&face);
    pedal_body.append(foot.widget());

    let body = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    body.add_css_class("tuner-body");
    body.append(&left_scroll);
    body.append(&pedal_body);
    win.set_child(Some(&body));

    // ---- Wiring ----
    let h = host.clone();
    let send = move |c: Cmd| h.borrow().send(c);
    let s = send.clone();
    let (nd, nts) = (note_dd.clone(), notes.clone());
    pluck.connect_clicked(move |_| s(Cmd::Pluck(nts[nd.selected() as usize])));
    let s = send.clone();
    let nts = notes.clone();
    note_dd.connect_selected_notify(move |d| s(Cmd::Pluck(nts[d.selected() as usize])));
    let s = send.clone();
    detune.connect_value_changed(move |d| s(Cmd::Detune(d.value())));
    let s = send.clone();
    auto.connect_toggled(move |a| s(Cmd::AutoPluck(a.is_active())));
    let s = send.clone();
    present.connect_active_notify(move |p| s(Cmd::Present(SLOT_TUNER, p.is_active())));
    let s = send.clone();
    drive.connect_toggled(move |_| s(Cmd::Footswitch(SLOT_DRIVE)));
    let s = send.clone();
    delay.connect_toggled(move |_| s(Cmd::Footswitch(SLOT_DELAY)));
    let s = send.clone();
    user_mute.connect_toggled(move |m| s(Cmd::UserMute(m.is_active())));
    let s = send.clone();
    fader.connect_value_changed(move |f| s(Cmd::Fader(f.value() as f32)));
    let s = send.clone();
    backing.connect_active_notify(move |b| s(Cmd::Backing(b.is_active())));
    let dw = display.widget().clone();
    let sw = strings.widget().clone();
    show_display.connect_active_notify(move |s| {
        // Hiding the display does not change the pedal state.
        dw.set_visible(s.is_active());
        sw.set_visible(s.is_active());
    });

    // Source list: synthetic string, then PipeWire input ports.
    let src_keys: Rc<RefCell<Vec<Option<pwi::Port>>>> = Rc::new(RefCell::new(vec![None]));
    let refresh_sources: Rc<dyn Fn()> = {
        let (h, dd, keys, u) = (
            host.clone(),
            src_dd.clone(),
            src_keys.clone(),
            updating.clone(),
        );
        Rc::new(move || {
            let h = h.borrow();
            let current = keys.borrow().get(dd.selected() as usize).cloned().flatten();
            let mut k: Vec<Option<pwi::Port>> = vec![None];
            k.extend(h.ports.iter().cloned().map(Some));
            let labels: Vec<String> =
                k.iter()
                    .map(|p| match p {
                        None => tr("Synthetic string (simulated)", "Corda sintetica (simulata)")
                            .to_string(),
                        Some(p) => format!(
                            "PipeWire · {} · {} {}",
                            p.description,
                            p.position,
                            p.channel + 1
                        ),
                    })
                    .collect();
            let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
            let sel = k
                .iter()
                .position(|p| p.as_ref().map(|p| p.key()) == current.as_ref().map(|p| p.key()));
            u.set(true);
            dd.set_model(Some(&gtk::StringList::new(&refs)));
            dd.set_selected(sel.unwrap_or(0) as u32);
            u.set(false);
            *keys.borrow_mut() = k;
        })
    };
    refresh_sources();
    let (h, keys, u) = (host.clone(), src_keys.clone(), updating.clone());
    src_dd.connect_selected_notify(move |dd| {
        if u.get() {
            return;
        }
        let port = keys.borrow().get(dd.selected() as usize).cloned().flatten();
        let mut h = h.borrow_mut();
        h.session += 1;
        match port {
            None => {
                if let Some(pw) = &h.pw {
                    pw.send(pwi::Cmd::Stop);
                }
                h.send(Cmd::Source(Source::Synth));
                h.source = tr("Test string", "Corda di prova").into();
            }
            Some(port) => {
                h.source = port
                    .description
                    .split_whitespace()
                    .next()
                    .unwrap_or("PipeWire")
                    .to_string();
                if port.channels > 1 {
                    h.source = format!("{} · {}", h.source, port.channel + 1);
                }
                let producer = h.producer.clone();
                let session = h.session;
                if let Some(pw) = &h.pw {
                    pw.send(pwi::Cmd::Capture(Box::new(pwi::Capture {
                        session,
                        port,
                        sink: Box::new(move |s| {
                            producer.push(s);
                        }),
                    })));
                }
                h.send(Cmd::Source(Source::Input));
            }
        }
    });
    // The PipeWire list is read only when the window is shown.
    host.borrow_mut().pw = Some(pwi::spawn(pwi::Options {
        app_name: "FalcoPedalHost".into(),
        app_id: APP_ID.into(),
        node_prefix: "falco-pedal-host".into(),
        latency: Some("1024/48000".into()),
        extra: vec![],
    }));

    // Keyboard footswitch: Space or F, one transition per press.
    let keys_ctl = gtk::EventControllerKey::new();
    keys_ctl.set_propagation_phase(gtk::PropagationPhase::Capture);
    let h = host.clone();
    keys_ctl.connect_key_pressed(move |_, key, _, _| {
        use gtk::gdk::Key;
        if matches!(key, Key::space | Key::f | Key::F) {
            let mut h = h.borrow_mut();
            if h.footswitch.press() {
                h.send(Cmd::Footswitch(SLOT_TUNER));
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    let h = host.clone();
    keys_ctl.connect_key_released(move |_, key, _, _| {
        use gtk::gdk::Key;
        if matches!(key, Key::space | Key::f | Key::F) {
            h.borrow_mut().footswitch.release();
        }
    });
    win.add_controller(keys_ctl);

    // GUI refresh: pedal view, footswitch LED, meters, PipeWire events.
    let (h, rs) = (host.clone(), refresh_sources.clone());
    let (inst_sw, strings_w) = (instrument.clone(), strings.clone());
    glib::timeout_add_local(Duration::from_millis(15), move || {
        let mut ports_changed = false;
        let mut hb = h.borrow_mut();
        let events: Vec<pwi::Event> = hb
            .pw
            .as_ref()
            .map(|p| p.events.try_iter().collect())
            .unwrap_or_default();
        for e in events {
            if let pwi::Event::Ports(p) = e {
                hb.ports = p;
                ports_changed = true;
            }
        }
        let reading = hb.view.update(Instant::now());
        let engaged = hb.meters.engaged[SLOT_TUNER].load(Ordering::Acquire);
        let on_board = hb.meters.present[SLOT_TUNER].load(Ordering::Acquire);
        let t = hb.view.tuner();
        display.set(View {
            reading,
            instrument: t.instrument(),
            preset: t.preset(),
            pinned: t.pinned(),
            bypass: !engaged,
            message: (!on_board).then(|| {
                tr(
                    "Pedal removed from the board",
                    "Pedale rimosso dalla pedaliera",
                )
                .into()
            }),
            source: Some(hb.source.clone()),
            theme: hb.theme,
        });
        inst_sw.set(t.instrument());
        strings_w.update(&reading, t.pinned());
        foot.set_engaged(engaged);
        foot.button().set_sensitive(on_board);
        hb.ticks = hb.ticks.wrapping_add(1);
        if hb.ticks % 4 != 0 {
            drop(hb);
            if ports_changed {
                rs();
            }
            return glib::ControlFlow::Continue;
        }
        let m = hb.meters.clone();
        let values = [
            Meters::take(&m.input),
            Meters::take(&m.upstream),
            Meters::take(&m.chain),
            Meters::take(&m.backing),
            Meters::take(&m.mix),
        ];
        for (i, ((bar, label), v)) in bars.iter().zip(values).enumerate() {
            // Peak hold with ~0.4 s release, on a 60 dB scale.
            let lvl = &mut hb.levels[i];
            *lvl = (f64::from(v)).max(*lvl * 0.75);
            let db = 20. * lvl.max(1e-6).log10();
            bar.set_value(((db + 60.) / 60.).clamp(0., 1.));
            let t = if db < -59. {
                "−∞ dB".to_string()
            } else {
                format!("{} dB", i18n::num(db, 1))
            };
            if label.text() != t {
                label.set_text(&t);
            }
        }
        let g = f32::from_bits(m.pedal_gain.load(Ordering::Acquire));
        let t = format!(
            "{} {}  ·  {}",
            tr("Chain mute gain:", "Guadagno mute catena:"),
            i18n::num(f64::from(g), 2),
            if engaged { "TUNE · MUTE" } else { "BYPASS" }
        );
        if gain_label.text() != t {
            gain_label.set_text(&t);
        }
        drop(hb);
        if ports_changed {
            rs();
        }
        glib::ControlFlow::Continue
    });

    let h = host.clone();
    win.connect_close_request(move |_| {
        h.borrow_mut().pw = None;
        glib::Propagation::Proceed
    });
    win.present();
    if let Some(path) = args.snapshot.clone() {
        theme::snapshot_then_quit(&win, app, path, 2500);
    }
}
