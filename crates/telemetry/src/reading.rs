//! One sensor as seen in one collection cycle.

use model::{MetricId, SensorOrigin, Unit};

/// What a sensor measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Temperature,
    Fan,
    Voltage,
    Current,
    Power,
    Frequency,
    Usage,
    Memory,
}

impl Kind {
    pub fn unit(self) -> Unit {
        match self {
            Kind::Temperature => Unit::Celsius,
            Kind::Fan => Unit::Rpm,
            Kind::Voltage => Unit::Volt,
            Kind::Current => Unit::Ampere,
            Kind::Power => Unit::Watt,
            Kind::Frequency => Unit::Megahertz,
            Kind::Usage => Unit::Percent,
            Kind::Memory => Unit::Bytes,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Temperature => "temperature",
            Kind::Fan => "fan",
            Kind::Voltage => "voltage",
            Kind::Current => "current",
            Kind::Power => "power",
            Kind::Frequency => "frequency",
            Kind::Usage => "usage",
            Kind::Memory => "memory",
        }
    }

    /// Whether `value`, in [`Kind::unit`], can be a real measurement.
    pub fn accepts(self, value: f64) -> bool {
        let (low, high) = match self {
            Kind::Temperature => (-100.0, 200.0),
            Kind::Fan => (0.0, 50_000.0),
            Kind::Voltage => (-100.0, 400.0),
            Kind::Current => (-1_000.0, 1_000.0),
            Kind::Power => (0.0, 10_000.0),
            Kind::Frequency => (0.0, 20_000.0),
            Kind::Usage => (0.0, 100.0),
            Kind::Memory => (0.0, 1e15),
        };
        value.is_finite() && (low..=high).contains(&value)
    }
}

/// Outcome of reading a sensor. Only [`State::Value`] carries a number, so a
/// failed sensor can never show an old one as current.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum State {
    Value(f64),
    /// Needs a second sample (rates and usage).
    Pending,
    /// Reading it needs elevated privileges.
    Restricted,
    /// The read failed or the content was not a number.
    Failed,
    /// The number is impossible for this kind of sensor.
    Invalid,
    /// The device is suspended and was not woken up to be read.
    Asleep,
}

impl State {
    /// `value` if `kind` accepts it, [`State::Invalid`] otherwise.
    pub fn checked(kind: Kind, value: f64) -> Self {
        if kind.accepts(value) {
            Self::Value(value)
        } else {
            Self::Invalid
        }
    }
}

/// The hardware (or subsystem) a sensor belongs to, for grouping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub key: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    /// Stable across restarts of the app and renumbering of `hwmonN`.
    pub id: MetricId,
    pub device: Device,
    pub label: String,
    pub kind: Kind,
    pub state: State,
    pub origin: SensorOrigin,
}
