//! CPU temperature. Windows does not give it to ordinary programs, so there it
//! is read from a monitoring tool that is already running: MSI Afterburner or
//! Core Temp (shared memory), HWiNFO ("gadget" registry values) or
//! LibreHardwareMonitor (its web server). Linux and macOS hand it out freely.

pub use imp::cpu;

fn sane(t: f32) -> Option<f32> {
    (t > 0.0 && t < 150.0).then_some(t)
}

#[cfg(windows)]
mod imp {
    use super::sane;
    use serde_json::Value;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Memory::{
        FILE_MAP_READ, MEMORY_BASIC_INFORMATION, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, VirtualQuery,
    };
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::{PCWSTR, w};

    /// Degrees Celsius. `running` says whether a program is running, by the
    /// start of its name: HWiNFO leaves its last values in the registry after it
    /// closes, and there is no use knocking on a web server that is not there.
    pub fn cpu(running: &dyn Fn(&str) -> bool) -> Option<f32> {
        shared("MAHMSharedMemory")
            .and_then(|b| parse_afterburner(&b))
            .or_else(|| {
                let map = shared("CoreTempMappingObjectEx").or_else(|| shared("CoreTempMappingObject"));
                map.and_then(|b| parse_core_temp(&b))
            })
            .or_else(|| running("hwinfo").then(hwinfo).flatten())
            .or_else(|| running("librehardwaremonitor").then(libre).flatten())
    }

    fn celsius(t: f32, fahrenheit: bool) -> Option<f32> {
        sane(if fahrenheit { (t - 32.0) * 5.0 / 9.0 } else { t })
    }

    /// A copy of another program's shared memory. Copied out, because its owner
    /// rewrites it while we look.
    fn shared(name: &str) -> Option<Vec<u8>> {
        let name = crate::wide(name);
        unsafe {
            let map = OpenFileMappingW(FILE_MAP_READ.0, false, PCWSTR(name.as_ptr())).ok()?;
            let view = MapViewOfFile(map, FILE_MAP_READ, 0, 0, 0);
            let mut copy = None;
            if !view.Value.is_null() {
                let mut info = MEMORY_BASIC_INFORMATION::default();
                if VirtualQuery(Some(view.Value), &mut info, size_of_val(&info)) != 0 {
                    let mut bytes = vec![0u8; info.RegionSize.min(1 << 20)];
                    std::ptr::copy_nonoverlapping(view.Value as *const u8, bytes.as_mut_ptr(), bytes.len());
                    copy = Some(bytes);
                }
                let _ = UnmapViewOfFile(view);
            }
            let _ = CloseHandle(map);
            copy
        }
    }

    fn word(b: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
    }

    fn float(b: &[u8], at: usize) -> Option<f32> {
        word(b, at).map(f32::from_bits)
    }

    /// Layout from Afterburner's MAHMSharedMemory.h: a header, then fixed-size
    /// entries of five 260-byte strings (name, units, ...) followed by the value.
    fn parse_afterburner(b: &[u8]) -> Option<f32> {
        const TEXT: usize = 260;
        const DATA: usize = 5 * TEXT;
        if word(b, 0)? != 0x4D41_484D {
            return None;
        }
        let header = word(b, 8)? as usize;
        let count = word(b, 12)? as usize;
        let size = word(b, 16)? as usize;
        if size < DATA + 4 {
            return None;
        }
        (0..count.min(1024)).find_map(|i| {
            let entry = b.get(header.checked_add(i.checked_mul(size)?)?..)?.get(..size)?;
            let text = |at: usize| entry[at..at + TEXT].split(|&c| c == 0).next().unwrap_or_default();
            if !text(0).eq_ignore_ascii_case(b"CPU temperature") {
                return None;
            }
            celsius(float(entry, DATA)?, text(TEXT).ends_with(b"F"))
        })
    }

    /// `CoreTempSharedData` from Core Temp's developer page: the hottest core.
    fn parse_core_temp(b: &[u8]) -> Option<f32> {
        const TJ_MAX: usize = 256 * 4;
        const CORES: usize = TJ_MAX + 128 * 4;
        const TEMPS: usize = CORES + 2 * 4;
        const FAHRENHEIT: usize = TEMPS + 256 * 4 + 4 * 4 + 100;
        let cores = word(b, CORES)? as usize;
        let chips = word(b, CORES + 4)? as usize;
        let fahrenheit = *b.get(FAHRENHEIT)? != 0;
        // Some chips only say how far each core is from its limit.
        let below_limit = *b.get(FAHRENHEIT + 1)? != 0;
        (0..cores.saturating_mul(chips).min(256))
            .filter_map(|i| {
                let mut t = float(b, TEMPS + i * 4)?;
                if below_limit {
                    t = word(b, TJ_MAX + (i / cores).min(127) * 4)? as f32 - t;
                }
                celsius(t, fahrenheit)
            })
            .max_by(f32::total_cmp)
    }

    /// "45.0 °C", in either scale and with either decimal mark.
    fn reading(value: &str) -> Option<f32> {
        let (number, unit) = value.split_once('°')?;
        let number: f32 = number.trim().replace(',', ".").parse().ok()?;
        celsius(number, unit.trim_start().starts_with('F'))
    }

    fn hwinfo_value(name: &str) -> Option<String> {
        let name = crate::wide(name);
        let mut buf = [0u16; 256];
        let mut size = size_of_val(&buf) as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                w!(r"Software\HWiNFO64\VSB"),
                PCWSTR(name.as_ptr()),
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        if status.is_err() {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }

    fn hwinfo() -> Option<f32> {
        let rows: Vec<(String, String)> = (0..256)
            .filter_map(|i| Some((hwinfo_value(&format!("Label{i}"))?, hwinfo_value(&format!("Value{i}"))?)))
            .collect();
        pick(&rows)
    }

    /// LibreHardwareMonitor, once its remote web server is switched on.
    fn libre() -> Option<f32> {
        let mut rows = Vec::new();
        libre_rows(&crate::services::get(8085, "/data.json")?, &mut rows);
        pick(&rows)
    }

    /// Every temperature of a processor in the sensor tree, as (label, value).
    fn libre_rows(node: &Value, rows: &mut Vec<(String, String)>) {
        let id = node["SensorId"].as_str().unwrap_or_default();
        let processor = id.split('/').nth(1).is_some_and(|kind| kind.ends_with("cpu"));
        let label = node["Text"].as_str().unwrap_or_default();
        // "Distance to TjMax" counts downwards, so it is not a temperature.
        if processor && node["Type"] == "Temperature" && !label.contains("Distance") {
            let value = node["Value"].as_str().unwrap_or_default();
            // Named so that the fallback below can tell it is the processor's.
            let label = if PREFERRED.iter().any(|p| label.eq_ignore_ascii_case(p)) {
                label.to_string()
            } else {
                format!("CPU {label}")
            };
            rows.push((label, value.to_string()));
        }
        for child in node["Children"].as_array().into_iter().flatten() {
            libre_rows(child, rows);
        }
    }

    /// Best first: the whole-chip reading, then the hottest core.
    const PREFERRED: [&str; 6] =
        ["cpu package", "cpu (tctl/tdie)", "core (tctl/tdie)", "cpu die (average)", "core max", "cpu"];

    /// Choose the CPU temperature among sensors given as (label, "45.0 °C").
    fn pick(rows: &[(String, String)]) -> Option<f32> {
        PREFERRED
            .iter()
            .find_map(|wanted| {
                rows.iter().filter(|(l, _)| l.trim().eq_ignore_ascii_case(wanted)).find_map(|(_, v)| reading(v))
            })
            .or_else(|| rows.iter().filter(|(l, _)| l.to_lowercase().contains("cpu")).find_map(|(_, v)| reading(v)))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn put(b: &mut [u8], at: usize, v: [u8; 4]) {
            b[at..at + 4].copy_from_slice(&v);
        }

        fn afterburner(entries: &[(&str, &str, f32)]) -> Vec<u8> {
            let (header, size) = (32usize, 1324usize);
            let mut b = vec![0u8; header + size * entries.len()];
            for (at, v) in [(0, 0x4D41_484D), (4, 0x0002_0000), (8, header), (12, entries.len()), (16, size)] {
                put(&mut b, at, (v as u32).to_le_bytes());
            }
            for (i, (name, units, value)) in entries.iter().enumerate() {
                let e = header + i * size;
                b[e..e + name.len()].copy_from_slice(name.as_bytes());
                b[e + 260..e + 260 + units.len()].copy_from_slice(units.as_bytes());
                put(&mut b, e + 1300, value.to_le_bytes());
            }
            b
        }

        #[test]
        fn afterburner_entry() {
            let b = afterburner(&[("GPU temperature", "C", 40.0), ("CPU temperature", "C", 61.0)]);
            assert_eq!(parse_afterburner(&b), Some(61.0));
            assert_eq!(parse_afterburner(&afterburner(&[("CPU temperature", "C", f32::MAX)])), None);
            assert_eq!(parse_afterburner(&b[..100]), None);
        }

        #[test]
        fn core_temp_gives_the_hottest_core() {
            let mut b = vec![0u8; 4096];
            put(&mut b, 1024, 100u32.to_le_bytes());
            put(&mut b, 1536, 2u32.to_le_bytes());
            put(&mut b, 1540, 1u32.to_le_bytes());
            put(&mut b, 1544, 51.0f32.to_le_bytes());
            put(&mut b, 1548, 63.0f32.to_le_bytes());
            assert_eq!(parse_core_temp(&b), Some(63.0));
            // As distances from a limit of 100, the same numbers mean 49 and 37.
            b[2685] = 1;
            assert_eq!(parse_core_temp(&b), Some(49.0));
            assert_eq!(parse_core_temp(&b[..2000]), None);
        }

        #[test]
        fn hwinfo_prefers_the_package_reading() {
            let row = |l: &str, v: &str| (l.to_string(), v.to_string());
            let rows = [row("CPU Package Power", "65.0 W"), row("Core Max", "71 °C"), row("CPU Package", "68,0 °C")];
            assert_eq!(pick(&rows), Some(68.0));
            assert_eq!(pick(&rows[..1]), None);
        }

        #[test]
        fn libre_hardware_monitor_tree() {
            let sensor = |text: &str, id: &str, value: &str| {
                serde_json::json!({"Text": text, "SensorId": id, "Type": "Temperature", "Value": value, "Children": []})
            };
            let tree = serde_json::json!({"Text": "Sensor", "Children": [
                sensor("GPU Core", "/gpu-nvidia/0/temperature/0", "33.0 °C"),
                sensor("CCD1 (Tdie)", "/amdcpu/0/temperature/3", "48.0 °C"),
                sensor("Core (Tctl/Tdie)", "/amdcpu/0/temperature/2", "57.5 °C"),
            ]});
            let mut rows = Vec::new();
            libre_rows(&tree, &mut rows);
            assert_eq!(rows.len(), 2);
            assert_eq!(pick(&rows), Some(57.5));
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::sane;
    use std::fs;

    pub fn cpu(_: &dyn Fn(&str) -> bool) -> Option<f32> {
        hwmon().or_else(zones)
    }

    /// Millidegrees, as the kernel writes them.
    fn degrees(path: std::path::PathBuf) -> Option<f32> {
        sane(fs::read_to_string(path).ok()?.trim().parse::<f32>().ok()? / 1000.0)
    }

    /// The processor's own sensor driver: the whole-chip reading, else its hottest.
    fn hwmon() -> Option<f32> {
        const DRIVERS: [&str; 5] = ["coretemp", "k10temp", "zenpower", "cpu_thermal", "soc_thermal"];
        for chip in fs::read_dir("/sys/class/hwmon").ok()?.flatten().map(|e| e.path()) {
            let name = fs::read_to_string(chip.join("name")).unwrap_or_default();
            if !DRIVERS.contains(&name.trim()) {
                continue;
            }
            let mut hottest = None;
            for i in 1..64 {
                let Some(t) = degrees(chip.join(format!("temp{i}_input"))) else { continue };
                let label = fs::read_to_string(chip.join(format!("temp{i}_label"))).unwrap_or_default();
                if label.starts_with("Package") || label.starts_with("Tctl") {
                    return Some(t);
                }
                hottest = Some(t.max(hottest.unwrap_or(0.0)));
            }
            if hottest.is_some() {
                return hottest;
            }
        }
        None
    }

    /// Boards such as the Raspberry Pi list it as a thermal zone.
    fn zones() -> Option<f32> {
        let zones = fs::read_dir("/sys/class/thermal").ok()?.flatten().map(|e| e.path());
        zones
            .filter(|z| {
                let kind = fs::read_to_string(z.join("type")).unwrap_or_default().to_lowercase();
                ["cpu", "x86_pkg_temp", "soc"].iter().any(|k| kind.contains(k))
            })
            .find_map(|z| degrees(z.join("temp")))
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::sane;
    use std::cell::RefCell;
    use sysinfo::Components;

    pub fn cpu(_: &dyn Fn(&str) -> bool) -> Option<f32> {
        thread_local!(static SENSORS: RefCell<Option<Components>> = const { RefCell::new(None) });
        SENSORS.with_borrow_mut(|sensors| {
            let sensors = sensors.get_or_insert_with(Components::new_with_refreshed_list);
            sensors.refresh(false);
            sensors
                .iter()
                // Apple silicon calls the die sensors "tdie", Intel Macs say "CPU".
                .filter(|c| c.label().contains("tdie") || c.label().contains("CPU"))
                .filter_map(|c| sane(c.temperature()?))
                .max_by(f32::total_cmp)
        })
    }
}
