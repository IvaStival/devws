//! How busy this machine is, so new agents start only while it has room:
//! every agent is a program on it, and a machine past its CPUs or memory
//! makes every check and tool call slower (a 46-minute silent tool call).
use serde::{Deserialize, Serialize};
use std::process::Command;

/// When this machine counts as busy (`task.toml` `[host]`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HostLimits {
    /// The 1-minute load average per CPU above which new agents wait.
    pub load_per_cpu: f64,
    /// The share of memory, in percent, below which new agents wait.
    pub memory_free_percent: f64,
}

impl Default for HostLimits {
    fn default() -> Self {
        Self {
            load_per_cpu: 1.5,
            memory_free_percent: 10.0,
        }
    }
}

/// This machine now; a figure it cannot read is None.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HostLoad {
    pub load_per_cpu: Option<f64>,
    pub memory_free_percent: Option<f64>,
}

/// This machine now: the load average (macOS and Linux) and the memory the
/// system can hand out (macOS `vm_stat`: free, inactive and speculative
/// pages; Linux `MemAvailable`).
pub fn current() -> HostLoad {
    let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    let mut averages = [0f64; 1];
    // SAFETY: getloadavg writes at most `averages.len()` values.
    let read = unsafe { libc::getloadavg(averages.as_mut_ptr(), 1) };
    HostLoad {
        load_per_cpu: (read == 1).then(|| averages[0] / cpus as f64),
        memory_free_percent: memory_free_percent(),
    }
}

fn memory_free_percent() -> Option<f64> {
    if cfg!(target_os = "macos") {
        let vm_stat = output("vm_stat", &[])?;
        let total: f64 = output("sysctl", &["-n", "hw.memsize"])?
            .trim()
            .parse()
            .ok()?;
        mac_free_percent(&vm_stat, total)
    } else {
        linux_free_percent(&std::fs::read_to_string("/proc/meminfo").ok()?)
    }
}

fn output(program: &str, arguments: &[&str]) -> Option<String> {
    let output = Command::new(program).args(arguments).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

fn mac_free_percent(vm_stat: &str, total_bytes: f64) -> Option<f64> {
    let page_size: f64 = vm_stat
        .split("page size of ")
        .nth(1)?
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    let pages = |name: &str| -> Option<f64> {
        vm_stat
            .lines()
            .find_map(|line| line.strip_prefix(name))?
            .trim()
            .trim_end_matches('.')
            .parse()
            .ok()
    };
    let free = pages("Pages free:")? + pages("Pages inactive:")? + pages("Pages speculative:")?;
    (total_bytes > 0.0).then(|| free * page_size * 100.0 / total_bytes)
}

fn linux_free_percent(meminfo: &str) -> Option<f64> {
    let kilobytes = |name: &str| -> Option<f64> {
        meminfo
            .lines()
            .find_map(|line| line.strip_prefix(name))?
            .trim()
            .trim_end_matches("kB")
            .trim()
            .parse()
            .ok()
    };
    let total = kilobytes("MemTotal:")?;
    (total > 0.0).then(|| kilobytes("MemAvailable:").map(|available| available * 100.0 / total))?
}

/// Why a new agent must wait, when this machine is past `limits`; None when
/// it has room or its figures cannot be read.
pub fn busy(load: HostLoad, limits: &HostLimits) -> Option<String> {
    let mut reasons = Vec::new();
    if let Some(load_per_cpu) = load.load_per_cpu.filter(|load| *load > limits.load_per_cpu) {
        reasons.push(format!(
            "load {load_per_cpu:.1} per CPU (limit {:.1})",
            limits.load_per_cpu
        ));
    }
    if let Some(free) = load
        .memory_free_percent
        .filter(|free| *free < limits.memory_free_percent)
    {
        reasons.push(format!(
            "{free:.0}% memory free (limit {:.0}%)",
            limits.memory_free_percent
        ));
    }
    (!reasons.is_empty()).then(|| {
        format!(
            "this machine is busy: {}. New agents wait until it has room: reuse an idle agent, stop one, or try again in a few minutes (task.toml [host] sets the limits)",
            reasons.join(", ")
        )
    })
}

/// This machine against `limits` now. Tests never depend on how busy the
/// machine running them is; `DEVAGENTICS_HOST_CHECK=off` turns the check
/// off (the integration tests, a machine whose load figures mislead).
pub fn busy_now(limits: &HostLimits) -> Option<String> {
    if cfg!(test) || check_is_off(std::env::var("DEVAGENTICS_HOST_CHECK").ok().as_deref()) {
        return None;
    }
    busy(current(), limits)
}

fn check_is_off(setting: Option<&str>) -> bool {
    setting.is_some_and(|value| value.eq_ignore_ascii_case("off"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_memory_counts_free_inactive_and_speculative_pages() {
        let vm_stat = "Mach Virtual Memory Statistics: (page size of 16384 bytes)\n\
            Pages free:                                     6791.\n\
            Pages active:                                  73464.\n\
            Pages inactive:                                69146.\n\
            Pages speculative:                              3350.\n";
        let percent = mac_free_percent(vm_stat, 8_589_934_592.0).unwrap();
        assert!((percent - 15.1).abs() < 0.1, "{percent}");
        assert_eq!(mac_free_percent("Pages free: 1.\n", 1.0), None);
    }

    #[test]
    fn linux_memory_is_what_the_system_can_hand_out() {
        let meminfo =
            "MemTotal:       16000000 kB\nMemFree:  100 kB\nMemAvailable:    4000000 kB\n";
        assert_eq!(linux_free_percent(meminfo), Some(25.0));
        assert_eq!(linux_free_percent("MemFree: 1 kB\n"), None);
    }

    #[test]
    fn a_busy_machine_says_why_and_what_to_do() {
        let limits = HostLimits::default();
        let calm = HostLoad {
            load_per_cpu: Some(0.4),
            memory_free_percent: Some(40.0),
        };
        assert_eq!(busy(calm, &limits), None);
        let unknown = HostLoad {
            load_per_cpu: None,
            memory_free_percent: None,
        };
        assert_eq!(
            busy(unknown, &limits),
            None,
            "an unreadable figure never blocks"
        );
        let loaded = HostLoad {
            load_per_cpu: Some(2.34),
            memory_free_percent: Some(6.0),
        };
        let reason = busy(loaded, &limits).unwrap();
        assert!(reason.contains("load 2.3 per CPU (limit 1.5)"), "{reason}");
        assert!(reason.contains("6% memory free (limit 10%)"), "{reason}");
        assert!(reason.contains("reuse an idle agent, stop one"), "{reason}");
    }

    #[test]
    fn the_check_can_be_turned_off() {
        assert!(check_is_off(Some("off")));
        assert!(check_is_off(Some("OFF")));
        assert!(!check_is_off(Some("on")));
        assert!(!check_is_off(None));
    }

    #[test]
    fn this_machine_can_be_read() {
        let load = current();
        assert!(load.load_per_cpu.is_some_and(|load| load >= 0.0));
        assert!(
            load.memory_free_percent
                .is_some_and(|free| (0.0..=100.0).contains(&free))
        );
    }
}
