//! CPU, memory, disk, network speed and battery, refreshed in the background.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sysinfo::{Disks, Networks, System};

#[derive(Clone, Default)]
pub struct Stats {
    pub cpu: f32,
    pub mem_used: u64,
    pub mem_total: u64,
    pub disk_used: u64,
    pub disk_total: u64,
    pub down: u64,
    pub up: u64,
    /// (percent, plugged in)
    pub battery: Option<(u8, bool)>,
    /// 3D load of the graphics card, percent (None when Windows has no GPU counters).
    pub gpu: Option<f32>,
    /// Every drive: (mount point like "C:\", bytes used, bytes total).
    pub drives: Vec<(String, u64, u64)>,
}

pub fn spawn() -> Arc<Mutex<Stats>> {
    let out = Arc::new(Mutex::new(Stats::default()));
    let shared = out.clone();
    std::thread::spawn(move || {
        let (Ok(mut sys), Ok(mut nets), Ok(mut disks)) =
            (System::new(), Networks::new_with_refreshed_list(), Disks::new_with_refreshed_list())
        else {
            return; // stats stay empty; the rest of the app still works
        };
        let mut last = Instant::now();
        let mut n = 0u64;
        let mut gpu = Gpu::new();
        loop {
            n += 1;
            let battery = battery();
            // Battery saver: refresh half as often when unplugged.
            let on_battery = matches!(battery, Some((_, false)));
            std::thread::sleep(Duration::from_secs(if on_battery { 2 } else { 1 }));
            sys.refresh_cpu_usage();
            sys.refresh_memory();
            nets.refresh(true);
            if n.is_multiple_of(30) {
                disks.refresh(true);
            }
            let dt = last.elapsed().as_secs_f64().max(0.1);
            last = Instant::now();
            let (rx, tx) = nets.iter().fold((0, 0), |(a, b), (_, d)| (a + d.received(), b + d.transmitted()));
            let system_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()) + "\\";
            let (disk_total, disk_used) = (&disks)
                .into_iter()
                .find(|d| d.mount_point().as_os_str().eq_ignore_ascii_case(&system_drive))
                .map_or((0, 0), |d| (d.total_space(), d.total_space().saturating_sub(d.available_space())));
            let mut drives: Vec<_> = (&disks)
                .into_iter()
                .filter(|d| d.total_space() > 0)
                .map(|d| (d.mount_point().display().to_string(), d.total_space().saturating_sub(d.available_space()), d.total_space()))
                .collect();
            drives.sort();
            drives.dedup_by(|a, b| a.0 == b.0);
            *shared.lock().unwrap() = Stats {
                gpu: gpu.as_mut().and_then(Gpu::read),
                drives,
                cpu: sys.global_cpu_usage(),
                mem_used: sys.used_memory(),
                mem_total: sys.total_memory(),
                disk_used,
                disk_total,
                down: (rx as f64 / dt) as u64,
                up: (tx as f64 / dt) as u64,
                battery,
            };
            if n.is_multiple_of(30) {
                // The counter's list of GPU users is fixed when it is made. Remake it after the read,
                // so the new one has a full second of samples before its first read.
                gpu = Gpu::new();
            }
        }
    });
    out
}

/// GPU load from the Windows performance counters Task Manager uses: the 3D engines' use, summed.
struct Gpu {
    query: isize,
    counter: isize,
}

impl Gpu {
    fn new() -> Option<Self> {
        use windows::Win32::System::Performance::{PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhOpenQueryW};
        let (mut query, mut counter) = (Default::default(), Default::default());
        unsafe {
            if PdhOpenQueryW(windows::core::PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }
            if PdhAddEnglishCounterW(query, windows::core::w!(r"\GPU Engine(*engtype_3D)\Utilization Percentage"), 0, &mut counter) != 0 {
                PdhCloseQuery(query);
                return None;
            }
            PdhCollectQueryData(query); // rates need two samples; the first is taken here
        }
        Some(Self { query: query.0 as isize, counter: counter.0 as isize })
    }

    fn read(&mut self) -> Option<f32> {
        use windows::Win32::System::Performance::{PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PdhCollectQueryData, PdhGetFormattedCounterArrayW};
        let (query, counter) = (PDH_HQUERY(self.query as _), PDH_HCOUNTER(self.counter as _));
        unsafe {
            if PdhCollectQueryData(query) != 0 {
                return None;
            }
            let (mut size, mut n) = (0u32, 0u32);
            PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut n, None);
            if size == 0 {
                return Some(0.0);
            }
            // u64s keep the items 8-byte aligned.
            let mut buf = vec![0u64; (size as usize).div_ceil(8)];
            let items = buf.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut n, Some(items)) != 0 {
                return None;
            }
            let sum: f64 = (0..n as usize).map(|i| (*items.add(i)).FmtValue.Anonymous.doubleValue).sum();
            Some((sum as f32).clamp(0.0, 100.0))
        }
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Performance::PdhCloseQuery(windows::Win32::System::Performance::PDH_HQUERY(self.query as _)) };
    }
}

pub fn battery() -> Option<(u8, bool)> {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut p = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut p) }.ok()?;
    // 128 = no system battery, 255 = unknown percentage
    if p.BatteryFlag & 128 != 0 || p.BatteryLifePercent > 100 {
        return None;
    }
    Some((p.BatteryLifePercent, p.ACLineStatus == 1))
}

pub fn human(bytes: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 { format!("{bytes} B") } else { format!("{v:.1} {}", U[i]) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn human_sizes() {
        assert_eq!(super::human(512), "512 B");
        assert_eq!(super::human(1536), "1.5 KB");
        assert_eq!(super::human(3 * 1024 * 1024 * 1024), "3.0 GB");
    }
}
