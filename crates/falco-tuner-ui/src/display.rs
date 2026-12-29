//! The tuner display, shared by the app and the pedal.
//!
//! Layout inspired by the readability of a compact pedal tuner (BOSS TU-02):
//! an arc of LED segments from −50 to +50 cents with a marked centre, a very
//! large note with smaller octave, arrows that say which way to turn the
//! peg, and the signed cents in figures. Colours and finish are Falco
//! Studio's (Studio Dark): teal glass face, amber, cyan, LED green.
//!
//! The indicator is animated by a critically damped spring at the display's
//! frame rate, so it moves fluidly between analysis frames (every ~21 ms)
//! without overshoot; redraws stop when nothing moves.
use crate::i18n::{num, tr};
use falco_tuner_core::{Instrument, Preset, Reading, Status, music};
use gtk4::cairo::{Context, FontSlant, FontWeight, LinearGradient};
use gtk4::{self as gtk, glib, prelude::*};
use std::cell::RefCell;
use std::f64::consts::PI;
use std::rc::Rc;

const GREEN: u32 = 0x47ff76;
const CYAN: u32 = 0x55ffdf;
const AMBER: u32 = 0xffca42;
const RED: u32 = 0xff5a4a;
const DIM: u32 = 0x6f8589;
const TEXT: u32 = 0xe8f4f5;
/// Half the angle spanned by the arc.
const SPAN: f64 = 55.0 * PI / 180.0;

/// Everything the display shows.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub reading: Reading,
    pub instrument: Instrument,
    pub preset: Preset,
    pub pinned: Option<usize>,
    /// Pedal in bypass: nothing is analysed.
    pub bypass: bool,
    /// Detail shown when there is no note (e.g. "Input disconnected").
    pub message: Option<String>,
    /// Selected source, written next to the input level.
    pub source: Option<String>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            reading: Reading::EMPTY,
            instrument: Instrument::Bass,
            preset: Preset::EStandard,
            pinned: None,
            bypass: false,
            message: None,
            source: None,
        }
    }
}

#[derive(Default)]
struct Anim {
    pos: f64,
    vel: f64,
    alpha: f64,
    last_us: i64,
}

struct Inner {
    view: View,
    anim: Anim,
    dirty: bool,
    /// What is visible, rounded as displayed: redraw only when it changes.
    key: String,
    label: String,
    /// Static layer (face, unlit segments, scale) for (width, height, scale, bypass).
    cache: Option<((i32, i32, i32, bool), gtk4::cairo::ImageSurface)>,
}

/// The visible content of `v`, rounded as it is drawn.
fn visible_key(v: &View) -> String {
    let r = &v.reading;
    let db = (20. * f64::from(r.level.max(1e-6)).log10())
        .clamp(-60., 0.)
        .round();
    format!(
        "{:?}|{:?}|{:?}|{:?}|{:?}|{}|{}|{:?}|{}|{:?}|{:?}|{:?}|{db}|{}|{:?}",
        r.status,
        r.note,
        r.string,
        r.cents.map(|c| (c * 10.).round() as i64),
        r.hz.map(|h| (h * 100.).round() as i64),
        r.locked,
        r.held,
        v.pinned,
        v.bypass,
        v.message,
        v.preset,
        v.instrument,
        crate::i18n::tr("en", "it"),
        v.source,
    )
}

#[derive(Clone)]
pub struct TunerDisplay {
    area: gtk::DrawingArea,
    inner: Rc<RefCell<Inner>>,
}

impl Default for TunerDisplay {
    fn default() -> Self {
        Self::new()
    }
}

impl TunerDisplay {
    pub fn new() -> Self {
        let area = gtk::DrawingArea::new();
        area.set_hexpand(true);
        area.set_vexpand(true);
        area.set_content_width(460);
        area.set_content_height(330);
        area.add_css_class("tuner-display");
        area.set_accessible_role(gtk::AccessibleRole::Img);
        let inner = Rc::new(RefCell::new(Inner {
            view: View::default(),
            anim: Anim::default(),
            dirty: true,
            key: String::new(),
            label: String::new(),
            cache: None,
        }));
        let i = inner.clone();
        area.set_draw_func(move |a, c, w, h| {
            let mut s = i.borrow_mut();
            let scale = a.scale_factor().max(1);
            let id = (w, h, scale, s.view.bypass);
            if s.cache.as_ref().is_none_or(|(k, _)| *k != id) {
                s.cache = static_layer(w, h, scale, &s.view).map(|surf| (id, surf));
            }
            let (fw, fh) = (f64::from(w), f64::from(h));
            match &s.cache {
                Some((_, surf)) => {
                    let _ = c.set_source_surface(surf, 0., 0.);
                    let _ = c.paint();
                }
                None => paint_static(c, fw, fh, &s.view),
            }
            paint_dynamic(c, fw, fh, &s.view, s.anim.pos, s.anim.alpha);
        });
        let i = inner.clone();
        area.add_tick_callback(move |a, clock| {
            let mut s = i.borrow_mut();
            let now = clock.frame_time();
            let dt = if s.anim.last_us == 0 {
                0.016
            } else {
                ((now - s.anim.last_us) as f64 / 1e6).clamp(0.0, 0.05)
            };
            s.anim.last_us = now;
            let r = s.view.reading;
            let target = r.cents.map(|c| c.clamp(-50.0, 50.0));
            let show = target.is_some() && !s.view.bypass;
            let mut moving = false;
            if let Some(t) = target {
                if s.anim.alpha == 0.0 {
                    // Appear in place, no sweep from the centre.
                    s.anim.pos = t;
                    s.anim.vel = 0.0;
                }
                // Critically damped spring, ω = 16 rad/s (~0.2 s to settle).
                let w = 16.0;
                let acc = w * w * (t - s.anim.pos) - 2.0 * w * s.anim.vel;
                s.anim.vel += acc * dt;
                s.anim.pos += s.anim.vel * dt;
                moving = (t - s.anim.pos).abs() > 0.05 || s.anim.vel.abs() > 0.1;
            }
            let goal = if show { 1.0 } else { 0.0 };
            if s.anim.alpha != goal {
                let step = dt * 8.0;
                s.anim.alpha = if goal > s.anim.alpha {
                    (s.anim.alpha + step).min(1.0)
                } else {
                    (s.anim.alpha - step).max(0.0)
                };
                moving = true;
            }
            if moving || s.dirty {
                s.dirty = false;
                a.queue_draw();
            }
            glib::ControlFlow::Continue
        });
        Self { area, inner }
    }

    pub fn widget(&self) -> &gtk::DrawingArea {
        &self.area
    }

    pub fn set(&self, view: View) {
        let mut s = self.inner.borrow_mut();
        let key = visible_key(&view);
        if key != s.key {
            s.key = key;
            s.dirty = true;
            let label = describe(&view);
            if label != s.label {
                self.area
                    .update_property(&[gtk::accessible::Property::Label(&label)]);
                s.label = label;
            }
        }
        // Always keep the latest target for the indicator animation.
        s.view = view;
    }

    pub fn view(&self) -> View {
        self.inner.borrow().view.clone()
    }
}

/// Text alternative of the display, for screen readers.
pub fn describe(v: &View) -> String {
    if v.bypass {
        return "Bypass".into();
    }
    match (v.reading.note, v.reading.cents) {
        (Some(n), Some(c)) => format!(
            "{} {} {} cent{}",
            n.label(),
            if c < 0.0 { "−" } else { "+" },
            num(c.abs(), 1),
            if v.reading.locked {
                format!(", {}", tr("in tune", "accordato"))
            } else {
                String::new()
            }
        ),
        _ => status_text(v).0.to_string(),
    }
}

fn status_text(v: &View) -> (&'static str, String) {
    let detail = v.message.clone();
    match v.reading.status {
        Status::NoInput => (
            tr("NO INPUT", "NESSUN INGRESSO"),
            detail.unwrap_or_else(|| tr("Select an input", "Scegli un ingresso").into()),
        ),
        Status::Silence => (
            tr("PLAY A STRING", "PIZZICA UNA CORDA"),
            detail.unwrap_or_else(|| tr("Listening…", "In ascolto…").into()),
        ),
        Status::Unstable => (
            tr("UNSTABLE SIGNAL", "SEGNALE INSTABILE"),
            detail.unwrap_or_else(|| {
                tr(
                    "Let the string ring, mute the others",
                    "Lascia suonare la corda, smorza le altre",
                )
                .into()
            }),
        ),
        Status::Pitched => ("", detail.unwrap_or_default()),
    }
}

fn rgb(n: u32) -> (f64, f64, f64) {
    let c = |s: u32| f64::from((n >> s) & 0xff) / 255.;
    (c(16), c(8), c(0))
}
fn ink(c: &Context, n: u32, a: f64) {
    let (r, g, b) = rgb(n);
    c.set_source_rgba(r, g, b, a);
}
fn mix(a: u32, b: u32, t: f64) -> u32 {
    let (ar, ag, ab) = rgb(a);
    let (br, bg, bb) = rgb(b);
    let m = |x: f64, y: f64| ((x + (y - x) * t) * 255.0).round() as u32;
    (m(ar, br) << 16) | (m(ag, bg) << 8) | m(ab, bb)
}
fn rounded(c: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    c.new_sub_path();
    c.arc(x + w - r, y + r, r, -PI / 2., 0.);
    c.arc(x + w - r, y + h - r, r, 0., PI / 2.);
    c.arc(x + r, y + h - r, r, PI / 2., PI);
    c.arc(x + r, y + r, r, PI, 1.5 * PI);
    c.close_path();
}
fn font(c: &Context, size: f64, bold: bool, mono: bool) {
    c.select_font_face(
        if mono { "monospace" } else { "sans-serif" },
        FontSlant::Normal,
        if bold {
            FontWeight::Bold
        } else {
            FontWeight::Normal
        },
    );
    c.set_font_size(size);
}
fn width(c: &Context, s: &str) -> f64 {
    c.text_extents(s).map(|e| e.x_advance()).unwrap_or(0.0)
}
fn text(c: &Context, x: f64, y: f64, s: &str) {
    c.move_to(x, y);
    let _ = c.show_text(s);
}
fn centred(c: &Context, x: f64, y: f64, s: &str) {
    text(c, x - width(c, s) / 2.0, y, s);
}

/// Colour of a lit segment at `cents`.
fn segment_colour(cents: f64, locked: bool) -> u32 {
    let a = cents.abs();
    if a < 2.6 {
        if locked { GREEN } else { CYAN }
    } else if a <= 25.0 {
        AMBER
    } else {
        RED
    }
}

/// Paint the whole display. `pos` is the animated indicator (cents, ±50),
/// `alpha` its visibility.
pub fn paint(c: &Context, w: f64, h: f64, v: &View, pos: f64, alpha: f64) {
    paint_static(c, w, h, v);
    paint_dynamic(c, w, h, v, pos, alpha);
}

/// Render the static layer once into an image at the display's scale.
fn static_layer(w: i32, h: i32, scale: i32, v: &View) -> Option<gtk4::cairo::ImageSurface> {
    let surf = gtk4::cairo::ImageSurface::create(gtk4::cairo::Format::ARgb32, w * scale, h * scale)
        .ok()?;
    surf.set_device_scale(f64::from(scale), f64::from(scale));
    let c = Context::new(&surf).ok()?;
    paint_static(&c, f64::from(w), f64::from(h), v);
    drop(c);
    surf.flush();
    Some(surf)
}

struct Geometry {
    unit: f64,
    cx: f64,
    cy: f64,
    radius: f64,
    top: f64,
}

fn geometry(w: f64, h: f64) -> Geometry {
    let radius = (w * 0.40).min(h * 0.62);
    let top = h * 0.07;
    Geometry {
        unit: h.min(w * 0.62),
        cx: w / 2.,
        cy: top + radius,
        radius,
        top,
    }
}

fn angle(cents: f64) -> f64 {
    cents / 50.0 * SPAN - PI / 2.
}

/// Segment `i` (−10…10, every 5 cents) in `colour`.
fn segment(c: &Context, g: &Geometry, i: i32, colour: u32) {
    let a = angle(f64::from(i) * 5.0);
    let (radius, cx, cy) = (g.radius, g.cx, g.cy);
    let (r0, r1) = if i == 0 {
        (radius * 0.78, radius * 1.0)
    } else if i % 5 == 0 {
        (radius * 0.83, radius * 0.98)
    } else {
        (radius * 0.86, radius * 0.96)
    };
    let half = if i == 0 { 0.030 } else { 0.019 };
    c.move_to(cx + r0 * (a - half).cos(), cy + r0 * (a - half).sin());
    c.line_to(
        cx + r1 * (a - half * 0.9).cos(),
        cy + r1 * (a - half * 0.9).sin(),
    );
    c.line_to(
        cx + r1 * (a + half * 0.9).cos(),
        cy + r1 * (a + half * 0.9).sin(),
    );
    c.line_to(cx + r0 * (a + half).cos(), cy + r0 * (a + half).sin());
    c.close_path();
    ink(c, colour, 1.);
    let _ = c.fill();
}

/// Face, unlit segments and scale: everything that does not move.
pub fn paint_static(c: &Context, w: f64, h: f64, v: &View) {
    let active = !v.bypass;
    let g = geometry(w, h);
    let grad = LinearGradient::new(0., 0., 0., h);
    grad.add_color_stop_rgb(0., 0.031, 0.055, 0.063);
    grad.add_color_stop_rgb(1., 0.067, 0.13, 0.14);
    rounded(c, 1., 1., w - 2., h - 2., 14.);
    let _ = c.set_source(&grad);
    let _ = c.fill_preserve();
    ink(c, 0x486464, 1.);
    c.set_line_width(2.);
    let _ = c.stroke();
    for i in -10..=10 {
        segment(c, &g, i, if i == 0 { 0x24393b } else { 0x1a2729 });
    }
    let dim = if active { 1. } else { 0.4 };
    font(c, (g.unit * 0.042).max(10.), true, true);
    for (cents, label) in [(-50., "−50"), (-25., "−25"), (25., "+25"), (50., "+50")] {
        let a = angle(cents);
        let rr = g.radius * 0.72;
        ink(c, DIM, dim);
        centred(
            c,
            g.cx + rr * a.cos(),
            g.cy + rr * a.sin() + g.unit * 0.015,
            label,
        );
    }
    font(c, (g.unit * 0.06).max(12.), true, false);
    ink(c, DIM, dim);
    for (cents, s) in [(-58., "b"), (58., "#")] {
        let a = angle(cents);
        centred(
            c,
            g.cx + g.radius * 0.9 * a.cos(),
            g.cy + g.radius * 0.9 * a.sin() + g.unit * 0.06,
            s,
        );
    }
    // Input level trough, bottom left.
    let (bx, by, bw, bh) = (18., h - 18., (w * 0.14).max(60.), 5.);
    ink(c, 0x1a2729, 1.);
    rounded(c, bx, by, bw, bh, 2.);
    let _ = c.fill();
    font(c, 10., true, false);
    ink(c, DIM, 1.);
    text(c, bx, by - 4., "IN");
}

/// Everything that changes with the reading, over the static layer.
pub fn paint_dynamic(c: &Context, w: f64, h: f64, v: &View, pos: f64, alpha: f64) {
    let r = &v.reading;
    let active = !v.bypass;
    let geo = geometry(w, h);
    let (unit, cx, radius, top) = (geo.unit, geo.cx, geo.radius, geo.top);
    let locked = r.locked && active;
    // Header line: target string / mode on the left, frequency on the right.
    font(c, (unit * 0.052).max(11.), true, false);
    ink(c, 0xaabdc1, if active { 1. } else { 0.5 });
    let left = if v.preset.is_chromatic() {
        tr("CHROMATIC", "CROMATICO").to_string()
    } else {
        match (r.string, r.note) {
            (Some(s), Some(n)) => format!(
                "{} {} · {}{}",
                tr("STRING", "CORDA"),
                music::string_number(v.instrument, s),
                n.label(),
                if v.pinned.is_some() {
                    format!("  ·  {}", tr("PINNED", "FISSATA"))
                } else {
                    String::new()
                }
            ),
            _ => format!("{} · AUTO", v.preset.label().to_uppercase()),
        }
    };
    text(c, 18., top + unit * 0.03, &left);
    if let (Some(hz), true) = (r.hz, active) {
        font(c, (unit * 0.052).max(11.), true, true);
        let s = format!("{} Hz", num(hz, 2));
        text(c, w - 18. - width(c, &s), top + unit * 0.03, &s);
    }

    // Lit segments over the static ones, with a soft halo.
    let marker = alpha * if active { 1. } else { 0. };
    if marker > 0.0 {
        for i in -10..=10 {
            let cents = f64::from(i) * 5.0;
            let glow = (1.0 - (cents - pos).abs() / 6.0).clamp(0., 1.) * marker;
            if glow <= 0.001 {
                continue;
            }
            let base = if i == 0 { 0x24393b } else { 0x1a2729 };
            let lit = segment_colour(cents, locked);
            segment(c, &geo, i, mix(base, lit, glow));
            if glow > 0.3 {
                let a = angle(cents);
                ink(c, lit, 0.18 * glow);
                c.set_line_width(radius * 0.03);
                c.arc(cx, geo.cy, radius * 0.9, a - 0.03, a + 0.03);
                let _ = c.stroke();
            }
        }
    }
    // Centre mark above the arc.
    ink(c, if locked { GREEN } else { 0x8fa7aa }, 1.);
    c.move_to(cx, top);
    c.line_to(cx - radius * 0.035, top - radius * 0.06);
    c.line_to(cx + radius * 0.035, top - radius * 0.06);
    c.close_path();
    let _ = c.fill();

    // Indicator: a bright pointer riding just inside the arc.
    if marker > 0.0 {
        let a = angle(pos);
        let cy = geo.cy;
        let colour = segment_colour(pos, locked);
        let (ri, ro) = (radius * 0.60, radius * 0.76);
        ink(c, colour, marker);
        c.set_line_width((radius * 0.022).max(2.));
        c.set_line_cap(gtk4::cairo::LineCap::Round);
        c.move_to(cx + ri * a.cos(), cy + ri * a.sin());
        c.line_to(cx + ro * a.cos(), cy + ro * a.sin());
        let _ = c.stroke();
    }

    // The note, very large.
    let note_size = (h * 0.36).min(w * 0.26);
    let base_y = h * 0.69;
    if v.bypass {
        font(c, note_size * 0.42, true, false);
        ink(c, 0xaabdc1, 0.75);
        centred(c, cx, base_y - note_size * 0.18, "BYPASS");
        font(c, (unit * 0.05).max(11.), false, false);
        ink(c, DIM, 1.);
        centred(
            c,
            cx,
            base_y + note_size * 0.18,
            tr(
                "Press the footswitch to tune in silence",
                "Premi il pedale per accordare in silenzio",
            ),
        );
        return;
    }
    let shown = r.note;
    let held = r.held || r.status != Status::Pitched;
    let note_colour = if locked {
        GREEN
    } else if held {
        DIM
    } else {
        TEXT
    };
    let mut note_left = cx;
    let mut note_right = cx;
    if let Some(n) = shown {
        font(c, note_size, true, false);
        let lw = width(c, n.letter());
        font(c, note_size * 0.42, true, false);
        let sw = if n.sharp() { width(c, "#") } else { 0. };
        let ow = width(c, &n.octave().to_string());
        let total = lw + sw.max(ow) + note_size * 0.04;
        note_left = cx - total / 2.;
        note_right = cx + total / 2.;
        if locked {
            ink(c, GREEN, 0.10);
            c.arc(cx, base_y - note_size * 0.36, note_size * 0.62, 0., 2. * PI);
            let _ = c.fill();
        }
        ink(c, note_colour, 1.);
        font(c, note_size, true, false);
        text(c, note_left, base_y, n.letter());
        font(c, note_size * 0.42, true, false);
        let x = note_left + lw + note_size * 0.04;
        if n.sharp() {
            text(c, x, base_y - note_size * 0.40, "#");
        }
        text(c, x, base_y, &n.octave().to_string());
    } else {
        let (big, small) = status_text(v);
        font(c, (note_size * 0.30).max(16.), true, false);
        ink(c, 0xaabdc1, 0.9);
        centred(c, cx, base_y - note_size * 0.25, big);
        font(c, (unit * 0.05).max(11.), false, false);
        ink(c, DIM, 1.);
        centred(c, cx, base_y + note_size * 0.05, &small);
    }

    // Direction arrows either side of the note: ▶ flat (tune up), ◀ sharp.
    let cents = if held { None } else { r.cents };
    let arrow = |dir: f64, x: f64, on: bool, colour: u32| {
        let s = note_size * 0.16;
        let y = base_y - note_size * 0.36;
        c.move_to(x - dir * s, y - s);
        c.line_to(x + dir * s, y);
        c.line_to(x - dir * s, y + s);
        c.close_path();
        if on {
            ink(c, colour, 1.);
            let _ = c.fill();
        } else {
            ink(c, 0x2b3c3f, 1.);
            c.set_line_width(2.);
            let _ = c.stroke();
        }
    };
    let gap = note_size * 0.32;
    let flat = cents.is_some_and(|c| c < -r_tol(locked));
    let sharp = cents.is_some_and(|c| c > r_tol(locked));
    let colour = |c: f64| segment_colour(c, locked);
    arrow(
        1.,
        note_left.min(cx - note_size * 0.3) - gap,
        flat || locked,
        if locked {
            GREEN
        } else {
            colour(cents.unwrap_or(0.))
        },
    );
    arrow(
        -1.,
        note_right.max(cx + note_size * 0.3) + gap,
        sharp || locked,
        if locked {
            GREEN
        } else {
            colour(cents.unwrap_or(0.))
        },
    );

    // Signed cents (real value, even beyond the scale) and a colour-free word.
    if let Some(cv) = cents {
        let line = base_y + unit * 0.11;
        font(c, (unit * 0.085).max(14.), true, true);
        let sign = if cv < -0.05 {
            "−"
        } else if cv > 0.05 {
            "+"
        } else {
            "±"
        };
        let s = format!("{sign}{} ¢", num(cv.abs(), 1));
        ink(c, if locked { GREEN } else { TEXT }, 1.);
        centred(c, cx, line, &s);
        font(c, (unit * 0.05).max(11.), true, false);
        ink(c, if locked { GREEN } else { 0xaabdc1 }, 1.);
        let word = if locked {
            tr("IN TUNE", "ACCORDATO")
        } else if cv.abs() <= 3.0 {
            tr("ALMOST · HOLD STILL", "QUASI · TIENI FERMA")
        } else if cv < 0.0 {
            tr("FLAT · TUNE UP", "CALANTE · ALZA")
        } else {
            tr("SHARP · TUNE DOWN", "CRESCENTE · ABBASSA")
        };
        centred(c, cx, line + unit * 0.075, word);
    } else if shown.is_some() {
        let (big, _) = status_text(v);
        font(c, (unit * 0.05).max(11.), true, false);
        ink(c, DIM, 1.);
        centred(c, cx, base_y + unit * 0.12, big);
    }

    // Input level, bottom left: a thin bar in dBFS.
    let level = f64::from(r.level.max(1e-6));
    let db = (20. * level.log10()).clamp(-60., 0.);
    let (bx, by, bw, bh) = (18., h - 18., (w * 0.14).max(60.), 5.);
    let fillw = bw * (db + 60.) / 60.;
    if r.status != Status::NoInput && fillw > 1. {
        ink(c, if db > -3. { RED } else { CYAN }, 0.85);
        rounded(c, bx, by, fillw, bh, 2.);
        let _ = c.fill();
    }
    if let Some(src) = &v.source {
        font(c, 11., true, false);
        ink(c, DIM, 1.);
        text(c, bx + bw + 10., by + bh + 1., src);
    }
}

fn r_tol(locked: bool) -> f64 {
    if locked { 5.0 } else { 1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use falco_tuner_core::Note;

    #[test]
    fn paints_every_state_offscreen() {
        let surf =
            gtk4::cairo::ImageSurface::create(gtk4::cairo::Format::ARgb32, 640, 360).unwrap();
        let c = Context::new(&surf).unwrap();
        let mut v = View::default();
        for status in [Status::NoInput, Status::Silence, Status::Unstable] {
            v.reading.status = status;
            paint(&c, 640., 360., &v, 0., 0.);
        }
        v.reading = Reading {
            status: Status::Pitched,
            note: Some(Note::new(30)),
            string: Some(0),
            hz: Some(46.0),
            cents: Some(-120.0),
            locked: false,
            held: false,
            level: 0.1,
        };
        paint(&c, 640., 360., &v, -50., 1.);
        v.reading.locked = true;
        paint(&c, 640., 360., &v, 0., 1.);
        v.bypass = true;
        paint(&c, 640., 360., &v, 0., 1.);
        assert_eq!(describe(&v), "Bypass");
    }

    #[test]
    fn accessible_text() {
        let mut v = View::default();
        v.reading.status = Status::Pitched;
        v.reading.note = Some(Note::new(28));
        v.reading.cents = Some(-12.34);
        assert_eq!(describe(&v), "E1 − 12.3 cent");
    }
}
