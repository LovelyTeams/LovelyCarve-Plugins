//! Numbers read as times: seconds, milliseconds or finer units counted from the
//! epoch of the system that wrote them.
//!
//! ```ignore
//! let visited = TimeConversion::MacAbsolute.read(row.get::<f64>(0)?);
//! ```

use crate::{descriptor::TimeConversion, Timestamp};

/// Seconds from 1601-01-01 to 1970-01-01.
const SECONDS_1601_TO_1970: i64 = 11_644_473_600;
/// Seconds from 1970-01-01 to 2001-01-01.
const SECONDS_1970_TO_2001: i64 = 978_307_200;
/// The "never" of Apple's systems: 4001-01-01.
const DISTANT_FUTURE: i64 = 64_092_211_200;
/// The range [`Timestamp`] writes: years 1 to 9999.
const EARLIEST: i64 = -62_135_596_800;
const LATEST: i64 = 253_402_300_799;

/// A number that counts time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TimeNumber {
    Integer(i64),
    Float(f64),
}

impl From<i64> for TimeNumber {
    fn from(number: i64) -> Self {
        Self::Integer(number)
    }
}

impl From<f64> for TimeNumber {
    fn from(number: f64) -> Self {
        Self::Float(number)
    }
}

impl TimeConversion {
    /// The time `number` counts to, in UTC. `None` for what stands for "never":
    /// zero, and Apple's distant future. `None` too for times outside the years 1
    /// to 9999.
    pub fn read(self, number: impl Into<TimeNumber>) -> Option<Timestamp> {
        let (seconds, nanos) = match number.into() {
            TimeNumber::Integer(0) => return None,
            TimeNumber::Integer(number) => self.integer(i128::from(number))?,
            TimeNumber::Float(number) if number.fract() == 0.0 && number.abs() < 9.0e15 => {
                return self.read(number as i64).filter(|_| number != 0.0)
            }
            TimeNumber::Float(number) => self.float(number)?,
        };
        let never = self.scale().1 == SECONDS_1970_TO_2001 && seconds == DISTANT_FUTURE;
        (!never && (EARLIEST..=LATEST).contains(&seconds))
            .then(|| Timestamp::from_unix_nanos(seconds, nanos))
    }

    /// Counts per second, and the Unix seconds of the epoch.
    fn scale(self) -> (i64, i64) {
        match self {
            Self::Unix => (1, 0),
            Self::UnixMs => (1_000, 0),
            Self::UnixUs => (1_000_000, 0),
            Self::UnixNs => (1_000_000_000, 0),
            Self::Webkit => (1_000_000, -SECONDS_1601_TO_1970),
            Self::Filetime => (10_000_000, -SECONDS_1601_TO_1970),
            Self::MacAbsolute => (1, SECONDS_1970_TO_2001),
            Self::MacAbsoluteNs => (1_000_000_000, SECONDS_1970_TO_2001),
        }
    }

    /// Unix seconds and nanoseconds of an integer.
    fn integer(self, number: i128) -> Option<(i64, u32)> {
        let (per_second, epoch) = self.scale();
        let per_second = i128::from(per_second);
        let seconds = number.div_euclid(per_second) + i128::from(epoch);
        let nanos = number.rem_euclid(per_second) * (1_000_000_000 / per_second);
        Some((i64::try_from(seconds).ok()?, u32::try_from(nanos).ok()?))
    }

    /// Unix seconds and nanoseconds of a fractional number. A 64-bit float
    /// keeps today's seconds to a fraction of a microsecond: finer digits are
    /// noise.
    fn float(self, number: f64) -> Option<(i64, u32)> {
        let (per_second, epoch) = self.scale();
        let seconds = number / per_second as f64 + epoch as f64;
        if !seconds.is_finite() || seconds.abs() > 1.0e12 {
            return None;
        }
        let micros = (seconds * 1.0e6).round() as i64;
        let nanos = micros.rem_euclid(1_000_000) * 1_000;
        Some((micros.div_euclid(1_000_000), u32::try_from(nanos).ok()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_as_times_of_their_epoch() {
        let read = |conversion: TimeConversion, number: TimeNumber| {
            conversion.read(number).map(|time| time.as_str().to_owned())
        };
        let whole = Some("2023-11-14T22:13:20Z".to_owned());
        for (conversion, number) in [
            (TimeConversion::Unix, 1_700_000_000),
            (TimeConversion::UnixMs, 1_700_000_000_000),
            (TimeConversion::UnixUs, 1_700_000_000_000_000),
            (TimeConversion::UnixNs, 1_700_000_000_000_000_000),
            (TimeConversion::Webkit, 13_344_473_600_000_000),
            (TimeConversion::Filetime, 133_444_736_000_000_000),
            (TimeConversion::MacAbsolute, 721_692_800),
            (TimeConversion::MacAbsoluteNs, 721_692_800_000_000_000),
        ] {
            assert_eq!(
                read(conversion, number.into()),
                whole,
                "{conversion:?} {number}"
            );
        }
        assert_eq!(
            read(TimeConversion::MacAbsolute, 721_692_800.25.into()),
            Some("2023-11-14T22:13:20.25Z".to_owned())
        );
        assert_eq!(
            read(
                TimeConversion::MacAbsoluteNs,
                721_692_800_123_456_789.into()
            ),
            Some("2023-11-14T22:13:20.123456789Z".to_owned())
        );
        assert_eq!(
            read(TimeConversion::MacAbsolute, (-0.5).into()),
            Some("2000-12-31T23:59:59.5Z".to_owned())
        );
        for never in [0.into(), 0.0.into(), i64::MAX.into(), f64::NAN.into()] {
            assert_eq!(read(TimeConversion::Unix, never), None, "{never:?}");
        }
        let distant_future = 63_113_904_000_i64;
        assert_eq!(
            read(TimeConversion::MacAbsolute, distant_future.into()),
            None
        );
    }
}
