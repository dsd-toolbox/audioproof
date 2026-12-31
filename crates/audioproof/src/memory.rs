//! Tests side by side only as far as the memory goes, and the name for what happens when it ran out.
//!
//! What a converter needs is not known before it ran. So the first, short run is made alone, and from then on a converter is started
//! beside others only when there is room for it and for what the others still take. Linux tells all of this; on other systems nothing
//! is held back.

use crate::control::Control;
use crate::error::{Error, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// What one test needs in this program, without the converter. Measured: 0.25 GB for one test, 0.75 GB for four.
const OWN_KIB: u64 = 256 << 10;

/// Time between two looks at the memory while a converter waits: other programs use it too.
const LOOK: Duration = Duration::from_millis(100);

/// One converter that runs.
struct Running {
    id: u64,
    load: u64,
    expected: u64,
    peak: u64,
}

#[derive(Default)]
struct State {
    /// Load and peak (KiB) of the converters that ended.
    seen: Vec<(u64, u64)>,
    running: Vec<Running>,
    next_id: u64,
    most: usize,
    waited: bool,
}

impl State {
    /// The peak to expect. A run no larger than an earlier one needs no more than that one did; a larger one is taken to need more
    /// in proportion, as a converter does that holds the whole file.
    fn expected(&self, load: u64) -> u64 {
        let smaller = self.seen.iter().filter(|s| s.0 <= load).map(|s| s.1).max();
        let larger = self.seen.iter().filter(|s| s.0 >= load).map(|s| s.1).min();
        let scaled = || {
            let (l, peak) = self.seen.iter().max()?;
            Some((*peak as f64 * load as f64 / (*l).max(1) as f64) as u64)
        };
        smaller.max(larger.or_else(scaled)).unwrap_or(0)
    }

    fn fits(&self, load: u64, available: Option<u64>) -> bool {
        let Some(available) = available.filter(|_| !self.running.is_empty()) else {
            return true; // alone, it runs whatever it needs
        };
        let growth = |r: &Running| r.expected.saturating_sub(r.peak);
        let others: u64 = self.running.iter().map(growth).sum();
        let need = self.expected(load);
        available >= others + need + need / 10 + OWN_KIB
    }
}

/// Lets converters start as far as the memory goes. One for all tests of a run.
pub(crate) struct Gate {
    available: fn() -> Option<u64>,
    state: Mutex<State>,
    changed: Condvar,
}

impl Gate {
    pub(crate) fn new() -> Self {
        Self::with(available_kib)
    }

    /// For a program whose need is known before it ran: pairs of load and peak (KiB).
    pub(crate) fn expecting(needs: &[(u64, u64)]) -> Self {
        let gate = Self::new();
        gate.state.lock().unwrap().seen = needs.to_vec();
        gate
    }

    fn with(available: fn() -> Option<u64>) -> Self {
        Gate {
            available,
            state: Mutex::default(),
            changed: Condvar::new(),
        }
    }

    /// How many of `jobs` tests at a time this program has memory for, the converters not counted.
    pub(crate) fn workers(&self, jobs: usize) -> usize {
        match (self.available)() {
            Some(k) => jobs.min((k / OWN_KIB) as usize).max(1),
            None => jobs,
        }
    }

    /// Wait until there is memory for a converter. `load` grows with the length and the rate of its files.
    pub(crate) fn enter(self: &Arc<Self>, load: u64, ctl: &dyn Control) -> Result<Place> {
        let mut state = self.state.lock().unwrap();
        while !state.fits(load, (self.available)()) {
            if ctl.cancelled() {
                return Err(Error::Cancelled);
            }
            state.waited = true;
            state = self.changed.wait_timeout(state, LOOK).unwrap().0;
        }
        let id = state.next_id;
        state.next_id += 1;
        let expected = state.expected(load);
        state.running.push(Running {
            id,
            load,
            expected,
            peak: 0,
        });
        state.most = state.most.max(state.running.len());
        Ok(Place {
            gate: self.clone(),
            id,
        })
    }

    /// The most converters that ran side by side, if one had to wait for memory and there were never as many as `asked`.
    pub(crate) fn held_back(&self, asked: usize) -> Option<usize> {
        let state = self.state.lock().unwrap();
        (state.waited && state.most < asked).then_some(state.most)
    }
}

/// `jobs` of a result made of several runs is that of the run with the fewest converters side by side.
pub(crate) fn keep_fewest(all: &mut Value, part: &Value) {
    let at_once = |v: &Value| v["jobs"]["at_once"].as_u64();
    if let Some(n) = at_once(part) {
        if at_once(all).is_none_or(|a| n < a) {
            all["jobs"] = part["jobs"].clone();
        }
    }
}

/// The place of a running converter; it is free again when this value goes.
pub(crate) struct Place {
    gate: Arc<Gate>,
    id: u64,
}

impl Place {
    /// The converter has used this much so far.
    pub(crate) fn saw(&self, kib: Option<u64>) {
        let mut state = self.gate.state.lock().unwrap();
        if let Some(r) = state.running.iter_mut().find(|r| r.id == self.id) {
            r.peak = r.peak.max(kib.unwrap_or(0));
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut state = self.gate.state.lock().unwrap();
        if let Some(i) = state.running.iter().position(|r| r.id == self.id) {
            let r = state.running.swap_remove(i);
            // one that ended before it was looked at tells nothing
            if r.peak > 0 {
                state.seen.push((r.load, r.peak));
            }
        }
        self.gate.changed.notify_all();
    }
}

/// The most memory a process and those it started have used so far, in KiB. Linux tells it, and other systems do not here.
pub(crate) fn peak_kib(pid: u32) -> Option<u64> {
    peak_below(pid, 16)
}

/// [`peak_kib`] with at most `depth` generations of processes.
fn peak_below(pid: u32, depth: u32) -> Option<u64> {
    let depth = depth.checked_sub(1)?;
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let own = number_after(&status, "VmHWM:");
    let threads = std::fs::read_dir(format!("/proc/{pid}/task")).ok()?;
    let children: u64 = threads
        .flatten()
        .filter_map(|t| std::fs::read_to_string(t.path().join("children")).ok())
        .flat_map(|c| {
            let pids = c.split_whitespace().filter_map(|p| p.parse().ok());
            pids.collect::<Vec<u32>>()
        })
        .filter_map(|p| peak_below(p, depth))
        .sum();
    Some(own.unwrap_or(0) + children).filter(|k| *k > 0)
}

/// The number behind `key` at the start of a line.
fn number_after(text: &str, key: &str) -> Option<u64> {
    let rest = text.lines().find_map(|l| l.strip_prefix(key))?;
    rest.split_whitespace().next()?.parse().ok()
}

/// Memory that can still be taken, in KiB: that of the machine, or less when a control group (version 2) of this process has a limit,
/// as in a container or a service.
fn available_kib() -> Option<u64> {
    let machine = std::fs::read_to_string("/proc/meminfo").ok()?;
    let machine = number_after(&machine, "MemAvailable:")?;
    let group = std::fs::read_to_string("/proc/self/cgroup").unwrap_or_default();
    let group = group.lines().find_map(|l| l.strip_prefix("0::/"));
    let root = Path::new("/sys/fs/cgroup");
    let least = group.and_then(|g| least_room(root, g));
    Some(least.map_or(machine, |k| k.min(machine)))
}

/// The least room in the group `group` and those it is in, up to `root`.
fn least_room(root: &Path, group: &str) -> Option<u64> {
    let dir: PathBuf = root.join(group);
    let groups = dir.ancestors().take_while(|d| d.starts_with(root));
    groups.filter_map(room).min()
}

/// The limit of one group less what it uses, in KiB. File contents that were not used lately do not count: they make room when it is
/// needed.
fn room(dir: &Path) -> Option<u64> {
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).ok();
    let number = |name: &str| read(name)?.trim().parse::<u64>().ok();
    let limit = number("memory.max")?; // "max" is no limit
    let files = read("memory.stat")
        .and_then(|s| number_after(&s, "inactive_file "))
        .unwrap_or(0);
    let used = number("memory.current")?.saturating_sub(files);
    Some(limit.saturating_sub(used) / 1024)
}

/// How many programs the kernel has killed for lack of memory since the machine started.
pub(crate) fn kernel_kills() -> Option<u64> {
    number_after(&std::fs::read_to_string("/proc/vmstat").ok()?, "oom_kill ")
}

const KILLED_SURE: &str = "the device command ran out of memory and was killed (";
const KILLED_LIKELY: &str = "the device command was killed (";

/// Words for a converter that was killed from outside, which is how a lack of memory ends: signal 9, or status 137 when a shell or a
/// container is in between. `before` is [`kernel_kills`] at its start. `None` for every other end.
pub(crate) fn killed(st: ExitStatus, before: Option<u64>) -> Option<String> {
    #[cfg(unix)]
    let signal = std::os::unix::process::ExitStatusExt::signal(&st);
    #[cfg(not(unix))]
    let signal: Option<i32> = None;
    if signal != Some(9) && st.code() != Some(137) {
        return None;
    }
    let sure = before.is_some_and(|b| kernel_kills().is_some_and(|now| now > b));
    Some(if sure {
        format!("{KILLED_SURE}{st})")
    } else {
        format!("{KILLED_LIKELY}{st}), most likely because it ran out of memory")
    })
}

/// Whether `e` came from [`killed`]: retrying such a converter with another input or stereo risks killing it again.
/// `Chain::level` wraps device errors in [`Error::Invalid`], so both text variants are checked.
pub(crate) fn is_killed_error(e: &Error) -> bool {
    matches!(
        e,
        Error::Format(s) | Error::Invalid(s)
            if s.starts_with(KILLED_SURE) || s.starts_with(KILLED_LIKELY)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::{Flag, NoControl};
    use serde_json::json;

    const GIB: u64 = 1 << 20;

    fn four_gib() -> Option<u64> {
        Some(4 * GIB)
    }

    /// A gate that has seen one converter with the load 10 take 1 GiB.
    fn gate(available: fn() -> Option<u64>) -> Arc<Gate> {
        let g = Arc::new(Gate::with(available));
        g.enter(10, &NoControl).unwrap().saw(Some(GIB));
        g
    }

    #[test]
    fn a_longer_file_is_expected_to_need_more() {
        let mut s = State::default();
        assert_eq!(s.expected(5), 0);
        s.seen = vec![(10, 100)];
        assert_eq!(s.expected(5), 100);
        assert_eq!(s.expected(10), 100);
        assert_eq!(s.expected(30), 300);
        // it reads in pieces, as the longer run showed
        s.seen.push((40, 110));
        assert_eq!(s.expected(30), 110);
        assert_eq!(s.expected(80), 220);
        // a program whose need is known is held back from the start
        let g = Gate::expecting(&[(10, 100), (40, 110)]);
        let state = g.state.lock().unwrap();
        assert_eq!((state.expected(5), state.expected(30)), (100, 110));
    }

    #[test]
    fn converters_wait_for_memory() {
        let g = gate(four_gib);
        // 1.1 GiB and the reserve for the one that asks, and 1 GiB for each that runs and has not grown yet
        let places: Vec<Place> = (0..3).map(|_| g.enter(10, &NoControl).unwrap()).collect();
        assert!(!g.state.lock().unwrap().fits(10, four_gib()));
        assert!(!g.state.lock().unwrap().waited);
        // one that has all it needs is in the available memory already
        places[0].saw(Some(GIB));
        assert!(g.state.lock().unwrap().fits(10, four_gib()));
        places[0].saw(None);
        let fourth = g.enter(10, &NoControl).unwrap();
        std::thread::scope(|s| {
            let fifth = s.spawn(|| g.enter(10, &NoControl).map(|_| ()));
            while !g.state.lock().unwrap().waited {
                std::thread::yield_now();
            }
            assert!(!fifth.is_finished());
            drop(places);
            fifth.join().unwrap().unwrap();
        });
        drop(fourth);
        // four ran in the end: too few for six, and no lack for four
        assert_eq!((g.held_back(6), g.held_back(4)), (Some(4), None));
        assert!(g.state.lock().unwrap().running.is_empty());
    }

    #[test]
    fn a_converter_nobody_looked_at_tells_nothing() {
        let g = gate(four_gib);
        drop(g.enter(20, &NoControl).unwrap());
        let state = g.state.lock().unwrap();
        assert_eq!(state.expected(15), GIB * 3 / 2);
        assert_eq!(state.expected(20), 2 * GIB);
    }

    #[test]
    fn the_run_with_the_fewest_converters_counts() {
        let of = |n: u64| json!({"jobs": {"asked": 4, "at_once": n}});
        let mut all = json!({});
        keep_fewest(&mut all, &json!({}));
        assert_eq!(all, json!({}));
        for (part, fewest) in [(3, 3), (2, 2), (3, 2)] {
            keep_fewest(&mut all, &of(part));
            assert_eq!(all, of(fewest));
        }
        keep_fewest(&mut all, &json!({}));
        assert_eq!(all, of(2));
    }

    #[test]
    fn one_converter_always_runs_and_waiting_can_be_cancelled() {
        let g = gate(|| Some(0));
        let alone = g.enter(1000, &NoControl).unwrap();
        let ctl = Flag::new();
        ctl.cancel();
        assert!(matches!(g.enter(1, &ctl), Err(Error::Cancelled)));
        drop(alone);
        assert_eq!(g.workers(6), 1);
        // a system that does not tell its memory
        let g = gate(|| None);
        let _all: Vec<Place> = (0..6).map(|_| g.enter(10, &NoControl).unwrap()).collect();
        assert_eq!((g.workers(6), g.held_back(7)), (6, None));
        assert_eq!(gate(|| Some(GIB)).workers(6), 4);
    }

    #[test]
    fn the_tightest_group_counts() {
        let root = tempfile::tempdir().unwrap();
        let inner = root.path().join("a/b");
        std::fs::create_dir_all(&inner).unwrap();
        let limit = |dir: &Path, max: &str, used: u64, files: u64| {
            std::fs::write(dir.join("memory.max"), format!("{max}\n")).unwrap();
            std::fs::write(dir.join("memory.current"), format!("{used}\n")).unwrap();
            let stat = format!("anon 5\ninactive_file {files}\nactive_file 7\n");
            std::fs::write(dir.join("memory.stat"), stat).unwrap();
        };
        assert_eq!(least_room(root.path(), "a/b"), None);
        limit(&inner, "max", 1 << 20, 0);
        assert_eq!(least_room(root.path(), "a/b"), None);
        limit(&root.path().join("a"), "8388608", 5 << 20, 1 << 20);
        assert_eq!(least_room(root.path(), "a/b"), Some(4 << 10));
        limit(&inner, "2097152", 1 << 20, 0);
        assert_eq!(least_room(root.path(), "a/b"), Some(1 << 10));
        // a group whose memory.stat cannot be read still keeps its limit
        std::fs::remove_file(inner.join("memory.stat")).unwrap();
        assert_eq!(least_room(root.path(), "a/b"), Some(1 << 10));
        assert_eq!(least_room(root.path(), ""), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_tells_the_memory() {
        // the optimiser leaves out a block nobody reads
        let held = std::hint::black_box(vec![1u8; 32 << 20]);
        let kib = peak_kib(std::process::id()).unwrap();
        assert!(kib as usize >= held.len() / 1024, "{kib}");
        assert!(peak_kib(u32::MAX).is_none());
        assert!(available_kib().is_some());
        assert!(kernel_kills().is_some());
    }

    #[cfg(unix)]
    #[test]
    fn a_killed_converter_ran_out_of_memory() {
        use std::os::unix::process::ExitStatusExt;
        // as the system gives it: a signal, or the status times 256
        let end = |raw: i32, before| killed(ExitStatus::from_raw(raw), before);
        for raw in [9, 137 << 8] {
            assert!(end(raw, None).unwrap().contains("most likely"));
        }
        for raw in [0, 1 << 8, 11, 15, 139 << 8] {
            assert_eq!(end(raw, Some(0)), None);
        }
    }
}
