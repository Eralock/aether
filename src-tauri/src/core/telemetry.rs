//! Moteur de télémétrie : une seule instance persistante `sysinfo` + GPU NVML/DXGI.
//! Aucun appel bloquant long ici : le ping est mesuré hors cadence via `PingCache`.
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
use nvml_wrapper::Nvml;
use serde::Serialize;
use sysinfo::{
    CpuRefreshKind, Disks, MemoryRefreshKind, Networks, ProcessRefreshKind, ProcessesToUpdate,
    RefreshKind, System,
};

use crate::core::health_score::{self, HealthInput, HealthReport};
use crate::core::ram::{
    collect_descendant_pids, is_protected_with_sets, normalize_protected_set,
};
use crate::win32::dxgi_gpu::DxgiGpu;
use crate::win32::memory;

/// Rafraîchit la liste des processus 1 tick sur N (coût CPU maîtrisé).
const PROCESS_REFRESH_EVERY: u32 = 3;
const TOP_PROCESSES: usize = 5;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CpuStats {
    pub global_percent: f32,
    pub per_core: Vec<f32>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryStats {
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub cached_bytes: Option<u64>,
    pub total_bytes: u64,
    pub used_percent: f32,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskStats {
    pub name: String,
    pub mount: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub read_bps: u64,
    pub write_bps: u64,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IoRate {
    pub read_bps: u64,
    pub write_bps: u64,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkStats {
    pub rx_bps: u64,
    pub tx_bps: u64,
    pub ping_ms: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GpuSource {
    Nvml,
    Dxgi,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuStats {
    pub source: GpuSource,
    pub name: String,
    pub load_percent: Option<f32>,
    pub vram_used_bytes: Option<u64>,
    pub vram_total_bytes: u64,
    pub temperature_c: Option<u32>,
    pub fan_percent: Option<u32>,
    pub clock_mhz: Option<u32>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
    pub memory_bytes: u64,
    pub protected: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetrySnapshot {
    pub timestamp_ms: u64,
    pub cpu: CpuStats,
    pub memory: MemoryStats,
    pub disks: Vec<DiskStats>,
    pub disk_io: IoRate,
    pub network: NetworkStats,
    pub gpu: Option<GpuStats>,
    pub health: HealthReport,
    pub top_processes: Vec<ProcessInfo>,
}

/// Dernier ping connu, mesuré sur un thread bloquant séparé (jamais dans la cadence 1 Hz).
pub struct PingCache {
    /// `u32::MAX` = aucune réponse (hors-ligne / timeout / pas encore mesuré).
    last_ms: AtomicU32,
    in_flight: AtomicBool,
}

impl PingCache {
    pub fn new() -> Self {
        Self { last_ms: AtomicU32::new(u32::MAX), in_flight: AtomicBool::new(false) }
    }

    /// Réserve une mesure. Faux si une mesure est déjà en cours (pas d'empilement).
    pub fn try_begin(&self) -> bool {
        !self.in_flight.swap(true, Ordering::AcqRel)
    }

    pub fn finish(&self, result: Option<u32>) {
        self.last_ms.store(result.unwrap_or(u32::MAX), Ordering::Relaxed);
        self.in_flight.store(false, Ordering::Release);
    }

    pub fn get(&self) -> Option<u32> {
        let value = self.last_ms.load(Ordering::Relaxed);
        (value != u32::MAX).then_some(value)
    }

    /// Oublie la dernière valeur (évite d'afficher une latence périmée au réveil).
    pub fn reset(&self) {
        self.last_ms.store(u32::MAX, Ordering::Relaxed);
    }
}

impl Default for PingCache {
    fn default() -> Self {
        Self::new()
    }
}

enum GpuBackend {
    Nvml { nvml: Box<Nvml>, name: String },
    Dxgi(DxgiGpu),
    Unavailable,
}

impl GpuBackend {
    fn detect() -> Self {
        if let Ok(nvml) = Nvml::init() {
            let name = nvml.device_by_index(0).and_then(|device| device.name());
            if let Ok(name) = name {
                return GpuBackend::Nvml { nvml: Box::new(nvml), name };
            }
        }
        DxgiGpu::open().map_or(GpuBackend::Unavailable, GpuBackend::Dxgi)
    }

    fn read(&mut self) -> Option<GpuStats> {
        match self {
            GpuBackend::Nvml { nvml, name } => {
                let device = nvml.device_by_index(0).ok()?;
                let mem = device.memory_info().ok();
                Some(GpuStats {
                    source: GpuSource::Nvml,
                    name: name.clone(),
                    load_percent: device.utilization_rates().ok().map(|u| u.gpu as f32),
                    vram_used_bytes: mem.as_ref().map(|m| m.used),
                    vram_total_bytes: mem.map_or(0, |m| m.total),
                    temperature_c: device.temperature(TemperatureSensor::Gpu).ok(),
                    fan_percent: device.fan_speed(0).ok(),
                    clock_mhz: device.clock_info(Clock::Graphics).ok(),
                })
            }
            GpuBackend::Dxgi(dxgi) => Some(GpuStats {
                source: GpuSource::Dxgi,
                name: dxgi.adapter.name.clone(),
                load_percent: None,
                vram_used_bytes: dxgi.vram_used_bytes(),
                vram_total_bytes: dxgi.adapter.vram_total_bytes,
                temperature_c: None,
                fan_percent: None,
                clock_mhz: None,
            }),
            GpuBackend::Unavailable => None,
        }
    }
}

/// Instance persistante : `System`, `Disks`, `Networks` et le backend GPU sont
/// alloués une seule fois puis rafraîchis en place à chaque tick.
pub struct TelemetryEngine {
    system: System,
    disks: Disks,
    networks: Networks,
    gpu: GpuBackend,
    last_refresh: Instant,
    tick: u32,
    top_processes: Vec<ProcessInfo>,
}

fn pct(part: u64, total: u64) -> f32 {
    if total == 0 {
        0.0
    } else {
        (part as f64 / total as f64 * 100.0) as f32
    }
}

fn per_second(bytes: u64, secs: f64) -> u64 {
    if secs <= 0.0 {
        0
    } else {
        (bytes as f64 / secs).round() as u64
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

impl TelemetryEngine {
    pub fn new() -> Self {
        let system = System::new_with_specifics(
            RefreshKind::nothing()
                .with_cpu(CpuRefreshKind::nothing().with_cpu_usage())
                .with_memory(MemoryRefreshKind::nothing().with_ram()),
        );
        Self {
            system,
            disks: Disks::new_with_refreshed_list(),
            networks: Networks::new_with_refreshed_list(),
            gpu: GpuBackend::detect(),
            last_refresh: Instant::now(),
            tick: 0,
            top_processes: Vec::new(),
        }
    }

    fn refresh_top_processes(&mut self, extra_protected: &[String]) {
        self.system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing().with_memory(),
        );
        let pid_parents: Vec<(u32, u32)> = self
            .system
            .processes()
            .iter()
            .map(|(pid, process)| (pid.as_u32(), process.parent().map_or(0, |p| p.as_u32())))
            .collect();
        let protected_pids = collect_descendant_pids(std::process::id(), &pid_parents);
        let normalized_extra = normalize_protected_set(extra_protected);

        let mut list: Vec<ProcessInfo> = self
            .system
            .processes()
            .iter()
            .filter(|(pid, _)| pid.as_u32() != 0)
            .map(|(pid, process)| {
                let raw_pid = pid.as_u32();
                let name = process.name().to_string_lossy().into_owned();
                let protected =
                    is_protected_with_sets(raw_pid, &name, &protected_pids, &normalized_extra);
                ProcessInfo {
                    pid: raw_pid,
                    name,
                    memory_bytes: process.memory(),
                    protected,
                }
            })
            .collect();
        list.sort_unstable_by_key(|p| std::cmp::Reverse(p.memory_bytes));
        list.truncate(TOP_PROCESSES);
        self.top_processes = list;
    }

    /// Rafraîchit toutes les sources en place et produit un instantané sérialisable.
    pub fn collect(&mut self, ping_ms: Option<u32>, extra_protected: &[String]) -> TelemetrySnapshot {
        let elapsed = self.last_refresh.elapsed().as_secs_f64();
        self.last_refresh = Instant::now();

        self.system.refresh_cpu_usage();
        self.system.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
        self.disks.refresh(true);
        self.networks.refresh(true);
        if self.tick % PROCESS_REFRESH_EVERY == 0 {
            self.refresh_top_processes(extra_protected);
        }
        self.tick = self.tick.wrapping_add(1);

        let cpu = CpuStats {
            global_percent: self.system.global_cpu_usage(),
            per_core: self.system.cpus().iter().map(|c| c.cpu_usage()).collect(),
        };

        let total = self.system.total_memory();
        let available = self.system.available_memory();
        let used = total.saturating_sub(available);
        let memory = MemoryStats {
            used_bytes: used,
            available_bytes: available,
            cached_bytes: memory::system_cache_bytes(),
            total_bytes: total,
            used_percent: pct(used, total),
        };

        let mut disk_io = IoRate::default();
        let disks: Vec<DiskStats> = self
            .disks
            .list()
            .iter()
            .map(|disk| {
                let usage = disk.usage();
                let read_bps = per_second(usage.read_bytes, elapsed);
                let write_bps = per_second(usage.written_bytes, elapsed);
                disk_io.read_bps = disk_io.read_bps.saturating_add(read_bps);
                disk_io.write_bps = disk_io.write_bps.saturating_add(write_bps);
                DiskStats {
                    name: disk.name().to_string_lossy().into_owned(),
                    mount: disk.mount_point().to_string_lossy().into_owned(),
                    total_bytes: disk.total_space(),
                    free_bytes: disk.available_space(),
                    read_bps,
                    write_bps,
                }
            })
            .collect();

        let (rx, tx) = self
            .networks
            .iter()
            .fold((0u64, 0u64), |(rx, tx), (_, data)| {
                (rx.saturating_add(data.received()), tx.saturating_add(data.transmitted()))
            });
        let network = NetworkStats {
            rx_bps: per_second(rx, elapsed),
            tx_bps: per_second(tx, elapsed),
            ping_ms,
        };

        let gpu = self.gpu.read();

        // Disque système (C:) en priorité, sinon le disque le plus rempli.
        let system_disk = disks
            .iter()
            .find(|d| d.mount.to_ascii_uppercase().starts_with("C:"))
            .or_else(|| {
                disks
                    .iter()
                    .min_by(|a, b| pct(a.free_bytes, a.total_bytes).total_cmp(&pct(b.free_bytes, b.total_bytes)))
            });
        let health = health_score::compute(&HealthInput {
            cpu_percent: cpu.global_percent,
            ram_percent: memory.used_percent,
            gpu_temp_c: gpu.as_ref().and_then(|g| g.temperature_c),
            disk_free_percent: system_disk
                .filter(|d| d.total_bytes > 0)
                .map(|d| pct(d.free_bytes, d.total_bytes)),
            ping_ms,
        });

        TelemetrySnapshot {
            timestamp_ms: now_ms(),
            cpu,
            memory,
            disks,
            disk_io,
            network,
            gpu,
            health,
            top_processes: self.top_processes.clone(),
        }
    }
}

impl Default for TelemetryEngine {
    fn default() -> Self {
        Self::new()
    }
}
