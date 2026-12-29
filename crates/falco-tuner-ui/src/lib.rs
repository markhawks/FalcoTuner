//! Shared GTK4 view of Falco Tuner: the display, the controls around it and
//! the Falco Studio theme. Used by the standalone app and by pedal hosts.
//! Knows nothing about PipeWire or about how samples arrive: it shows a
//! [`falco_tuner_core::Reading`].
pub mod display;
pub mod i18n;
pub mod theme;
pub mod widgets;

pub use display::{DisplayTheme, TunerDisplay, View};
pub use widgets::{
    FootswitchView, InstrumentSwitch, PowerButton, StringRow, ThemeButton, compact_dropdown,
    picker_items,
};
