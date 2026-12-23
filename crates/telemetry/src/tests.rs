//! Fixture trees for the collectors.

use crate::reading::{Kind, Reading, State};
use crate::root::SysRoot;
use crate::{Collector, History, SAMPLE_INTERVAL, SystemCollector};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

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

type Ranges = Vec<(i64, i64)>;

/// Two twins at once: hwmon chips of one name on one device, or thermal zones
/// of one type. `mark` is what tells them apart, if anything.
struct Pair {
    f: Fixture,
    collector: SystemCollector,
    history: History,
    seconds: u64,
    class: &'static str,
}

impl Pair {
    const HWMON: &'static str = "sys/class/hwmon/hwmon";
    const THERMAL: &'static str = "sys/class/thermal/thermal_zone";

    fn new(class: &'static str) -> Self {
        let f = Fixture::new();
        f.write("sys/x", "");
        Self {
            collector: SystemCollector::new(f.root()),
            f,
            history: History::default(),
            seconds: 0,
            class,
        }
    }

    fn add(&self, n: u32, mark: &str, millidegrees: u32) {
        let dir = format!("{}{n}", self.class);
        let value = millidegrees.to_string();
        if self.class == Self::HWMON {
            let device = "sys/devices/pci/0000:00:01.0";
            self.f
                .write(&format!("{dir}/name"), "board")
                .write(&format!("{dir}/temp1_input"), &value)
                .write(&format!("{dir}/temp1_label"), mark)
                .link(&format!("{dir}/device"), device);
        } else {
            self.f
                .write(&format!("{dir}/type"), "pch")
                .write(&format!("{dir}/temp"), &value)
                .write(&format!("{dir}/trip_point_0_type"), mark);
        }
    }

    /// Moves a sensor, inode and all, to another number or out of sight.
    fn rename(&self, from: &str, to: &str) {
        // Ends starting with '-' are parked outside `/sys/class`.
        let path = |end: &str| match end.strip_prefix('-') {
            Some(name) => self.f.0.join(name),
            None => self.f.0.join(format!("{}{end}", self.class)),
        };
        fs::rename(path(from), path(to)).unwrap();
    }

    fn swap(&self) {
        self.rename("0", "-aside");
        self.rename("1", "0");
        self.rename("-aside", "1");
    }

    fn sample(&mut self) {
        self.seconds += 1;
        let readings = self.collector.poll().unwrap();
        self.history
            .record(readings, Duration::from_secs(self.seconds));
    }

    /// Session range of every history that has a value now, and of every one
    /// that is gone. Values are whole degrees, one decade per sensor.
    fn ranges(&self) -> (Ranges, Ranges) {
        let of = |present: bool| {
            let mut ranges: Vec<_> = self
                .history
                .series()
                .iter()
                .filter(|s| s.state.is_some() == present)
                .map(|s| s.range.map(|(l, h)| (l as i64, h as i64)).unwrap())
                .collect();
            ranges.sort();
            ranges
        };
        (of(true), of(false))
    }
}

#[test]
fn distinguishable_twins_keep_their_own_history() {
    for class in [Pair::HWMON, Pair::THERMAL] {
        let mut pair = Pair::new(class);
        pair.add(0, "critical", 10_000);
        pair.add(1, "passive", 20_000);
        pair.sample();
        pair.swap();
        pair.sample();
        assert_eq!(pair.ranges(), (vec![(10, 10), (20, 20)], vec![]), "{class}");
        // The first leaves; the second must not take its place.
        pair.rename("1", "-aside");
        pair.sample();
        assert_eq!(pair.ranges(), (vec![(20, 20)], vec![(10, 10)]), "{class}");
        pair.rename("-aside", "7");
        pair.sample();
        assert_eq!(pair.ranges(), (vec![(10, 10), (20, 20)], vec![]), "{class}");
    }
}

#[test]
fn identical_twins_never_inherit_a_history() {
    for class in [Pair::HWMON, Pair::THERMAL] {
        let mut pair = Pair::new(class);
        pair.add(0, "same", 10_000);
        pair.add(1, "same", 20_000);
        pair.sample();
        pair.swap();
        pair.sample();
        assert_eq!(pair.ranges(), (vec![(10, 10), (20, 20)], vec![]), "{class}");
        // Gone, but still allocated, so the newcomer gets another inode.
        pair.rename("1", "-gone");
        pair.sample();
        assert_eq!(pair.ranges(), (vec![(20, 20)], vec![(10, 10)]), "{class}");
        pair.add(1, "same", 30_000);
        pair.sample();
        assert_eq!(
            pair.ranges(),
            (vec![(20, 20), (30, 30)], vec![(10, 10)]),
            "{class}"
        );
    }
}

#[test]
fn a_survivor_does_not_take_over_what_was_recorded_before_its_twin() {
    for class in [Pair::HWMON, Pair::THERMAL] {
        let mut pair = Pair::new(class);
        pair.add(0, "same", 10_000);
        pair.sample();
        pair.add(1, "same", 20_000);
        pair.sample();
        pair.rename("0", "-gone");
        pair.sample();
        let (present, gone) = pair.ranges();
        assert_eq!(present, [(20, 20)], "{class}");
        assert_eq!(gone, [(10, 10), (10, 10)], "{class}");
    }
}

/// Makes reading `file` fail, as a broken attribute does; `None` mends it.
fn set_attribute(f: &Fixture, file: &str, content: Option<&str>) {
    let path = f.0.join(file);
    if path.is_dir() {
        fs::remove_dir_all(&path).unwrap();
    }
    match content {
        Some(content) => {
            f.write(file, content);
        }
        None => {
            let _ = fs::remove_file(&path);
            fs::create_dir_all(path).unwrap();
        }
    }
}

fn ids(readings: &[Reading]) -> Vec<String> {
    readings.iter().map(|r| r.id.0.clone()).collect()
}

#[test]
fn a_chip_keeps_its_ids_when_channels_and_reads_come_and_go() {
    let f = Fixture::new();
    let dir = f.chip(0, "coretemp", "0000:00:01.0");
    f.write(&format!("{dir}/temp1_input"), "30000")
        .write(&format!("{dir}/temp1_label"), "Package")
        .write(&format!("{dir}/temp2_input"), "31000");
    let mut collector = SystemCollector::new(f.root());
    let first = ids(&collector.poll().unwrap());
    let mut same = |expected: &[String]| {
        assert_eq!(ids(&collector.poll().unwrap()), expected);
    };
    set_attribute(&f, &format!("{dir}/temp1_label"), None);
    same(&first);
    set_attribute(&f, &format!("{dir}/name"), None);
    same(&first);
    set_attribute(&f, &format!("{dir}/name"), Some("coretemp"));
    set_attribute(&f, &format!("{dir}/temp1_label"), Some("Package"));
    // A core goes offline, and then one more than at the start comes up.
    f.remove(&format!("{dir}/temp2_input"));
    same(&first[..1]);
    f.write(&format!("{dir}/temp2_input"), "31000")
        .write(&format!("{dir}/temp3_input"), "32000");
    let grown = ids(&collector.poll().unwrap());
    assert_eq!(grown[..2], first[..]);
}

#[test]
fn reads_that_fail_from_the_start_do_not_change_ids_later() {
    for broken in ["name", "temp1_label"] {
        let f = Fixture::new();
        let dir = f.chip(0, "board", "0000:00:01.0");
        f.write(&format!("{dir}/temp1_input"), "30000");
        set_attribute(&f, &format!("{dir}/{broken}"), None);
        let mut collector = SystemCollector::new(f.root());
        let first = ids(&collector.poll().unwrap());
        set_attribute(&f, &format!("{dir}/{broken}"), Some("board"));
        assert_eq!(ids(&collector.poll().unwrap()), first, "{broken}");
    }
    let f = Fixture::new();
    let dir = "sys/class/thermal/thermal_zone0";
    f.write(&format!("{dir}/type"), "pch")
        .write(&format!("{dir}/temp"), "30000");
    set_attribute(&f, &format!("{dir}/trip_point_0_type"), None);
    let mut collector = SystemCollector::new(f.root());
    let first = ids(&collector.poll().unwrap());
    set_attribute(&f, &format!("{dir}/trip_point_0_type"), Some("passive"));
    assert_eq!(ids(&collector.poll().unwrap()), first);
    set_attribute(&f, &format!("{dir}/type"), None);
    assert_eq!(ids(&collector.poll().unwrap()), first);
}

#[test]
fn a_twin_that_returns_unreadable_starts_a_new_history() {
    for class in [Pair::HWMON, Pair::THERMAL] {
        let mut pair = Pair::new(class);
        pair.add(0, "critical", 10_000);
        pair.add(1, "passive", 20_000);
        pair.sample();
        pair.rename("1", "-gone");
        pair.sample();
        pair.add(1, "passive", 30_000);
        let mark = if class == Pair::HWMON {
            "temp1_label"
        } else {
            "trip_point_0_type"
        };
        set_attribute(&pair.f, &format!("{class}1/{mark}"), None);
        pair.sample();
        let (present, gone) = pair.ranges();
        assert_eq!(present, [(10, 10), (30, 30)], "{class}");
        assert_eq!(gone, [(20, 20)], "{class}");
    }
}

#[test]
fn a_zone_keeps_its_id_when_its_device_is_renumbered() {
    let id = |nvme: &str| {
        let f = Fixture::new();
        let dir = "sys/class/thermal/thermal_zone0";
        f.write(&format!("{dir}/type"), "drive")
            .write(&format!("{dir}/temp"), "30000")
            .link(
                &format!("{dir}/device"),
                &format!("sys/devices/pci/0000:01:00.0/nvme/{nvme}"),
            );
        ids(&f.poll())
    };
    assert_eq!(id("nvme0"), id("nvme1"));
}

#[test]
fn rows_of_zones_of_one_type_never_share_a_name() {
    let mut pair = Pair::new(Pair::THERMAL);
    pair.add(0, "critical", 10_000);
    pair.add(1, "passive", 20_000);
    pair.sample();
    pair.rename("1", "-gone");
    pair.sample();
    let labels: Vec<_> = pair.history.series().iter().map(|s| &s.label).collect();
    assert_eq!(labels, ["pch (thermal_zone0)", "pch (thermal_zone1)"]);
}

#[test]
fn repeated_hotplug_does_not_grow_the_identity_cache() {
    for class in [Pair::HWMON, Pair::THERMAL] {
        let mut pair = Pair::new(class);
        pair.add(0, "same", 10_000);
        for n in 0..20 {
            pair.add(1, "same", 20_000);
            pair.sample();
            assert_eq!(pair.collector.cached(), 2, "{class}");
            // Parked, not deleted, so every return is a new kernel object.
            pair.rename("1", &format!("-gone{n}"));
            pair.sample();
            assert_eq!(pair.collector.cached(), 1, "{class}");
        }
    }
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
fn cpu_usage_needs_two_samples() {
    let f = Fixture::new();
    f.write(
        "proc/stat",
        "cpu  100 0 100 800 0 0 0 0 50 0\ncpu0 100 0 100 800 0 0 0 0\nintr 5\n",
    )
    .write(
        "sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq",
        "3200000",
    );
    let mut collector = SystemCollector::new(f.root());
    let first = collector.poll().unwrap();
    assert_eq!(find(&first, "cpu/total/usage").state, State::Pending);
    assert_eq!(find(&first, "cpu/0/usage").state, State::Pending);
    assert_eq!(find(&first, "cpu/0/frequency").state, State::Value(3200.0));
    f.write(
        "proc/stat",
        "cpu  160 0 140 850 50 0 0 0\ncpu0 100 0 100 900 0 0 0 0\n",
    );
    let second = collector.poll().unwrap();
    assert_eq!(find(&second, "cpu/total/usage").state, State::Value(50.0));
    assert_eq!(find(&second, "cpu/0/usage").state, State::Value(0.0));
    // After a failed read there is no usage averaged across the gap.
    f.remove("proc/stat");
    assert!(
        collector
            .poll()
            .unwrap()
            .iter()
            .all(|r| r.kind != Kind::Usage)
    );
    f.write("proc/stat", "cpu  200 0 200 900 50 0 0 0\n");
    let after = collector.poll().unwrap();
    assert_eq!(find(&after, "cpu/total/usage").state, State::Pending);
}

#[test]
fn memory_and_swap_in_use() {
    let f = Fixture::new();
    f.write(
        "proc/meminfo",
        "MemTotal: 4194304 kB\nMemFree: 1 kB\nMemAvailable: 3145728 kB\nSwapTotal: 1048576 kB\nSwapFree: 524288 kB\n",
    );
    let readings = f.poll();
    let used = find(&readings, "memory/used");
    assert_eq!(used.state, State::Value(f64::from(1 << 30)));
    assert_eq!(used.label, "RAM used (of 4.0 GiB)");
    assert_eq!(
        find(&readings, "swap_used").state,
        State::Value(f64::from(1 << 29))
    );
    f.write("proc/meminfo", "MemTotal: 4194304 kB\nSwapTotal: 0 kB\n");
    let readings = f.poll();
    assert_eq!(readings.len(), 1);
    assert_eq!(readings[0].state, State::Invalid);
}

/// An amdgpu card with a hwmon chip on the same device.
fn amd_card() -> (Fixture, String) {
    let f = Fixture::new();
    let device = "sys/devices/pci/0000:03:00.0";
    let dir = f.chip(2, "amdgpu", "0000:03:00.0");
    f.write(&format!("{dir}/freq1_input"), "500000000")
        .write(&format!("{device}/vendor"), "0x1002")
        .write(&format!("{device}/gpu_busy_percent"), "37")
        .write(&format!("{device}/mem_info_vram_used"), "1048576")
        .link("sys/class/drm/card1/device", device)
        .link("sys/class/drm/card1-DP-1/device", device);
    (f, device.to_owned())
}

#[test]
fn amd_gpu_adds_usage_and_vram_to_its_hwmon_group() {
    let (f, _) = amd_card();
    let readings = f.poll();
    assert_eq!(readings.len(), 3);
    assert_eq!(find(&readings, "/busy").state, State::Value(37.0));
    assert_eq!(
        find(&readings, "/vram_used").state,
        State::Value(1_048_576.0)
    );
    assert!(readings.iter().all(|r| r.device == readings[0].device));
}

#[test]
fn a_suspended_gpu_is_not_read() {
    let (f, device) = amd_card();
    f.write(&format!("{device}/power/runtime_status"), "suspended");
    let readings = f.poll();
    assert_eq!(readings.len(), 3);
    assert!(readings.iter().all(|r| r.state == State::Asleep));
}

#[test]
fn intel_clock_is_read_once() {
    let f = Fixture::new();
    let device = "sys/devices/pci/0000:00:02.0";
    f.write(&format!("{device}/vendor"), "0x8086")
        .write("sys/class/drm/card0/gt_cur_freq_mhz", "300")
        .write("sys/class/drm/card0/gt_act_freq_mhz", "350")
        .link("sys/class/drm/card0/device", device);
    let readings = f.poll();
    assert_eq!(readings.len(), 1);
    assert_eq!(readings[0].state, State::Value(350.0));
    let dir = f.chip(0, "i915", "0000:00:02.0");
    f.write(&format!("{dir}/freq1_input"), "350000000");
    let readings = f.poll();
    assert_eq!(readings.len(), 1);
    assert!(readings[0].id.as_str().starts_with("hwmon/"));
}

#[test]
fn thermal_zones_only_add_what_hwmon_lacks() {
    let f = Fixture::new();
    for (n, kind) in [
        "acpitz",
        "x86_pkg_temp",
        "iwlwifi_1",
        "INT3400 Thermal",
        "pch",
    ]
    .into_iter()
    .enumerate()
    {
        let dir = format!("sys/class/thermal/thermal_zone{n}");
        f.write(&format!("{dir}/type"), kind)
            .write(&format!("{dir}/temp"), "30000");
    }
    for (n, chip) in ["coretemp", "iwlwifi_1", "acpitz"].into_iter().enumerate() {
        let dir = f.chip(n as u32, chip, &format!("0000:00:0{n}.0"));
        f.write(&format!("{dir}/temp1_input"), "30000");
    }
    let zones: Vec<_> = f
        .poll()
        .into_iter()
        .filter(|r| r.device.key == "thermal")
        .map(|r| r.label)
        .collect();
    assert_eq!(zones, ["pch"]);
}

#[test]
fn an_empty_system_has_no_sensors_and_a_missing_one_is_an_error() {
    let f = Fixture::new();
    assert!(SystemCollector::new(f.root()).poll().is_err());
    f.write("sys/x", "");
    assert!(f.poll().is_empty());
}

#[test]
fn a_sensor_that_goes_away_and_returns_keeps_its_history() {
    let f = Fixture::new();
    let dir = f.chip(0, "board", "0000:00:01.0");
    f.write(&format!("{dir}/temp1_input"), "30000");
    let mut history = History::default();
    let mut collector = SystemCollector::new(f.root());
    let mut at = |history: &mut History, s| {
        history.record(collector.poll().unwrap(), Duration::from_secs(s));
    };
    at(&mut history, 0);
    f.remove("sys/class/hwmon/hwmon0");
    at(&mut history, 1);
    assert_eq!(history.series()[0].state, None);
    // Back under another number, as after a replug.
    let dir = f.chip(4, "board", "0000:00:01.0");
    f.write(&format!("{dir}/temp1_input"), "50000");
    at(&mut history, 2);
    let [series] = history.series() else {
        panic!("one series expected");
    };
    assert_eq!(series.state, Some(State::Value(50.0)));
    assert_eq!(series.range, Some((30.0, 50.0)));
}

#[test]
fn a_full_history_stays_the_same_size() {
    let f = Fixture::new();
    f.write("proc/meminfo", "MemTotal: 2 kB\nMemAvailable: 1 kB\n");
    let readings = f.poll();
    let mut history = History::with_limits(5, 4);
    history.record(readings.clone(), Duration::ZERO);
    let allocated = history.series()[0].allocated();
    for s in 1..100 {
        history.record(readings.clone(), Duration::from_secs(s));
    }
    let series = &history.series()[0];
    assert_eq!(series.allocated(), allocated);
    let now = Duration::from_secs(99);
    let count = |span| series.window(now, Duration::from_secs(span)).count();
    assert_eq!((count(1), count(3), count(900)), (2, 4, 5));
}

#[test]
fn the_metric_limit_only_evicts_sensors_that_are_gone() {
    let f = Fixture::new();
    f.write("proc/meminfo", "MemTotal: 2 kB\nMemAvailable: 1 kB\n");
    let one = f.poll().remove(0);
    let named = |name: &str| {
        let mut reading = one.clone();
        reading.id = model::MetricId::new(name);
        reading
    };
    let ids = |h: &History| -> Vec<String> { h.series().iter().map(|s| s.id.0.clone()).collect() };
    let mut history = History::with_limits(2, 2);
    history.record(vec![named("a"), named("b"), named("c")], Duration::ZERO);
    assert_eq!(ids(&history), ["a", "b"]);
    history.record(vec![named("b"), named("c")], Duration::from_secs(1));
    assert_eq!(ids(&history), ["b", "c"]);
}

/// Identities on the machine running the tests. Prints counts only.
#[test]
#[ignore = "reads this machine"]
fn ids_are_stable_on_this_machine() {
    let mut collector = SystemCollector::new(SysRoot::system());
    let mut first = ids(&collector.poll().unwrap());
    first.sort();
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(500));
        let mut now = ids(&collector.poll().unwrap());
        now.sort();
        assert!(now == first, "ids changed between collections");
    }
    let mut unique = first.clone();
    unique.dedup();
    let with_inode = first.iter().filter(|id| id.contains('+')).count();
    println!(
        "IDS total={} unique={} with_inode={with_inode} polls=31",
        first.len(),
        unique.len()
    );
}

/// Cost of one cycle on the machine running the tests. Prints counts and times
/// only, never names or values.
#[test]
#[ignore = "measures this machine"]
fn cost_of_one_cycle() {
    let mut collector = SystemCollector::new(SysRoot::system());
    let count = collector.poll().unwrap().len();
    let mut times: Vec<Duration> = (0..50)
        .map(|_| {
            std::thread::sleep(Duration::from_millis(100));
            let start = std::time::Instant::now();
            let readings = collector.poll().unwrap();
            let elapsed = start.elapsed();
            assert!(!readings.is_empty());
            elapsed
        })
        .collect();
    times.sort();
    std::thread::sleep(SAMPLE_INTERVAL);
    let readings = collector.poll().unwrap();
    for kind in [
        Kind::Temperature,
        Kind::Fan,
        Kind::Voltage,
        Kind::Current,
        Kind::Power,
        Kind::Frequency,
        Kind::Usage,
        Kind::Memory,
    ] {
        let of_kind: Vec<_> = readings.iter().filter(|r| r.kind == kind).collect();
        let valued = of_kind
            .iter()
            .filter(|r| matches!(r.state, State::Value(_)))
            .count();
        println!("{}: {valued}/{}", kind.name(), of_kind.len());
    }
    println!(
        "COST metrics={count} median={:?} p90={:?} max={:?}",
        times[25], times[45], times[49]
    );
}
