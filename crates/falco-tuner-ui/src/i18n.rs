//! Interface language, English by default, Italian available, as in the
//! rest of the suite. The choice is `~/.config/falcotuner/language`
//! (`mixer`, `en` or `it`); with `mixer` (default) Falco Tuner follows the
//! language FalcoMixer saved in `~/.config/falcomixer/language`, read only.
use gtk4::{glib, prelude::*};
use std::cell::{Cell, RefCell};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    It,
}

impl Lang {
    pub fn parse(s: &str) -> Option<Lang> {
        match s.trim() {
            "en" => Some(Lang::En),
            "it" => Some(Lang::It),
            _ => None,
        }
    }
}

/// Own choice first, then Mixer's (`it` only), then English.
pub fn resolve(own: Option<&str>, mixer: Option<&str>) -> Lang {
    match own.map(str::trim) {
        Some("en") => Lang::En,
        Some("it") => Lang::It,
        _ if mixer.map(str::trim) == Some("it") => Lang::It,
        _ => Lang::En,
    }
}

/// The language from the user's configuration files.
pub fn from_config() -> Lang {
    let dir = glib::user_config_dir();
    let read = |p: &Path| std::fs::read_to_string(p).ok();
    resolve(
        read(&dir.join("falcotuner/language")).as_deref(),
        read(&dir.join("falcomixer/language")).as_deref(),
    )
}

type Hook = Box<dyn Fn() -> bool>;
thread_local! {
    static LANG: Cell<Lang> = const { Cell::new(Lang::En) };
    static HOOKS: RefCell<Vec<Hook>> = const { RefCell::new(Vec::new()) };
}

pub fn lang() -> Lang {
    LANG.get()
}

/// English first: the reference wording.
pub fn tr<'a>(en: &'a str, it: &'a str) -> &'a str {
    match lang() {
        Lang::En => en,
        Lang::It => it,
    }
}

/// Decimal number with the separator of the current language.
pub fn num(value: f64, decimals: usize) -> String {
    let s = format!("{value:.decimals$}");
    match lang() {
        Lang::En => s,
        Lang::It => s.replace('.', ","),
    }
}

pub fn set(l: Lang) {
    if LANG.replace(l) == l {
        return;
    }
    let mut hooks = HOOKS.take();
    hooks.retain(|f| f());
    HOOKS.with_borrow_mut(|h| hooks.append(h));
    HOOKS.set(hooks);
}

/// Run `apply` now and after each language change, while `obj` lives.
pub fn bind<O: IsA<glib::Object>>(obj: &O, apply: impl Fn(&O) + 'static) {
    apply(obj);
    let weak = obj.downgrade();
    HOOKS.with_borrow_mut(|h| {
        h.push(Box::new(move || {
            weak.upgrade().map(|o| apply(&o)).is_some()
        }))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolution() {
        assert_eq!(resolve(None, None), Lang::En);
        assert_eq!(resolve(None, Some("it\n")), Lang::It);
        assert_eq!(resolve(Some("mixer"), Some("it")), Lang::It);
        assert_eq!(resolve(Some("en"), Some("it")), Lang::En);
        assert_eq!(resolve(Some("it"), None), Lang::It);
        assert_eq!(resolve(Some("fr"), Some("en")), Lang::En);
    }
}
