//! Falco Studio look: FalcoMixer's Studio Dark stylesheet and falcon,
//! copied unchanged in `assets/falcomixer/` (see its README), plus the
//! Tuner's own rules. Also the title bar shared by app and pedal host.
use crate::i18n::{self, tr};
use gtk4::{self as gtk, gdk, glib, prelude::*};

const MIXER_CSS: &str = include_str!("../assets/falcomixer/style.css");
const FALCON: &[u8] = include_bytes!("../assets/falcomixer/falcon.svg");

const CSS: &str = r#"
.tuner-body {background:linear-gradient(#262a2f,#15171a);padding:14px 16px 10px 16px;}
.tuner-display {border-radius:14px;box-shadow:0 4px 12px #000a;}
.instrument-switch {min-width:56px;padding:6px 4px;border-radius:10px;border:2px solid #090909;
  background:linear-gradient(90deg,#1b1e22,#2e3237 40%,#1b1e22);box-shadow:inset 0 1px 2px #ffffff30,0 4px 8px #0009;}
.instrument-switch:hover {background:linear-gradient(90deg,#24282d,#3a3f45 40%,#24282d);}
.strings .string-key {min-width:66px;min-height:52px;padding:2px 8px;}
.strings .string-number {font-size:12px;color:#aabdc1;}
.strings .string-note {font-size:19px;}
.strings .string-key.current {border-color:#16e7dd;color:#7ffbe8;box-shadow:inset 0 0 6px #16e7dd,0 3px 5px #0009;}
.strings .string-key.intune {border-color:#47ff76;color:#9dffb6;box-shadow:inset 0 0 8px #47ff76,0 3px 5px #0009;}
.strings .string-key.current .string-number, .strings .string-key.intune .string-number {color:inherit;}
.chromatic-hint {color:#aabdc1;font-size:14px;padding:14px;}
.statusline {font-size:13px;color:#aabdc1;padding:3px 16px 6px 16px;background:#111316;border-top:1px solid #000;}
.statusline .warn {color:#ffca42;}
.top .legend {font:bold 11px sans-serif;letter-spacing:1px;color:#aabdc1;}
.top windowcontrols button {min-width:26px;min-height:26px;padding:2px;border-radius:13px;background:#24282d;border:1px solid #4a5056;color:#e8ecee;}
.top windowcontrols button:hover {background:#424850;}
.top windowcontrols button.close:hover {background:#7a2a2c;border-color:#ff8569;}
.power, .theme-button > button {min-width:56px;padding:6px 4px;border-radius:10px;border:2px solid #090909;
  background:linear-gradient(90deg,#1b1e22,#30353a 40%,#1b1e22);color:#8a979b;}
.power:hover, .theme-button > button:hover {background:linear-gradient(90deg,#24282d,#3a3f45 40%,#24282d);}
.power-label {font:bold 13px sans-serif;letter-spacing:1px;}
.power.on .power-label {color:#e8f4f5;}
.power-led {min-width:10px;min-height:10px;border-radius:5px;background:#3a1514;border:1px solid #090909;}
.power.on .power-led {background:#47ff76;box-shadow:0 0 8px #47ff76;}
.theme-choice {padding:4px 10px;}
.theme-button.compact > button {min-width:34px;padding:4px;}
.top .stacked-legend {font:bold 9px sans-serif;margin-left:3px;}
.top dropdown button {min-height:26px;padding-top:1px;padding-bottom:1px;}
.pedal-body {background:linear-gradient(#3a4047,#1c2024 60%,#121417);border:2px solid #08090a;border-radius:18px;
  padding:14px;box-shadow:inset 0 1px #ffffff26,0 8px 16px #000c;}
.pedal-name {font:800 15px sans-serif;letter-spacing:3px;color:#d9e2e6;}
.footswitch {min-width:92px;min-height:92px;padding:0;border-radius:46px;border:3px solid #0b0c0d;
  background:radial-gradient(circle at 42% 35%,#ffffff,#c4cbd2 30%,#7b848c 62%,#3a4046 85%,#1d2124);
  box-shadow:0 6px 10px #000b,inset 0 2px 3px #fff9,inset 0 -4px 6px #0007;}
.footswitch:hover {border-color:#ffdc76;}
.footswitch:active {box-shadow:0 2px 3px #000b,inset 0 3px 8px #000a;}
.pedal-led {min-width:18px;min-height:18px;border-radius:9px;background:#3d1512;
  box-shadow:inset 0 1px 3px #000,0 1px #ffffff20;}
.pedal-led.on {background:radial-gradient(circle at 40% 35%,#ffd3c9,#ff3b2f 55%,#a5160e);box-shadow:0 0 12px #ff3b2f,0 0 3px #ff8a7a;}
.pedal-state {font:bold 17px sans-serif;letter-spacing:2px;color:#aabdc1;}
.pedal-state.on {color:#ff9d8f;}
.host-panel {background:#191c20;border:1px solid #08090a;border-radius:10px;padding:10px;}
.host-title {font:bold 12px sans-serif;letter-spacing:1px;color:#aabdc1;}
.host-meter-label {font:12px monospace;color:#d4dde2;}
.host-note {font-size:12px;color:#8fa1a6;}
.host-panel button, .host-panel dropdown button {background:#16191d;color:#eee;border:1px solid #737981;border-radius:6px;padding:3px 10px;box-shadow:none;}
.host-panel button:hover {background:#424850;}
.host-panel togglebutton:checked, .host-panel button:checked {background:linear-gradient(#312513,#503b16);color:#ffdc76;border-color:#c39c50;}
.host-panel button.mute:checked {background:#602426;color:white;border-color:#ff8569;}
.host-panel switch {background:#15171a;border:1px solid #060708;}
.host-panel switch:checked {background:#71501b;}
.host-panel switch slider {background:linear-gradient(#f4f4f4,#90949a);}
.host-panel switch:checked slider {background:linear-gradient(#ffe49b,#e0a122);}
.host-panel scale trough {background:#0b1012;border:1px solid #000;min-height:6px;}
.host-panel scale highlight {background:#16e7dd;}
.host-panel scale slider {background:linear-gradient(#f4f4f4,#90949a);border:1px solid #08090a;}
.host-panel scale value {color:#d4dde2;font-family:monospace;}
.host-panel checkbutton check {background:#15171a;border:1px solid #737981;}
.host-panel checkbutton check:checked {background:#71501b;color:#ffdc76;}
levelbar block.empty {background:#0b1012;}
levelbar block.filled, levelbar block.low {background:#16e7dd;}
levelbar block.high {background:#ffca42;}
levelbar block.full {background:#ff5a4a;}
levelbar trough {background:#0b1012;border:1px solid #000;}
"#;

pub fn install() {
    let display = gdk::Display::default().expect("no GTK display");
    for css in [MIXER_CSS, CSS] {
        let p = gtk::CssProvider::new();
        p.load_from_data(css);
        gtk::style_context_add_provider_for_display(
            &display,
            &p,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

/// Title bar like FalcoMixer's: falcon and name (opening About) and room
/// for the controls. Returns the bar to append to.
pub fn titlebar(win: &gtk::ApplicationWindow, name: &str, edition: &str, stage: &str) -> gtk::Box {
    // Outer row: content (returned to the caller) and, at the end, the
    // window buttons as GNOME is set (close, minimise, maximise). The
    // WindowHandle makes the free areas draggable; double click maximises.
    let outer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    outer.add_css_class("top");
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    bar.set_hexpand(true);
    outer.append(&bar);
    let controls = gtk::WindowControls::new(gtk::PackType::End);
    controls.set_valign(gtk::Align::Center);
    controls.add_css_class("window-controls");
    outer.append(&controls);
    let handle = gtk::WindowHandle::new();
    handle.set_child(Some(&outer));
    win.set_titlebar(Some(&handle));

    let logo = gtk::Image::new();
    if let Ok(t) = gdk::Texture::from_bytes(&glib::Bytes::from_static(FALCON)) {
        logo.set_paintable(Some(&t));
    }
    logo.set_pixel_size(40);
    logo.set_accessible_role(gtk::AccessibleRole::Presentation);
    let wordmark = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    wordmark.append(&logo);
    let title = gtk::Label::new(Some(name));
    title.add_css_class("brand");
    wordmark.append(&title);
    let about_button = gtk::MenuButton::new();
    about_button.set_child(Some(&wordmark));
    about_button.set_has_frame(false);
    about_button.set_valign(gtk::Align::Center);
    about_button.add_css_class("about");
    let n = name.to_string();
    i18n::bind(&about_button, move |w| {
        let t = format!("{} {n}", tr("About", "Informazioni su"));
        w.set_tooltip_text(Some(&t));
        w.update_property(&[gtk::accessible::Property::Label(&t)]);
    });
    let about = gtk::Popover::new();
    about.add_css_class("rename");
    about.add_css_class("master");
    let details = gtk::Box::new(gtk::Orientation::Vertical, 6);
    details.set_margin_top(10);
    details.set_margin_bottom(10);
    details.set_margin_start(14);
    details.set_margin_end(14);
    let t = gtk::Label::new(Some(name));
    t.add_css_class("brand");
    let version = gtk::Label::new(None);
    let st = stage.to_string();
    i18n::bind(&version, move |w| {
        w.set_text(&format!(
            "{} {} {st}",
            tr("Version", "Versione"),
            env!("CARGO_PKG_VERSION")
        ))
    });
    let build = gtk::Label::new(None);
    build.add_css_class("dim-label");
    i18n::bind(&build, |w| {
        w.set_text(&match option_env!("FALCOTUNER_RPM") {
            Some(r) => format!("{} {r}", tr("Package", "Pacchetto")),
            None => tr("Development build", "Build di sviluppo").to_string(),
        })
    });
    let ed = gtk::Label::new(Some(edition));
    let suite = gtk::Label::new(Some("Falco Studio · A4 = 440 Hz"));
    let license = gtk::Label::new(Some("AGPL-3.0-or-later"));
    license.add_css_class("dim-label");
    for w in [&t, &version, &build, &ed, &suite, &license] {
        details.append(w);
    }
    about.set_child(Some(&details));
    about_button.set_popover(Some(&about));
    bar.append(&about_button);
    bar
}

/// Render a window offscreen to PNG (screen capture by other programs is
/// not allowed on GNOME/Wayland). Used by `--snapshot`.
pub fn save_png(win: &gtk::ApplicationWindow, path: &std::path::Path) -> Result<(), String> {
    let (w, h) = (f64::from(win.width()), f64::from(win.height()));
    if !win.is_mapped() || w < 1. || h < 1. {
        return Err("window not drawn yet".into());
    }
    let paintable = gtk::WidgetPaintable::new(Some(win));
    let snap = gtk::Snapshot::new();
    paintable.snapshot(&snap, w, h);
    let node = snap
        .to_node()
        .ok_or_else(|| format!("empty window {w}x{h} visible={}", win.is_visible()))?;
    let renderer = win.renderer().ok_or("no renderer")?;
    let texture = renderer.render_texture(
        &node,
        Some(&gtk::graphene::Rect::new(0., 0., w as f32, h as f32)),
    );
    texture.save_to_png(path).map_err(|e| e.to_string())
}

/// After the window is shown, save a snapshot to `path` and quit `app`.
pub fn snapshot_then_quit(
    win: &gtk::ApplicationWindow,
    app: &gtk::Application,
    path: std::path::PathBuf,
    delay_ms: u64,
) {
    let (w, app) = (win.clone(), app.clone());
    let tries = std::cell::Cell::new(0);
    glib::timeout_add_local(std::time::Duration::from_millis(delay_ms), move || {
        tries.set(tries.get() + 1);
        match save_png(&w, &path) {
            Ok(()) => println!("snapshot saved: {}", path.display()),
            Err(e) if tries.get() < 20 => {
                eprintln!("snapshot not ready ({e}), retrying");
                return glib::ControlFlow::Continue;
            }
            Err(e) => eprintln!("snapshot failed: {e}"),
        }
        app.quit();
        glib::ControlFlow::Break
    });
}
