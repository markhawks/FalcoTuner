//! Falco Tuner, standalone app: one PipeWire capture port at a time,
//! guided (string presets) or chromatic tuning for bass and guitar.
mod app;
mod demo;
mod settings;

use falco_tuner_ui::DisplayTheme;
use falco_tuner_ui::i18n::{self, Lang, tr};
use gtk4::{self as gtk, glib, prelude::*};
use std::path::PathBuf;
use std::rc::Rc;

pub const APP_ID: &str = "io.github.markhawks.FalcoTuner";
pub const APP_NAME: &str = "FalcoTuner";
/// Pre-release name shown in About, matching the RPM release.
pub const STAGE: &str = "Alpha 2";

#[derive(Debug, PartialEq)]
pub struct Args {
    pub demo: bool,
    pub list: bool,
    pub size: (i32, i32),
    pub snapshot: Option<PathBuf>,
    pub lang: Option<Lang>,
    pub theme: Option<DisplayTheme>,
    pub off: bool,
}

fn usage() -> &'static str {
    tr(
        "\
Usage: falcotuner [--lang en|it] [--size WIDTHxHEIGHT]
       falcotuner --demo
       falcotuner --list

  (no option)  tune from a PipeWire input (one channel of a device)
  --demo       SIMULATED plucked strings, no PipeWire access
  --list       print the PipeWire input ports and quit
  --lang       interface language for this session (default: follows FalcoMixer)
  --size       initial window size, for example 1366x768
  --theme      display colour: studio, orange, red, yellow
  --off        start with the tuner off
  --snapshot   development: save the window as PNG and quit",
        "\
Uso: falcotuner [--lang en|it] [--size LARGHEZZAxALTEZZA]
     falcotuner --demo
     falcotuner --list

  (nessuna)    accorda da un ingresso PipeWire (un canale di un dispositivo)
  --demo       corde pizzicate SIMULATE, nessun accesso a PipeWire
  --list       mostra le porte d'ingresso PipeWire ed esce
  --lang       lingua dell'interfaccia per questa sessione (predefinita: come FalcoMixer)
  --size       dimensione iniziale della finestra, ad esempio 1366x768
  --theme      colore del display: studio, orange, red, yellow
  --off        avvia con l'accordatore spento
  --snapshot   sviluppo: salva la finestra in PNG ed esce",
    )
}

fn parse(mut it: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut a = Args {
        demo: false,
        list: false,
        size: (980, 600),
        snapshot: None,
        lang: None,
        theme: None,
        off: false,
    };
    let need = |what: &str| format!("{what} {}", tr("needs a value", "richiede un valore"));
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--demo" => a.demo = true,
            "--off" => a.off = true,
            "--theme" => {
                let v = it.next().ok_or(need("--theme"))?;
                a.theme = Some(DisplayTheme::from_key(&v).ok_or(tr(
                    "--theme: use studio, orange, red or yellow",
                    "--theme: usare studio, orange, red o yellow",
                ))?);
            }
            "--list" => a.list = true,
            "--snapshot" => a.snapshot = Some(it.next().ok_or(need("--snapshot"))?.into()),
            "--lang" => {
                a.lang = Some(
                    Lang::parse(&it.next().ok_or(need("--lang"))?)
                        .ok_or(tr("--lang: use en or it", "--lang: usare en o it"))?,
                )
            }
            "--size" => {
                let v = it.next().ok_or(need("--size"))?;
                let n = |s: &str| s.parse::<i32>().ok().filter(|n| (320..=8000).contains(n));
                a.size = v
                    .split_once('x')
                    .and_then(|(w, h)| Some((n(w)?, n(h)?)))
                    .ok_or(tr(
                        "--size: expected WIDTHxHEIGHT between 320 and 8000",
                        "--size: atteso LARGHEZZAxALTEZZA fra 320 e 8000",
                    ))?;
            }
            "-h" | "--help" => return Err(String::new()),
            other => {
                return Err(format!(
                    "{}: {other}",
                    tr("unknown argument", "argomento sconosciuto")
                ));
            }
        }
    }
    if a.demo && a.list {
        return Err(tr(
            "--list reads PipeWire, not --demo",
            "--list legge PipeWire, non con --demo",
        )
        .into());
    }
    Ok(a)
}

/// `--list`: wait briefly for the registry and print the input ports.
fn list() -> glib::ExitCode {
    let h = falco_pw_input::spawn(app::pw_options());
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(1500);
    let mut ports = vec![];
    while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
        match h.events.recv_timeout(left) {
            Ok(falco_pw_input::Event::Ports(p)) => ports = p,
            Ok(falco_pw_input::Event::Fatal(e)) => {
                eprintln!("PipeWire: {e}");
                return glib::ExitCode::FAILURE;
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    let saved = settings::Settings::load(&settings::Settings::path());
    for p in &ports {
        let alias = saved
            .ports
            .get(&p.key())
            .and_then(|x| x.alias.clone())
            .map(|a| format!(" \"{a}\""))
            .unwrap_or_default();
        println!(
            "{:<5} {}{}  [{}]",
            p.position,
            app::port_label(p, None),
            alias,
            p.key()
        );
    }
    if ports.is_empty() {
        println!("{}", tr("No input ports.", "Nessuna porta d'ingresso."));
    }
    glib::ExitCode::SUCCESS
}

fn main() -> glib::ExitCode {
    i18n::set(i18n::from_config());
    let args = match parse(std::env::args().skip(1)) {
        Ok(a) => Rc::new(a),
        Err(e) if e.is_empty() => {
            println!("{}", usage());
            return glib::ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("falcotuner: {e}\n\n{}", usage());
            return glib::ExitCode::from(2);
        }
    };
    if let Some(l) = args.lang {
        i18n::set(l);
    }
    if args.list {
        return list();
    }
    let app = gtk::Application::builder()
        .application_id(if args.demo {
            "io.github.markhawks.FalcoTuner.Demo"
        } else {
            APP_ID
        })
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(move |app| {
        gtk::Window::set_default_icon_name(APP_ID);
        app::build(app, &args);
    });
    app.run_with_args(&["falcotuner"])
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(s: &str) -> Result<Args, String> {
        parse(s.split_whitespace().map(String::from))
    }
    #[test]
    fn arguments() {
        let a = p("").unwrap();
        assert!(!a.demo && !a.list);
        assert_eq!(p("--demo --size 1366x768").unwrap().size, (1366, 768));
        assert!(p("--demo --list").is_err());
        assert!(p("--size 10x10").is_err());
        assert_eq!(p("--lang it").unwrap().lang, Some(Lang::It));
        assert!(p("--lang fr").is_err());
        assert_eq!(p("--help").unwrap_err(), "");
        assert!(p("--bogus").is_err());
        assert_eq!(
            p("--demo --theme red").unwrap().theme,
            Some(DisplayTheme::Red)
        );
        assert!(p("--theme blue").is_err());
        assert!(p("--off").unwrap().off);
    }
}
