//! Fixture trees for the collectors.

use crate::reading::{Kind, Reading, State};
use crate::root::SysRoot;
use crate::{Collector, SystemCollector};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("telemetry-{}-{n}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn write(&self, path: &str, content: &str) -> &Self {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
        self
    }

    fn remove(&self, path: &str) {
        let path = self.0.join(path);
        if path.is_symlink() || path.is_file() {
            fs::remove_file(path).unwrap();
        } else {
            fs::remove_dir_all(path).unwrap();
        }
    }

    fn link(&self, path: &str, target: &str) -> &Self {
        let (path, target) = (self.0.join(path), self.0.join(target));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::create_dir_all(&target).unwrap();
        symlink(target, path).unwrap();
        self
    }

    /// Chip `hwmon{n}` of the PCI device `address`.
    fn chip(&self, n: u32, name: &str, address: &str) -> String {
        let device = format!("sys/devices/pci/{address}");
        let dir = format!("{device}/hwmon/hwmon{n}");
        self.write(&format!("{dir}/name"), name)
            .link(&format!("{dir}/device"), &device)
            .link(&format!("sys/class/hwmon/hwmon{n}"), &dir);
        dir
    }

    fn root(&self) -> SysRoot {
        SysRoot::new(&self.0)
    }

    fn poll(&self) -> Vec<Reading> {
        SystemCollector::new(self.root()).poll().unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn find<'a>(readings: &'a [Reading], suffix: &str) -> &'a Reading {
    readings
        .iter()
        .find(|r| r.id.as_str().ends_with(suffix))
        .unwrap_or_else(|| panic!("no {suffix} in {readings:?}"))
}

#[test]
fn hwmon_reads_every_kind_with_gaps_and_missing_labels() {
    let f = Fixture::new();
    let dir = f.chip(0, "board", "0000:00:01.0");
    for (file, content) in [
        ("temp1_input", "45500"),
        ("temp1_label", "Package"),
        ("temp7_input", "-5000"),
        ("fan2_input", "1200"),
        ("in0_input", "1100"),
        ("curr1_input", "2500"),
        ("power1_average", "15500000"),
        ("freq1_input", "2400000000"),
        ("temp1_max", "90000"),
        ("pwm1", "128"),
    ] {
        f.write(&format!("{dir}/{file}"), content);
    }
    let readings = f.poll();
    let got: Vec<_> = readings
        .iter()
        .map(|r| (r.label.as_str(), r.kind, r.state))
        .collect();
    use Kind::*;
    use State::Value;
    assert_eq!(
        got,
        [
            ("Package", Temperature, Value(45.5)),
            ("Temperature 7", Temperature, Value(-5.0)),
            ("Fan 2", Fan, Value(1200.0)),
            ("Voltage 0", Voltage, Value(1.1)),
            ("Current 1", Current, Value(2.5)),
            ("Power 1", Power, Value(15.5)),
            ("Frequency 1", Frequency, Value(2400.0)),
        ]
    );
    let origin = &readings[0].origin;
    assert_eq!(
        origin.source.locator.as_deref(),
        Some("/sys/class/hwmon/hwmon0/temp1_input")
    );
    assert_eq!(readings[0].device.title, "board · 0000:00:01.0");
}

#[test]
fn power_input_wins_over_the_average() {
    let f = Fixture::new();
    let dir = f.chip(0, "board", "0000:00:01.0");
    f.write(&format!("{dir}/power1_average"), "1000000")
        .write(&format!("{dir}/power1_input"), "2000000");
    assert_eq!(f.poll().len(), 1);
    assert_eq!(f.poll()[0].state, State::Value(2.0));
}

#[test]
fn identity_survives_renumbering_and_tells_equal_chips_apart() {
    let ids = |first: u32, second: u32| {
        let f = Fixture::new();
        for (n, address, temp) in [
            (first, "0000:01:00.0", "1000"),
            (second, "0000:02:00.0", "2000"),
        ] {
            let dir = f.chip(n, "nvme", address);
            f.write(&format!("{dir}/temp1_input"), temp);
        }
        let mut readings: Vec<_> = f
            .poll()
            .into_iter()
            .map(|r| (r.id, r.state))
            .map(|(i, s)| (i.0, format!("{s:?}")))
            .collect();
        readings.sort();
        readings
    };
    let before = ids(0, 1);
    assert_eq!(before, ids(5, 2));
    assert_ne!(before[0].0, before[1].0);
}

#[test]
fn a_bad_sensor_does_not_affect_the_others() {
    let f = Fixture::new();
    let dir = f.chip(0, "board", "0000:00:01.0");
    f.write(&format!("{dir}/temp1_input"), "65261850")
        .write(&format!("{dir}/temp2_input"), "nan")
        .write(&format!("{dir}/temp3_input"), "40000")
        .write(&format!("{dir}/temp3_fault"), "1")
        .write(&format!("{dir}/temp4_input"), "40000")
        // Reading a directory fails like a broken sensor does.
        .write(&format!("{dir}/temp5_input/x"), "")
        .write(&format!("{dir}/temp6_input"), "41000");
    let root = f.root().deny("sys/class/hwmon/hwmon0/temp6_input");
    let readings = SystemCollector::new(root).poll().unwrap();
    let states: Vec<State> = readings.iter().map(|r| r.state).collect();
    assert_eq!(
        states,
        [
            State::Invalid,
            State::Failed,
            State::Failed,
            State::Value(40.0),
            State::Failed,
            State::Restricted,
        ]
    );
}

#[test]
fn an_empty_system_has_no_sensors_and_a_missing_one_is_an_error() {
    let f = Fixture::new();
    assert!(SystemCollector::new(f.root()).poll().is_err());
    f.write("sys/x", "");
    assert!(f.poll().is_empty());
}
