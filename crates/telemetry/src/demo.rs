//! Fictional sensors for `--demo`.

use crate::reading::{Device, Kind, Reading, State};
use crate::{Collector, TelemetryError};
use model::{DataSource, MetricId, SensorOrigin};

#[derive(Debug, Default)]
pub struct DemoCollector {
    tick: u32,
}

/// Device, label, kind, lowest value, swing.
const SENSORS: [(&str, &str, Kind, f64, f64); 9] = [
    ("Demo CPU", "Total usage", Kind::Usage, 8.0, 40.0),
    (
        "Demo CPU",
        "Package temperature",
        Kind::Temperature,
        42.0,
        18.0,
    ),
    (
        "Demo CPU",
        "CPU 0 frequency",
        Kind::Frequency,
        1800.0,
        2400.0,
    ),
    ("Demo memory", "RAM used", Kind::Memory, 6e9, 2e9),
    (
        "Demo GPU",
        "Edge temperature",
        Kind::Temperature,
        38.0,
        20.0,
    ),
    ("Demo GPU", "Power", Kind::Power, 18.0, 90.0),
    ("Demo board", "CPU fan", Kind::Fan, 700.0, 600.0),
    ("Demo board", "+12V", Kind::Voltage, 11.9, 0.2),
    ("Demo board", "VRM current", Kind::Current, 4.0, 6.0),
];

impl Collector for DemoCollector {
    fn name(&self) -> &str {
        "demo"
    }

    fn poll(&mut self) -> Result<Vec<Reading>, TelemetryError> {
        self.tick = self.tick.wrapping_add(1);
        Ok(SENSORS
            .iter()
            .enumerate()
            .map(|(i, &(device, label, kind, low, swing))| {
                // Triangle wave, out of step between sensors.
                let step = (self.tick % 20 + i as u32 * 3) % 20;
                let wave = f64::from(step.min(20 - step)) / 10.0;
                Reading {
                    id: MetricId::new(format!("demo/{i}")),
                    device: Device {
                        key: device.into(),
                        title: device.into(),
                    },
                    label: label.into(),
                    kind,
                    state: State::Value(low + swing * wave),
                    origin: SensorOrigin {
                        source: DataSource::mock(),
                        chip: None,
                        label: None,
                    },
                }
            })
            .collect())
    }
}
