pub use oakentower_model::{CLEANSE_ORDER, StatusKind};

/// Return the status cleanse priority order (`burn -> poison -> bleed -> shock`).
pub const fn cleanse_order() -> &'static [StatusKind; 4] {
    &CLEANSE_ORDER
}
