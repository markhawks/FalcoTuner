//! Controls around the display: vertical instrument selector, string row
//! and (pedal only) the footswitch.
use crate::display::DisplayTheme;
use crate::i18n::{self, tr};
use falco_tuner_core::{Instrument, Note, Preset, Reading, music};
use gtk4::cairo::{FontSlant, FontWeight};
use gtk4::{self as gtk, prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// BASS / GUITAR written vertically on the right side; a click switches.
#[derive(Clone)]
pub struct InstrumentSwitch {
    button: gtk::Button,
    area: gtk::DrawingArea,
    current: Rc<Cell<Instrument>>,
}

impl InstrumentSwitch {
    pub fn new(on_change: impl Fn(Instrument) + 'static) -> Self {
        let current = Rc::new(Cell::new(Instrument::Bass));
        let area = gtk::DrawingArea::new();
        area.set_content_width(44);
        area.set_vexpand(true);
        let cur = current.clone();
        area.set_draw_func(move |_, c, w, h| {
            let (w, h) = (f64::from(w), f64::from(h));
            let inst = cur.get();
            c.save().ok();
            c.translate(w / 2., h / 2.);
            c.rotate(-std::f64::consts::FRAC_PI_2);
            c.select_font_face("sans-serif", FontSlant::Normal, FontWeight::Bold);
            let label = inst.label();
            let size = (w * 0.62).min(h / (label.len() as f64 * 0.95)).max(10.);
            c.set_font_size(size);
            let ext = c.text_extents(label).ok();
            let tw = ext.map(|e| e.x_advance()).unwrap_or(0.);
            // Suite accent: cyan for bass (FalcoMixer's bass strip), amber for guitar.
            let (r, g, b) = match inst {
                Instrument::Bass => (0.086, 0.906, 0.867),
                Instrument::Guitar => (1.0, 0.792, 0.259),
            };
            c.set_source_rgba(r, g, b, 0.18);
            for d in [-1.5, 1.5] {
                c.move_to(-tw / 2. + d, size * 0.36);
                let _ = c.show_text(label);
            }
            c.set_source_rgb(r, g, b);
            c.move_to(-tw / 2., size * 0.36);
            let _ = c.show_text(label);
            c.restore().ok();
        });
        let button = gtk::Button::new();
        button.set_child(Some(&area));
        button.add_css_class("instrument-switch");
        let (cur, a) = (current.clone(), area.clone());
        let on_change = Rc::new(on_change);
        button.connect_clicked(move |b| {
            let next = cur.get().other();
            cur.set(next);
            a.queue_draw();
            describe(b, next);
            on_change(next);
        });
        let s = Self {
            button,
            area,
            current,
        };
        let cur = s.current.clone();
        i18n::bind(&s.button, move |b| describe(b, cur.get()));
        s
    }

    pub fn widget(&self) -> &gtk::Button {
        &self.button
    }

    /// Show `i` without notifying.
    pub fn set(&self, i: Instrument) {
        if self.current.replace(i) != i {
            self.area.queue_draw();
            describe(&self.button, i);
        }
    }
}

fn describe(b: &gtk::Button, i: Instrument) {
    let (now, next) = match i {
        Instrument::Bass => (tr("Bass", "Basso"), tr("guitar", "chitarra")),
        Instrument::Guitar => (tr("Guitar", "Chitarra"), tr("bass", "basso")),
    };
    let text = format!(
        "{now} — {} {next}",
        tr("click to switch to", "clic per passare a")
    );
    b.set_tooltip_text(Some(&text));
    b.update_property(&[gtk::accessible::Property::Label(&text)]);
}

/// The strings of the preset, lowest first. Click to pin a string as the
/// reference; click it again for automatic recognition.
#[derive(Clone)]
pub struct StringRow {
    row: gtk::Box,
    shown: Rc<Cell<Option<(Instrument, Preset)>>>,
    buttons: Rc<RefCell<Vec<gtk::ToggleButton>>>,
    on_pin: Rc<dyn Fn(Option<usize>)>,
    updating: Rc<Cell<bool>>,
}

impl StringRow {
    pub fn new(on_pin: impl Fn(Option<usize>) + 'static) -> Self {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.add_css_class("strings");
        row.set_halign(gtk::Align::Center);
        Self {
            row,
            shown: Rc::default(),
            buttons: Rc::default(),
            on_pin: Rc::new(on_pin),
            updating: Rc::default(),
        }
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.row
    }

    /// Rebuild for an instrument and preset (Chromatic shows a note line).
    pub fn configure(&self, instrument: Instrument, preset: Preset) {
        if self.shown.replace(Some((instrument, preset))) == Some((instrument, preset)) {
            return;
        }
        while let Some(c) = self.row.first_child() {
            self.row.remove(&c);
        }
        self.buttons.borrow_mut().clear();
        let strings = music::strings(instrument, preset);
        if strings.is_empty() {
            let l = gtk::Label::new(None);
            l.add_css_class("chromatic-hint");
            i18n::bind(&l, |l| {
                l.set_text(tr(
                    "Chromatic: all twelve notes, nearest one shown with its octave",
                    "Cromatico: tutte le dodici note, mostrata la più vicina con l'ottava",
                ))
            });
            self.row.append(&l);
            return;
        }
        for (i, &m) in strings.iter().enumerate() {
            let number = music::string_number(instrument, i);
            let b = gtk::ToggleButton::new();
            b.add_css_class("key");
            b.add_css_class("string-key");
            let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let n = gtk::Label::new(Some(&number.to_string()));
            n.add_css_class("string-number");
            let note = gtk::Label::new(Some(&Note::new(m).label()));
            note.add_css_class("string-note");
            content.append(&n);
            content.append(&note);
            b.set_child(Some(&content));
            let label = Note::new(m).label();
            i18n::bind(&b, move |b| {
                let t = format!(
                    "{} {number} · {label} — {}",
                    tr("String", "Corda"),
                    tr(
                        "click to pin as reference",
                        "clic per fissarla come riferimento"
                    )
                );
                b.set_tooltip_text(Some(&t));
                b.update_property(&[gtk::accessible::Property::Label(&t)]);
            });
            let (buttons, on_pin, updating) = (
                self.buttons.clone(),
                self.on_pin.clone(),
                self.updating.clone(),
            );
            b.connect_toggled(move |b| {
                if updating.get() {
                    return;
                }
                let pinned = b.is_active().then_some(i);
                updating.set(true);
                for (k, o) in buttons.borrow().iter().enumerate() {
                    if k != i {
                        o.set_active(false);
                    }
                }
                updating.set(false);
                on_pin(pinned);
            });
            self.row.append(&b);
            self.buttons.borrow_mut().push(b);
        }
    }

    /// Highlight the target string and show green when in tune.
    pub fn update(&self, reading: &Reading, pinned: Option<usize>) {
        self.updating.set(true);
        for (i, b) in self.buttons.borrow().iter().enumerate() {
            b.set_active(pinned == Some(i));
            let current = reading.string == Some(i) && reading.note.is_some() && !reading.held;
            set_class(b, "current", current);
            set_class(b, "intune", current && reading.locked);
        }
        self.updating.set(false);
    }
}

pub fn set_class(w: &impl IsA<gtk::Widget>, class: &str, on: bool) {
    if on {
        w.add_css_class(class);
    } else {
        w.remove_css_class(class);
    }
}

/// Round footswitch with LED and state text (pedal mode only).
/// `on_press` is called once per press, on the way down.
#[derive(Clone)]
pub struct FootswitchView {
    root: gtk::Box,
    led: gtk::Box,
    state: gtk::Label,
    button: gtk::Button,
}

impl FootswitchView {
    pub fn new(on_press: impl Fn() + 'static) -> Self {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
        root.set_halign(gtk::Align::Center);
        let led = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        led.add_css_class("pedal-led");
        led.set_halign(gtk::Align::Center);
        led.set_accessible_role(gtk::AccessibleRole::Presentation);
        let button = gtk::Button::new();
        button.add_css_class("footswitch");
        button.set_halign(gtk::Align::Center);
        let state = gtk::Label::new(Some("BYPASS"));
        state.add_css_class("pedal-state");
        // React on press, not release, like a real switch; one press, one
        // transition (a GestureClick press does not auto-repeat).
        let click = gtk::GestureClick::new();
        click.connect_pressed(move |g, _, _, _| {
            g.set_state(gtk::EventSequenceState::Claimed);
            on_press();
        });
        button.add_controller(click);
        button.set_focusable(false);
        i18n::bind(&button, |b| {
            let t = tr(
                "Footswitch (Space or F): tune in silence / back to playing",
                "Pedale (Spazio o F): accorda in silenzio / torna a suonare",
            );
            b.set_tooltip_text(Some(t));
            b.update_property(&[gtk::accessible::Property::Label(t)]);
        });
        root.append(&led);
        root.append(&button);
        root.append(&state);
        Self {
            root,
            led,
            state,
            button,
        }
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    pub fn button(&self) -> &gtk::Button {
        &self.button
    }

    pub fn set_engaged(&self, on: bool) {
        set_class(&self.led, "on", on);
        set_class(&self.state, "on", on);
        self.state
            .set_text(if on { "TUNE · MUTE" } else { "BYPASS" });
    }
}

/// Separates the full label (open list) from the short one (button) in the
/// strings of a [`compact_dropdown`] model.
const SHORT_SEP: char = '\u{1f}';

/// Model for a [`compact_dropdown`]: `(full, short)` labels.
pub fn picker_items(items: &[(String, String)]) -> gtk::StringList {
    let joined: Vec<String> = items
        .iter()
        .map(|(full, short)| format!("{full}{SHORT_SEP}{short}"))
        .collect();
    let refs: Vec<&str> = joined.iter().map(String::as_str).collect();
    gtk::StringList::new(&refs)
}

/// A compact selector button: closed, it shows only the short label (at most
/// `chars` characters, full name in the tooltip); the options with their
/// full names appear only when it is pressed. GTK's default would size the
/// button to the longest option, making windows very wide.
pub fn compact_dropdown(chars: i32) -> gtk::DropDown {
    let dd = gtk::DropDown::from_strings(&[]);
    let factory = |compact: bool| {
        let f = gtk::SignalListItemFactory::new();
        f.connect_setup(move |_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            let l = gtk::Label::new(None);
            l.set_xalign(0.);
            item.set_child(Some(&l));
        });
        f.connect_bind(move |_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            if let (Some(l), Some(s)) = (
                item.child().and_downcast::<gtk::Label>(),
                item.item().and_downcast::<gtk::StringObject>(),
            ) {
                let text = s.string();
                let (full, short) = text.split_once(SHORT_SEP).unwrap_or((&text, &text));
                if compact {
                    // Truncated here: an ellipsizing label would shrink to "…".
                    let n = usize::try_from(chars).unwrap_or(0);
                    let mut shown: String = short.chars().take(n).collect();
                    if short.chars().count() > n {
                        shown.push('…');
                    }
                    l.set_text(&shown);
                    l.set_tooltip_text(Some(full));
                } else {
                    l.set_text(full);
                }
            }
        });
        f
    };
    dd.set_factory(Some(&factory(true)));
    dd.set_list_factory(Some(&factory(false)));
    dd
}

/// Small round swatch of a display theme.
fn swatch(theme: DisplayTheme, size: i32) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::new();
    a.set_content_width(size);
    a.set_content_height(size);
    a.set_valign(gtk::Align::Center);
    a.set_draw_func(move |_, c, w, h| {
        let n = theme.swatch();
        let f = |s: u32| f64::from((n >> s) & 0xff) / 255.;
        let r = f64::from(w.min(h)) / 2. - 1.;
        c.arc(
            f64::from(w) / 2.,
            f64::from(h) / 2.,
            r,
            0.,
            std::f64::consts::TAU,
        );
        c.set_source_rgb(f(16), f(8), f(0));
        let _ = c.fill_preserve();
        c.set_source_rgba(0., 0., 0., 0.6);
        c.set_line_width(1.5);
        let _ = c.stroke();
    });
    a
}

/// Display colour button: a swatch of the current theme; the themes are
/// listed only when it is pressed.
#[derive(Clone)]
pub struct ThemeButton {
    button: gtk::MenuButton,
    current: Rc<Cell<DisplayTheme>>,
    shown: gtk::Box,
    choices: Rc<RefCell<Vec<(DisplayTheme, gtk::ToggleButton)>>>,
    updating: Rc<Cell<bool>>,
}

impl ThemeButton {
    pub fn new(on_change: impl Fn(DisplayTheme) + 'static) -> Self {
        let button = gtk::MenuButton::new();
        button.add_css_class("theme-button");
        button.set_always_show_arrow(false);
        let shown = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        shown.set_halign(gtk::Align::Center);
        button.set_child(Some(&shown));
        let pop = gtk::Popover::new();
        pop.add_css_class("rename");
        let list = gtk::Box::new(gtk::Orientation::Vertical, 4);
        let title = gtk::Label::new(None);
        title.add_css_class("rename-title");
        title.set_halign(gtk::Align::Start);
        i18n::bind(&title, |l| {
            l.set_text(tr("Display colour", "Colore del display"))
        });
        list.append(&title);
        let current = Rc::new(Cell::new(DisplayTheme::Studio));
        let choices: Rc<RefCell<Vec<(DisplayTheme, gtk::ToggleButton)>>> = Rc::default();
        let updating = Rc::new(Cell::new(false));
        let on_change = Rc::new(on_change);
        let mut first: Option<gtk::ToggleButton> = None;
        for t in DisplayTheme::ALL {
            let b = gtk::ToggleButton::new();
            b.add_css_class("theme-choice");
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            row.append(&swatch(t, 16));
            let l = gtk::Label::new(None);
            l.set_xalign(0.);
            i18n::bind(&l, move |l| l.set_text(t.label()));
            row.append(&l);
            b.set_child(Some(&row));
            if let Some(f) = &first {
                b.set_group(Some(f));
            } else {
                first = Some(b.clone());
            }
            let (cur, upd, cb, pop, me) = (
                current.clone(),
                updating.clone(),
                on_change.clone(),
                pop.clone(),
                button.clone(),
            );
            b.connect_toggled(move |b| {
                if !b.is_active() || upd.get() {
                    return;
                }
                cur.set(t);
                Self::show(&me, t);
                pop.popdown();
                cb(t);
            });
            list.append(&b);
            choices.borrow_mut().push((t, b));
        }
        pop.set_child(Some(&list));
        button.set_popover(Some(&pop));
        i18n::bind(&button, |b| {
            let t = tr("Display colour", "Colore del display");
            b.set_tooltip_text(Some(t));
            b.update_property(&[gtk::accessible::Property::Label(t)]);
        });
        let me = Self {
            button,
            current,
            shown,
            choices,
            updating,
        };
        me.set(DisplayTheme::Studio);
        me
    }

    fn show(button: &gtk::MenuButton, t: DisplayTheme) {
        if let Some(b) = button.child().and_downcast::<gtk::Box>() {
            while let Some(c) = b.first_child() {
                b.remove(&c);
            }
            b.append(&swatch(t, 18));
        }
    }

    /// Show `t` without calling the handler.
    pub fn set(&self, t: DisplayTheme) {
        self.current.set(t);
        self.updating.set(true);
        for (x, b) in self.choices.borrow().iter() {
            b.set_active(*x == t);
        }
        self.updating.set(false);
        let _ = &self.shown;
        Self::show(&self.button, t);
    }

    pub fn get(&self) -> DisplayTheme {
        self.current.get()
    }

    pub fn widget(&self) -> &gtk::MenuButton {
        &self.button
    }
}

/// ON / OFF of the standalone tuner, with a LED: off releases the input and
/// stops all analysis.
#[derive(Clone)]
pub struct PowerButton {
    button: gtk::ToggleButton,
}

impl PowerButton {
    pub fn new(on_change: impl Fn(bool) + 'static) -> Self {
        let button = gtk::ToggleButton::new();
        button.add_css_class("power");
        let col = gtk::Box::new(gtk::Orientation::Vertical, 3);
        col.set_halign(gtk::Align::Center);
        let led = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        led.add_css_class("power-led");
        led.set_halign(gtk::Align::Center);
        let label = gtk::Label::new(Some("ON"));
        label.add_css_class("power-label");
        col.append(&led);
        col.append(&label);
        button.set_child(Some(&col));
        button.set_active(true);
        button.add_css_class("on");
        let l = label.clone();
        button.connect_toggled(move |b| {
            let on = b.is_active();
            l.set_text(if on { "ON" } else { "OFF" });
            if on {
                b.add_css_class("on");
            } else {
                b.remove_css_class("on");
            }
            on_change(on);
        });
        i18n::bind(&button, |b| {
            let t = tr(
                "Tuner on / off (off releases the input)",
                "Accordatore acceso / spento (spento libera l'ingresso)",
            );
            b.set_tooltip_text(Some(t));
            b.update_property(&[gtk::accessible::Property::Label(t)]);
        });
        Self { button }
    }

    pub fn widget(&self) -> &gtk::ToggleButton {
        &self.button
    }
}
