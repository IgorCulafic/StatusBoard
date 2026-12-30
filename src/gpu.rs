//! GPU load: totals from NVML, per-process shares from Windows performance
//! counters (the same source Task Manager uses).

use nvml_wrapper::Nvml;
use nvml_wrapper::enum_wrappers::device::TemperatureSensor;
use std::collections::HashMap;
use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};
use windows::core::{PCWSTR, w};

#[derive(Default)]
pub struct Totals {
    pub load: Option<f32>,
    pub vram_used: u64,
    pub vram_total: u64,
    pub temp: Option<u32>,
}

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
        let mut t = Totals::default();
        let Some(dev) = self.nvml.as_ref().and_then(|n| n.device_by_index(0).ok()) else {
            return t;
        };
        t.load = dev.utilization_rates().ok().map(|u| u.gpu as f32);
        if let Ok(m) = dev.memory_info() {
            t.vram_used = m.used;
            t.vram_total = m.total;
        }
        t.temp = dev.temperature(TemperatureSensor::Gpu).ok();
        t
    }

    /// Per process: percent of the GPU used (its busiest engine type) and bytes
    /// of video memory held.
    pub fn per_process(&self) -> (HashMap<u32, f32>, HashMap<u32, u64>) {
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
