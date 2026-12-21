use std::num::NonZeroU32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speed {
    Normal,
    Double,
}

#[derive(Clone, Copy, Debug)]
pub struct Clock {
    pub room_speed: NonZeroU32,
    pub speed: Speed,
}

impl Clock {
    pub fn rate(self) -> f64 {
        f64::from(self.room_speed.get())
    }
    pub fn room_scale(self) -> f64 {
        120.0 / self.rate()
    }
    pub fn speedup(self) -> f64 {
        match self.speed {
            Speed::Normal => 1.0,
            Speed::Double => 2.0,
        }
    }
}

/// One instance's alarm cells. A scheduler visiting multiple instances must
/// visit an index across all instances before moving to the next index.
#[derive(Clone, Debug)]
pub struct Alarms(pub [i32; 12]);

impl Default for Alarms {
    fn default() -> Self {
        Self([-1; 12])
    }
}

impl Alarms {
    pub fn advance(&mut self, index: usize) -> bool {
        let cell = &mut self.0[index];
        if *cell < 0 {
            return false;
        }
        *cell -= 1;
        *cell == 0
    }
}

#[test]
fn alarm_rearms_and_zero_expires_without_a_callback() {
    let mut alarms = Alarms::default();
    alarms.0[3] = 1;
    assert!(alarms.advance(3));
    assert_eq!(alarms.0[3], 0);
    alarms.0[3] = 2;
    assert!(!alarms.advance(3));
    assert!(alarms.advance(3));
    assert!(!alarms.advance(3));
    assert_eq!(alarms.0[3], -1);
}
