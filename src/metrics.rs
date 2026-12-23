//! Cross-platform pure-std hardware vitals collector (Linux, macOS, Windows).
//!
//! Avoids subprocess churn by caching OS-level command probes (macOS tools, Linux `nvidia-smi`)
//! on a 10-second TTL while reading lightweight `/proc` files directly on Linux.

use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::model::MachineMetrics;

pub fn short_hostname() -> String {
    if let Ok(out) = Command::new("hostname").output() {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout);
            let first = s.trim().split('.').next().unwrap_or("").trim();
            if !first.is_empty() {
                return first.to_string();
            }
        }
    }
    for var in ["HOSTNAME", "COMPUTERNAME"] {
        if let Ok(v) = std::env::var(var) {
            let clean = v.trim().split('.').next().unwrap_or("").trim();
            if !clean.is_empty() {
                return clean.to_string();
            }
        }
    }
    "local-host".to_string()
}

static METRICS_CACHE: Mutex<Option<(Instant, MachineMetrics)>> = Mutex::new(None);
const CACHE_TTL: Duration = Duration::from_secs(10);

pub fn collect_local_metrics() -> MachineMetrics {
    if let Ok(guard) = METRICS_CACHE.lock() {
        if let Some((at, ref cached)) = *guard {
            if at.elapsed() < CACHE_TTL {
                return cached.clone();
            }
        }
    }

    let mut m = MachineMetrics {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        cpu_cores: std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1),
        ..MachineMetrics::default()
    };

    #[cfg(target_os = "linux")]
    collect_linux(&mut m);

    #[cfg(target_os = "macos")]
    collect_macos(&mut m);

    #[cfg(target_os = "windows")]
    collect_windows(&mut m);

    if let Ok(mut guard) = METRICS_CACHE.lock() {
        *guard = Some((Instant::now(), m.clone()));
    }
    m
}

/// Prime CPU delta state on startup without locking in an empty first sample.
pub fn prime_local_metrics() {
    #[cfg(target_os = "linux")]
    {
        let mut dummy = MachineMetrics::default();
        collect_linux_cpu(&mut dummy);
    }
}

#[cfg(target_os = "linux")]
static PREV_CPU: Mutex<Option<(u64, u64)>> = Mutex::new(None);

#[cfg(target_os = "linux")]
static NVIDIA_SMI_AVAILABLE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(true);

#[cfg(target_os = "linux")]
fn collect_linux_cpu(m: &mut MachineMetrics) {
    if let Ok(stat) = std::fs::read_to_string("/proc/stat") {
        if let Some(first) = stat.lines().next() {
            let nums: Vec<u64> = first
                .split_whitespace()
                .skip(1)
                .filter_map(|s| s.parse::<u64>().ok())
                .collect();
            if nums.len() >= 4 {
                let idle = nums[3] + nums.get(4).copied().unwrap_or(0);
                let total: u64 = nums.iter().sum();
                if let Ok(mut guard) = PREV_CPU.lock() {
                    if let Some((prev_idle, prev_total)) = *guard {
                        let dt = total.saturating_sub(prev_total);
                        let di = idle.saturating_sub(prev_idle);
                        if dt > 0 {
                            m.cpu_pct = Some(
                                (100.0 * (dt.saturating_sub(di)) as f64 / dt as f64)
                                    .clamp(0.0, 100.0),
                            );
                        }
                    }
                    *guard = Some((idle, total));
                }
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn collect_linux(m: &mut MachineMetrics) {
    collect_linux_cpu(m);

    if let Ok(mem) = std::fs::read_to_string("/proc/meminfo") {
        let mut total_kb = 0.0;
        let mut avail_kb = 0.0;
        for line in mem.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                total_kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<f64>().ok())
                    .unwrap_or(0.0);
            } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
                avail_kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<f64>().ok())
                    .unwrap_or(0.0);
            }
        }
        if total_kb > 0.0 {
            m.ram_total_gb = total_kb / 1_048_576.0;
            m.ram_used_gb = (total_kb - avail_kb).max(0.0) / 1_048_576.0;
        }
    }

    if let Ok(la) = std::fs::read_to_string("/proc/loadavg") {
        m.load_1m = la
            .split_whitespace()
            .next()
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(0.0);
    }

    if let Ok(entries) = std::fs::read_dir("/sys/class/thermal") {
        let mut max_c: Option<f64> = None;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("thermal_zone") {
                continue;
            }
            let p = entry.path().join("temp");
            if let Ok(raw) = std::fs::read_to_string(p) {
                if let Ok(mc) = raw.trim().parse::<f64>() {
                    let c = if mc > 1000.0 { mc / 1000.0 } else { mc };
                    if (20.0..=115.0).contains(&c) {
                        max_c = Some(max_c.map_or(c, |prev| prev.max(c)));
                    }
                }
            }
        }
        m.temp_c = max_c;
    }

    if NVIDIA_SMI_AVAILABLE.load(std::sync::atomic::Ordering::Relaxed) {
        match Command::new("nvidia-smi")
            .args([
                "--query-gpu=utilization.gpu,temperature.gpu",
                "--format=csv,noheader,nounits",
            ])
            .output()
        {
            Ok(out) if out.status.success() => {
                let s = String::from_utf8_lossy(&out.stdout);
                if let Some(line) = s.lines().next() {
                    let parts: Vec<&str> = line.split(',').map(str::trim).collect();
                    if parts.len() >= 2 {
                        m.gpu_util_pct = parts[0].parse::<f64>().ok();
                        m.gpu_temp_c = parts[1].parse::<f64>().ok();
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                NVIDIA_SMI_AVAILABLE.store(false, std::sync::atomic::Ordering::Relaxed);
            }
            _ => {}
        }
    }

    if let Ok(entries) = std::fs::read_dir("/sys/class/power_supply") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with("BAT") {
                if let Ok(raw) = std::fs::read_to_string(entry.path().join("capacity")) {
                    if let Ok(pct) = raw.trim().parse::<i32>() {
                        m.battery_pct = Some(pct.clamp(0, 100));
                        break;
                    }
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
static MACOS_RAM_TOTAL_GB: std::sync::OnceLock<f64> = std::sync::OnceLock::new();

#[cfg(target_os = "macos")]
fn collect_macos(m: &mut MachineMetrics) {
    m.ram_total_gb = *MACOS_RAM_TOTAL_GB.get_or_init(|| {
        Command::new("sysctl")
            .args(["-n", "hw.memsize"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .trim()
                    .parse::<f64>()
                    .ok()
            })
            .map(|b| b / 1_073_741_824.0)
            .unwrap_or(0.0)
    });

    if let Ok(out) = Command::new("sysctl").args(["-n", "vm.loadavg"]).output() {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout);
            for tok in s.split_whitespace() {
                if let Ok(v) = tok.parse::<f64>() {
                    m.load_1m = v;
                    break;
                }
            }
        }
    }

    if let Ok(out) = Command::new("vm_stat").output() {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            let mut page_size = 4096.0;
            let mut active = 0.0;
            let mut wired = 0.0;
            let mut compressed = 0.0;
            for line in text.lines() {
                if let Some(pos) = line.find("page size of ") {
                    let rest = &line[pos + 13..];
                    if let Some(n) = rest
                        .split_whitespace()
                        .next()
                        .and_then(|s| s.parse::<f64>().ok())
                    {
                        page_size = n;
                    }
                }
                let parse_pages = |prefix: &str| -> Option<f64> {
                    line.strip_prefix(prefix)
                        .and_then(|r| r.trim().trim_end_matches('.').parse::<f64>().ok())
                };
                if let Some(v) = parse_pages("Pages active:") {
                    active = v;
                } else if let Some(v) = parse_pages("Pages wired down:") {
                    wired = v;
                } else if let Some(v) = parse_pages("Pages occupied by compressor:") {
                    compressed = v;
                }
            }
            let used_bytes = (active + wired + compressed) * page_size;
            if used_bytes > 0.0 {
                m.ram_used_gb = (used_bytes / 1_073_741_824.0).min(m.ram_total_gb.max(0.1));
            }
        }
    }

    if let Ok(out) = Command::new("ps").args(["-A", "-o", "%cpu"]).output() {
        if out.status.success() {
            let sum: f64 = String::from_utf8_lossy(&out.stdout)
                .lines()
                .skip(1)
                .filter_map(|l| l.trim().parse::<f64>().ok())
                .sum();
            let cores = m.cpu_cores.max(1) as f64;
            m.cpu_pct = Some((sum / cores).clamp(0.0, 100.0));
        }
    }

    if let Ok(out) = Command::new("pmset").args(["-g", "batt"]).output() {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout);
            for tok in s.split_whitespace() {
                if let Some(num) = tok.trim_end_matches(';').strip_suffix('%') {
                    if let Ok(pct) = num.parse::<i32>() {
                        m.battery_pct = Some(pct.clamp(0, 100));
                        break;
                    }
                }
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn collect_windows(_m: &mut MachineMetrics) {
    // Leaves cpu_pct as None so the UI displays "metrics unavailable" rather than a fake 0%.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collects_sane_local_metrics() {
        let m = collect_local_metrics();
        assert!(m.cpu_cores >= 1);
        if let Some(c) = m.cpu_pct {
            assert!((0.0..=100.0).contains(&c));
        }
        assert!(!m.os.is_empty());
        assert!(!short_hostname().is_empty());
    }
}
