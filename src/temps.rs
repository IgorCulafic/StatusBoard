//! CPU temperature. Windows does not give it to ordinary programs, so it is
//! read from a monitoring tool that is already running: MSI Afterburner's
//! shared memory, or HWiNFO's "gadget" registry values.

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Memory::{
    FILE_MAP_READ, MEMORY_BASIC_INFORMATION, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, VirtualQuery,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
use windows::core::{PCWSTR, w};

/// Degrees Celsius. `hwinfo_running` matters: HWiNFO leaves its last values in
/// the registry after it closes.
pub fn cpu(hwinfo_running: bool) -> Option<f32> {
    afterburner().or_else(|| if hwinfo_running { hwinfo() } else { None })
}

fn sane(t: f32) -> Option<f32> {
    (t > 0.0 && t < 150.0).then_some(t)
}

fn celsius(t: f32, fahrenheit: bool) -> Option<f32> {
    sane(if fahrenheit { (t - 32.0) * 5.0 / 9.0 } else { t })
}

fn afterburner() -> Option<f32> {
    unsafe {
        let map = OpenFileMappingW(FILE_MAP_READ.0, false, w!("MAHMSharedMemory")).ok()?;
        let view = MapViewOfFile(map, FILE_MAP_READ, 0, 0, 0);
        let mut found = None;
        if !view.Value.is_null() {
            let mut info = MEMORY_BASIC_INFORMATION::default();
            if VirtualQuery(Some(view.Value), &mut info, size_of_val(&info)) != 0 {
                // Copied out, because Afterburner rewrites it while we look.
                let mut copy = vec![0u8; info.RegionSize.min(1 << 20)];
                std::ptr::copy_nonoverlapping(view.Value as *const u8, copy.as_mut_ptr(), copy.len());
                found = parse_afterburner(&copy);
            }
            let _ = UnmapViewOfFile(view);
        }
        let _ = CloseHandle(map);
        found
    }
}

/// Layout from Afterburner's MAHMSharedMemory.h: a header, then fixed-size
/// entries of five 260-byte strings (name, units, ...) followed by the value.
fn parse_afterburner(b: &[u8]) -> Option<f32> {
    const TEXT: usize = 260;
    const DATA: usize = 5 * TEXT;
    let word = |at: usize| Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?));
    if word(0)? != 0x4D41_484D {
        return None;
    }
    let header = word(8)? as usize;
    let count = word(12)? as usize;
    let size = word(16)? as usize;
    if size < DATA + 4 {
        return None;
    }
    (0..count.min(1024)).find_map(|i| {
        let entry = b.get(header.checked_add(i.checked_mul(size)?)?..)?.get(..size)?;
        let text = |at: usize| entry[at..at + TEXT].split(|&c| c == 0).next().unwrap_or_default();
        if !text(0).eq_ignore_ascii_case(b"CPU temperature") {
            return None;
        }
        let value = f32::from_le_bytes(entry[DATA..DATA + 4].try_into().ok()?);
        celsius(value, text(TEXT).ends_with(b"F"))
    })
}

fn hwinfo_value(name: &str) -> Option<String> {
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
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
    pick_hwinfo(&rows)
}

/// Choose the CPU temperature among the sensors reported as (label, "45.0 °C").
fn pick_hwinfo(rows: &[(String, String)]) -> Option<f32> {
    let temp = |value: &str| {
        let (number, unit) = value.split_once('°')?;
        let number: f32 = number.trim().replace(',', ".").parse().ok()?;
        celsius(number, unit.trim_start().starts_with('F'))
    };
    // Best first: the whole-chip reading, then the hottest core.
    const LABELS: [&str; 5] = ["cpu package", "cpu (tctl/tdie)", "cpu die (average)", "core max", "cpu"];
    LABELS
        .iter()
        .find_map(|wanted| {
            rows.iter().filter(|(l, _)| l.trim().eq_ignore_ascii_case(wanted)).find_map(|(_, v)| temp(v))
        })
        .or_else(|| rows.iter().filter(|(l, _)| l.to_lowercase().contains("cpu")).find_map(|(_, v)| temp(v)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shared(entries: &[(&str, &str, f32)]) -> Vec<u8> {
        let (header, size) = (32usize, 1324usize);
        let mut b = vec![0u8; header + size * entries.len()];
        for (at, v) in [(0, 0x4D41_484D), (4, 0x0002_0000), (8, header), (12, entries.len()), (16, size)] {
            b[at..at + 4].copy_from_slice(&(v as u32).to_le_bytes());
        }
        for (i, (name, units, value)) in entries.iter().enumerate() {
            let e = header + i * size;
            b[e..e + name.len()].copy_from_slice(name.as_bytes());
            b[e + 260..e + 260 + units.len()].copy_from_slice(units.as_bytes());
            b[e + 1300..e + 1304].copy_from_slice(&value.to_le_bytes());
        }
        b
    }

    #[test]
    fn afterburner_entry() {
        let b = shared(&[("GPU temperature", "C", 40.0), ("CPU temperature", "C", 61.0)]);
        assert_eq!(parse_afterburner(&b), Some(61.0));
        assert_eq!(parse_afterburner(&shared(&[("CPU temperature", "C", f32::MAX)])), None);
        assert_eq!(parse_afterburner(&b[..100]), None);
    }

    #[test]
    fn hwinfo_prefers_the_package_reading() {
        let row = |l: &str, v: &str| (l.to_string(), v.to_string());
        let rows = [row("CPU Package Power", "65.0 W"), row("Core Max", "71 °C"), row("CPU Package", "68,0 °C")];
        assert_eq!(pick_hwinfo(&rows), Some(68.0));
        assert_eq!(pick_hwinfo(&rows[..1]), None);
    }
}
