//! Graphics card readings shown on the dashboard and in the tray menu: name, memory, load.
//!
//! - Windows, every card: the system's performance counters, the ones Task Manager shows, through
//!   the English counter names (they are translated on a French Windows). No program is launched:
//!   some drivers (anti-cheats) keep every finished process in memory, so running `nvidia-smi`
//!   every few seconds slowly filled the RAM.
//! - NVIDIA on Linux: `nvidia-smi`.
//! - AMD on Linux: the `amdgpu` driver files in `/sys/class/drm`.
//!
//! Readings are informative only: pausing the AI never depends on them.

use serde::Serialize;
#[cfg(not(windows))]
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Gpu {
    pub name: String,
    pub vram_used_mb: u64,
    pub vram_total_mb: u64,
    pub load_pct: u64,
}

/// Set once `nvidia-smi` turns out not to be installed, so it is not launched every few seconds.
#[cfg(not(windows))]
static NO_NVIDIA_SMI: AtomicBool = AtomicBool::new(false);

/// Reads the main graphics card. Called from the watcher thread only.
pub fn read() -> Option<Gpu> {
    #[cfg(not(windows))]
    if let Some(gpu) = nvidia() {
        return Some(gpu);
    }
    platform::read()
}

#[cfg(not(windows))]
fn nvidia() -> Option<Gpu> {
    if NO_NVIDIA_SMI.load(Ordering::Relaxed) {
        return None;
    }
    let out = match crate::system::command("nvidia-smi")
        .args([
            "--query-gpu=name,memory.used,memory.total,utilization.gpu",
            "--format=csv,noheader,nounits",
        ])
        .output()
    {
        Ok(out) => out,
        Err(e) => {
            if e.kind() == std::io::ErrorKind::NotFound {
                NO_NVIDIA_SMI.store(true, Ordering::Relaxed);
            }
            return None;
        }
    };
    if !out.status.success() {
        return None;
    }
    parse_nvidia_smi(&String::from_utf8_lossy(&out.stdout))
}

/// One card per line; the one with the most memory is the one games and the AI use.
#[cfg_attr(windows, allow(dead_code))]
fn parse_nvidia_smi(text: &str) -> Option<Gpu> {
    text.lines()
        .filter_map(|line| {
            let c: Vec<&str> = line.split(',').map(str::trim).collect();
            if c.len() < 4 {
                return None;
            }
            Some(Gpu {
                name: c[0].to_string(),
                vram_used_mb: c[1].parse().ok()?,
                vram_total_mb: c[2].parse().ok()?,
                load_pct: c[3].parse().unwrap_or(0),
            })
        })
        .max_by_key(|g| g.vram_total_mb)
}

// --- Windows: DXGI for the card, performance counters for memory and load -------------------

/// Name used by the performance counters for an adapter: `luid_0x00000000_0x0000D1B5`.
#[cfg_attr(not(windows), allow(dead_code))]
fn luid_name(high: i32, low: u32) -> String {
    format!("luid_0x{:08X}_0x{low:08X}", high as u32)
}

/// Load of one adapter from the `GPU Engine` counters (one value per process and engine):
/// values are added per engine, and the busiest engine gives the load, like Task Manager.
#[cfg_attr(not(windows), allow(dead_code))]
fn engine_load(items: &[(String, f64)], luid: &str) -> u64 {
    let mut per_engine = std::collections::HashMap::<&str, f64>::new();
    for (name, value) in items {
        // pid_1234_luid_0x00000000_0x0000D1B5_phys_0_eng_3_engtype_3D
        let Some(start) = name.find("luid_") else {
            continue;
        };
        let rest = &name[start..];
        if !rest.starts_with(luid) {
            continue;
        }
        let engine = rest.split("_engtype_").next().unwrap_or(rest);
        *per_engine.entry(engine).or_default() += value;
    }
    let max = per_engine.values().copied().fold(0.0, f64::max);
    max.clamp(0.0, 100.0).round() as u64
}

/// Memory used by one adapter, in bytes, from the `GPU Adapter Memory` counters.
#[cfg_attr(not(windows), allow(dead_code))]
fn adapter_memory(items: &[(String, f64)], luid: &str) -> f64 {
    items
        .iter()
        .filter(|(name, _)| name.starts_with(luid))
        .map(|(_, v)| *v)
        .sum()
}

#[cfg(windows)]
mod platform {
    use super::{adapter_memory, engine_load, luid_name, Gpu};
    use std::cell::RefCell;
    use windows::core::{w, PCWSTR};
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
    };
    use windows::Win32::System::Performance::{
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
        PdhOpenQueryW, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE,
        PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
    };

    /// Below this much dedicated memory, the card is integrated and works from system memory.
    const INTEGRATED_BELOW: u64 = 1 << 30;

    struct Adapter {
        name: String,
        luid: String,
        total_mb: u64,
        integrated: bool,
    }

    /// The hardware adapter with the most dedicated memory.
    fn main_adapter() -> Option<Adapter> {
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
        let mut best: Option<(u64, Adapter)> = None;
        for i in 0u32.. {
            let Ok(adapter) = (unsafe { factory.EnumAdapters1(i) }) else {
                break;
            };
            let Ok(d) = (unsafe { adapter.GetDesc1() }) else {
                continue;
            };
            if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let dedicated = d.DedicatedVideoMemory as u64;
            let integrated = dedicated < INTEGRATED_BELOW;
            let total = if integrated {
                d.SharedSystemMemory as u64
            } else {
                dedicated
            };
            let len = d
                .Description
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(d.Description.len());
            let a = Adapter {
                name: String::from_utf16_lossy(&d.Description[..len])
                    .trim()
                    .to_string(),
                luid: luid_name(d.AdapterLuid.HighPart, d.AdapterLuid.LowPart),
                total_mb: total / 1_048_576,
                integrated,
            };
            if best.as_ref().is_none_or(|(b, _)| dedicated > *b) {
                best = Some((dedicated, a));
            }
        }
        best.map(|(_, a)| a)
    }

    struct Reader {
        query: PDH_HQUERY,
        dedicated: PDH_HCOUNTER,
        shared: PDH_HCOUNTER,
        engines: PDH_HCOUNTER,
        adapter: Adapter,
    }

    impl Drop for Reader {
        fn drop(&mut self) {
            unsafe {
                PdhCloseQuery(self.query);
            }
        }
    }

    impl Reader {
        fn new() -> Option<Self> {
            let adapter = main_adapter()?;
            let mut query = PDH_HQUERY(std::ptr::null_mut());
            if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) } != 0 {
                return None;
            }
            let add = |path: PCWSTR| {
                let mut c = PDH_HCOUNTER(std::ptr::null_mut());
                (unsafe { PdhAddEnglishCounterW(query, path, 0, &mut c) } == 0).then_some(c)
            };
            let counters = (
                add(w!(r"\GPU Adapter Memory(*)\Dedicated Usage")),
                add(w!(r"\GPU Adapter Memory(*)\Shared Usage")),
                add(w!(r"\GPU Engine(*)\Utilization Percentage")),
            );
            let (Some(dedicated), Some(shared), Some(engines)) = counters else {
                unsafe {
                    PdhCloseQuery(query);
                }
                return None;
            };
            // Load is a rate: it needs a first sample to compare the next one with.
            unsafe {
                PdhCollectQueryData(query);
            }
            Some(Self {
                query,
                dedicated,
                shared,
                engines,
                adapter,
            })
        }

        fn read(&self) -> Option<Gpu> {
            if unsafe { PdhCollectQueryData(self.query) } != 0 {
                return None;
            }
            let a = &self.adapter;
            let memory = values(if a.integrated {
                self.shared
            } else {
                self.dedicated
            });
            // The adapter gets a new identifier when its driver restarts: look it up again.
            if !memory.iter().any(|(name, _)| name.starts_with(&a.luid)) {
                return None;
            }
            Some(Gpu {
                name: a.name.clone(),
                vram_used_mb: (adapter_memory(&memory, &a.luid) / 1_048_576.0) as u64,
                vram_total_mb: a.total_mb,
                load_pct: engine_load(&values(self.engines), &a.luid),
            })
        }
    }

    /// Every instance of a wildcard counter, with its value.
    fn values(counter: PDH_HCOUNTER) -> Vec<(String, f64)> {
        let (mut size, mut count) = (0u32, 0u32);
        let r = unsafe {
            PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None)
        };
        if r != PDH_MORE_DATA || size == 0 {
            return vec![];
        }
        // u64 storage keeps the items (pointer + f64) aligned; the names follow them.
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        let items = buf.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let r = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                Some(items),
            )
        };
        if r != 0 {
            return vec![];
        }
        let items = unsafe { std::slice::from_raw_parts(items, count as usize) };
        items
            .iter()
            .filter(|i| i.FmtValue.CStatus == PDH_CSTATUS_VALID_DATA)
            .map(|i| {
                (
                    unsafe { i.szName.to_string() }.unwrap_or_default(),
                    unsafe { i.FmtValue.Anonymous.doubleValue },
                )
            })
            .collect()
    }

    thread_local! {
        /// Kept open between readings; opened again after a failed one.
        static READER: RefCell<Option<Reader>> = const { RefCell::new(None) };
    }

    pub fn read() -> Option<Gpu> {
        READER.with(|r| {
            let mut reader = r.borrow_mut();
            if reader.is_none() {
                *reader = Reader::new();
            }
            let gpu = reader.as_ref()?.read();
            if gpu.is_none() {
                *reader = None;
            }
            gpu
        })
    }
}

// --- Linux: amdgpu driver files ---------------------------------------------------------------

/// Device name from a `pci.ids` database: `Navi 31 [Radeon RX 7900 XT/7900 XTX]` gives the
/// marketing name between brackets when there is one.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn pci_name(ids: &str, vendor: &str, device: &str) -> Option<String> {
    let (vendor, device) = (format!("{vendor} "), format!("{device} "));
    let mut in_vendor = false;
    for line in ids.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        if !line.starts_with('\t') {
            if in_vendor {
                return None;
            }
            in_vendor = line.to_lowercase().starts_with(&vendor);
        } else if in_vendor && !line.starts_with("\t\t") {
            let l = line.trim_start();
            if l.to_lowercase().starts_with(&device) {
                let name = l[device.len()..].trim();
                let short = name
                    .split_once('[')
                    .and_then(|(_, r)| r.split_once(']'))
                    .map(|(inside, _)| inside.trim())
                    .unwrap_or(name);
                return Some(short.to_string());
            }
        }
    }
    None
}

#[cfg(target_os = "linux")]
mod platform {
    use super::{pci_name, Gpu};
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    static NAMES: Mutex<Option<HashMap<PathBuf, String>>> = Mutex::new(None);

    fn id(dev: &Path, file: &str) -> String {
        std::fs::read_to_string(dev.join(file))
            .unwrap_or_default()
            .trim()
            .trim_start_matches("0x")
            .to_lowercase()
    }

    fn lookup_name(dev: &Path) -> String {
        let (vendor, device) = (id(dev, "vendor"), id(dev, "device"));
        let brand = match vendor.as_str() {
            "1002" => "AMD",
            "8086" => "Intel",
            "10de" => "NVIDIA",
            _ => "GPU",
        };
        let name = [
            "/usr/share/hwdata/pci.ids",
            "/usr/share/misc/pci.ids",
            "/usr/share/pci.ids",
        ]
        .iter()
        .find_map(|p| pci_name(&std::fs::read_to_string(p).ok()?, &vendor, &device));
        match name {
            Some(n) if n.starts_with(brand) => n,
            Some(n) => format!("{brand} {n}"),
            None => format!("{brand} ({vendor}:{device})"),
        }
    }

    /// The pci.ids file is large: each card's name is looked up once.
    fn name(dev: &Path) -> String {
        let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
        names
            .get_or_insert_with(HashMap::new)
            .entry(dev.to_path_buf())
            .or_insert_with(|| lookup_name(dev))
            .clone()
    }

    pub fn read() -> Option<Gpu> {
        let mut best: Option<Gpu> = None;
        for entry in std::fs::read_dir("/sys/class/drm").ok()?.flatten() {
            let file = entry.file_name();
            let file = file.to_string_lossy();
            // card0, card1… but not the connectors (card0-HDMI-A-1)
            if !file.starts_with("card") || file.contains('-') {
                continue;
            }
            let dev = entry.path().join("device");
            let num = |f: &str| -> Option<u64> {
                std::fs::read_to_string(dev.join(f))
                    .ok()?
                    .trim()
                    .parse()
                    .ok()
            };
            let (Some(used), Some(total)) = (num("mem_info_vram_used"), num("mem_info_vram_total"))
            else {
                continue;
            };
            let g = Gpu {
                name: name(&dev),
                vram_used_mb: used / 1_048_576,
                vram_total_mb: total / 1_048_576,
                load_pct: num("gpu_busy_percent").unwrap_or(0).min(100),
            };
            if best
                .as_ref()
                .is_none_or(|b| g.vram_total_mb > b.vram_total_mb)
            {
                best = Some(g);
            }
        }
        best
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    pub fn read() -> Option<super::Gpu> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs a real graphics card: `cargo test -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn read_this_machine() {
        for _ in 0..3 {
            let g = read().expect("no reading");
            println!("{g:?}");
            assert!(g.vram_total_mb > 0 && g.vram_used_mb <= g.vram_total_mb);
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }

    #[test]
    fn nvidia_smi() {
        let g = parse_nvidia_smi("NVIDIA GeForce RTX 5080, 1234, 16303, 7\n").unwrap();
        assert_eq!(g.name, "NVIDIA GeForce RTX 5080");
        assert_eq!(g.vram_used_mb, 1234);
        assert_eq!(g.vram_total_mb, 16303);
        assert_eq!(g.load_pct, 7);
        assert!(parse_nvidia_smi("").is_none());
    }

    #[test]
    fn nvidia_smi_picks_the_biggest_card() {
        let g =
            parse_nvidia_smi("NVIDIA T400, 10, 2048, 0\nNVIDIA GeForce RTX 4090, 900, 24564, 12\n")
                .unwrap();
        assert_eq!(g.name, "NVIDIA GeForce RTX 4090");
    }

    #[test]
    fn windows_counter_names() {
        let luid = luid_name(0, 0xD1B5);
        assert_eq!(luid, "luid_0x00000000_0x0000D1B5");
        let engines = vec![
            (format!("pid_10_{luid}_phys_0_eng_0_engtype_3D"), 30.0),
            (format!("pid_20_{luid}_phys_0_eng_0_engtype_3D"), 25.0),
            (
                format!("pid_20_{luid}_phys_0_eng_3_engtype_VideoDecode"),
                70.0,
            ),
            (
                "pid_30_luid_0x00000000_0x0000AAAA_phys_0_eng_0_engtype_3D".into(),
                99.0,
            ),
        ];
        // 3D engine: 30 + 25 = 55; video engine: 70; the other card is ignored
        assert_eq!(engine_load(&engines, &luid), 70);
        assert_eq!(engine_load(&[], &luid), 0);
        let memory = vec![
            (format!("{luid}_phys_0"), 2.0 * 1_048_576.0),
            ("luid_0x00000000_0x0000AAAA_phys_0".into(), 5.0),
        ];
        assert_eq!(adapter_memory(&memory, &luid), 2.0 * 1_048_576.0);
    }

    #[test]
    fn pci_ids() {
        let ids = "# comment\n\
                   1002  Advanced Micro Devices, Inc. [AMD/ATI]\n\
                   \t73bf  Navi 21 [Radeon RX 6800/6800 XT / 6900 XT]\n\
                   \t\t1002 0e3a  Radeon RX 6900 XT\n\
                   \t744c  Navi 31 [Radeon RX 7900 XT/7900 XTX]\n\
                   \t7480  Navi 33\n\
                   10de  NVIDIA Corporation\n\
                   \t744c  Not this one\n";
        assert_eq!(
            pci_name(ids, "1002", "744c").as_deref(),
            Some("Radeon RX 7900 XT/7900 XTX")
        );
        assert_eq!(pci_name(ids, "1002", "7480").as_deref(), Some("Navi 33"));
        assert_eq!(pci_name(ids, "1002", "ffff"), None);
        assert_eq!(pci_name(ids, "8086", "744c"), None);
    }
}
