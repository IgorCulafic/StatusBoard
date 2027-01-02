//! GPU load: totals and, where the system can say, each process's share.
//! Windows has per-process figures for every make in its performance counters
//! (the same source Task Manager uses). Linux gets them from NVIDIA's library,
//! and totals only for AMD. macOS gives the total load.

use std::collections::HashMap;

pub use imp::Gpu;

#[derive(Default)]
pub struct Totals {
    pub load: Option<f32>,
    pub vram_used: u64,
    pub vram_total: u64,
    pub temp: Option<u32>,
    pub watts: Option<f32>,
}

/// Per process: percent of the GPU used and bytes of video memory held.
pub type PerProcess = (HashMap<u32, f32>, HashMap<u32, u64>);

#[cfg(any(windows, target_os = "linux"))]
mod nvidia {
    use super::Totals;
    use nvml_wrapper::Nvml;
    use nvml_wrapper::enum_wrappers::device::TemperatureSensor;

    pub fn totals(nvml: &Nvml) -> Option<Totals> {
        let dev = nvml.device_by_index(0).ok()?;
        let mut t = Totals { load: dev.utilization_rates().ok().map(|u| u.gpu as f32), ..Totals::default() };
        if let Ok(m) = dev.memory_info() {
            t.vram_used = m.used;
            t.vram_total = m.total;
        }
        t.watts = dev.power_usage().ok().map(|milli| milli as f32 / 1000.0);
        t.temp = dev.temperature(TemperatureSensor::Gpu).ok();
        Some(t)
    }
}

#[cfg(windows)]
mod imp {
    use super::{HashMap, PerProcess, Totals, nvidia};
    use nvml_wrapper::Nvml;
    use windows::Win32::System::Performance::{
        PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
    };
    use windows::core::{PCWSTR, w};

    pub struct Gpu {
        nvml: Option<Nvml>,
        /// The query, engine load and dedicated memory.
        counters: Option<(PDH_HQUERY, PDH_HCOUNTER, PDH_HCOUNTER)>,
    }

    impl Gpu {
        pub fn new() -> Gpu {
            Gpu { nvml: Nvml::init().ok(), counters: open_counters() }
        }

        pub fn totals(&self) -> Totals {
            self.nvml.as_ref().and_then(nvidia::totals).unwrap_or_default()
        }

        /// A process's load is that of its busiest engine type.
        pub fn per_process(&self) -> PerProcess {
            let (mut load, mut memory) = (HashMap::new(), HashMap::new());
            let Some((query, engine_counter, memory_counter)) = self.counters else {
                return (load, memory);
            };
            if unsafe { PdhCollectQueryData(query) } != 0 {
                return (load, memory);
            }
            let mut engines: HashMap<(u32, String), f64> = HashMap::new();
            for (name, pid, value) in values(engine_counter) {
                let engine = name.split("engtype_").nth(1).unwrap_or("").to_string();
                *engines.entry((pid, engine)).or_default() += value;
            }
            for ((pid, _), v) in engines {
                let e: &mut f32 = load.entry(pid).or_default();
                *e = e.max(v.min(100.0) as f32);
            }
            for (_, pid, value) in values(memory_counter) {
                *memory.entry(pid).or_default() += value as u64;
            }
            (load, memory)
        }
    }

    /// (instance name, process id, value) for every instance of a counter.
    fn values(counter: PDH_HCOUNTER) -> Vec<(String, u32, f64)> {
        let mut out = Vec::new();
        unsafe {
            let (mut size, mut count) = (0u32, 0u32);
            if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None) != PDH_MORE_DATA {
                return out;
            }
            // u64 storage keeps the item array correctly aligned.
            let mut buf = vec![0u64; (size as usize).div_ceil(8)];
            let items = buf.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, Some(items)) != 0 {
                return out;
            }
            for item in std::slice::from_raw_parts(items, count as usize) {
                if item.FmtValue.CStatus > 1 {
                    continue;
                }
                let value = item.FmtValue.Anonymous.doubleValue;
                if value <= 0.0 {
                    continue;
                }
                let Ok(name) = item.szName.to_string() else { continue };
                let Some(pid) = name.strip_prefix("pid_").and_then(|r| r.split('_').next()?.parse().ok()) else {
                    continue;
                };
                out.push((name, pid, value));
            }
        }
        out
    }

    impl Drop for Gpu {
        fn drop(&mut self) {
            if let Some((query, ..)) = self.counters {
                unsafe { PdhCloseQuery(query) };
            }
        }
    }

    fn open_counters() -> Option<(PDH_HQUERY, PDH_HCOUNTER, PDH_HCOUNTER)> {
        unsafe {
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }
            let mut counter = PDH_HCOUNTER::default();
            if PdhAddEnglishCounterW(query, w!(r"\GPU Engine(*)\Utilization Percentage"), 0, &mut counter) != 0 {
                PdhCloseQuery(query);
                return None;
            }
            let mut memory = PDH_HCOUNTER::default();
            if PdhAddEnglishCounterW(query, w!(r"\GPU Process Memory(*)\Dedicated Usage"), 0, &mut memory) != 0 {
                PdhCloseQuery(query);
                return None;
            }
            PdhCollectQueryData(query);
            Some((query, counter, memory))
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{HashMap, PerProcess, Totals, nvidia};
    use nvml_wrapper::Nvml;
    use nvml_wrapper::enums::device::UsedGpuMemory;
    use std::fs;
    use std::path::{Path, PathBuf};

    pub struct Gpu {
        nvml: Option<Nvml>,
    }

    impl Gpu {
        pub fn new() -> Gpu {
            Gpu { nvml: Nvml::init().ok() }
        }

        pub fn totals(&self) -> Totals {
            self.nvml.as_ref().and_then(nvidia::totals).or_else(amd).unwrap_or_default()
        }

        pub fn per_process(&self) -> PerProcess {
            let (mut load, mut memory) = (HashMap::new(), HashMap::new());
            let Some(dev) = self.nvml.as_ref().and_then(|n| n.device_by_index(0).ok()) else {
                return (load, memory);
            };
            let compute = dev.running_compute_processes().unwrap_or_default();
            for p in compute.into_iter().chain(dev.running_graphics_processes().unwrap_or_default()) {
                if let UsedGpuMemory::Used(bytes) = p.used_gpu_memory {
                    let held: &mut u64 = memory.entry(p.pid).or_default();
                    *held = (*held).max(bytes);
                }
            }
            for s in dev.process_utilization_stats(None::<u64>).unwrap_or_default() {
                let busy: &mut f32 = load.entry(s.pid).or_default();
                *busy = busy.max(s.sm_util.max(s.enc_util).max(s.dec_util).min(100) as f32);
            }
            (load, memory)
        }
    }

    fn number(path: &Path) -> Option<u64> {
        fs::read_to_string(path).ok()?.trim().parse().ok()
    }

    /// AMD's driver writes its figures out as files.
    fn amd() -> Option<Totals> {
        let cards = fs::read_dir("/sys/class/drm").ok()?.flatten().map(|e| e.path().join("device"));
        let card: PathBuf = cards.into_iter().find(|d| d.join("gpu_busy_percent").is_file())?;
        let sensors: Vec<PathBuf> =
            fs::read_dir(card.join("hwmon")).ok().into_iter().flatten().flatten().map(|s| s.path()).collect();
        Some(Totals {
            load: number(&card.join("gpu_busy_percent")).map(|n| n as f32),
            vram_used: number(&card.join("mem_info_vram_used")).unwrap_or(0),
            vram_total: number(&card.join("mem_info_vram_total")).unwrap_or(0),
            temp: sensors.iter().find_map(|s| number(&s.join("temp1_input"))).map(|milli| (milli / 1000) as u32),
            watts: sensors.iter().find_map(|s| number(&s.join("power1_average"))).map(|micro| micro as f32 / 1e6),
        })
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{PerProcess, Totals};
    use std::process::Command;

    pub struct Gpu;

    impl Gpu {
        pub fn new() -> Gpu {
            Gpu
        }

        /// The graphics driver reports its load in the I/O registry.
        pub fn totals(&self) -> Totals {
            let report = Command::new("ioreg").args(["-r", "-d", "1", "-c", "IOAccelerator"]).output();
            let load = report.ok().and_then(|r| load(&String::from_utf8_lossy(&r.stdout)));
            Totals { load, ..Totals::default() }
        }

        pub fn per_process(&self) -> PerProcess {
            Default::default()
        }
    }

    fn load(report: &str) -> Option<f32> {
        let (_, after) = report.split_once("\"Device Utilization %\"=")?;
        let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().ok()
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn reads_the_accelerator_report() {
            let report = r#""PerformanceStatistics" = {"Tiler Utilization %"=3,"Device Utilization %"=42,"x"=1}"#;
            assert_eq!(super::load(report), Some(42.0));
            assert_eq!(super::load("nothing here"), None);
        }
    }
}
