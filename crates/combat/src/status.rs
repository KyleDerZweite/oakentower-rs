use crate::timeline::tick::Clock;

/// Requested alarm intervals before runtime conversion to integer cells.
pub fn poison_or_shock_interval(clock: Clock) -> f64 {
    clock.rate() / clock.speedup()
}

pub fn burn_interval(clock: Clock, staff_periods: impl IntoIterator<Item = f64>) -> f64 {
    staff_periods.into_iter().fold(clock.rate() / 2.0, f64::min) / clock.speedup()
}
