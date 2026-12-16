//! Fallback GPU user-mode quand NVML est indisponible (AMD, Intel, driver sans NVML).
//! - DXGI : nom de l'adaptateur matériel principal + VRAM dédiée totale + LUID.
//! - PDH  : VRAM dédiée utilisée à l'échelle du système (`\GPU Adapter Memory(*)\Dedicated Usage`),
//!   filtrée sur le LUID de l'adaptateur. Aucun pilote noyau, aucun privilège admin.
use windows::core::{w, PCWSTR};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_DESC1, DXGI_ADAPTER_FLAG_SOFTWARE,
};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_LARGE, PDH_HCOUNTER, PDH_HQUERY,
};

use super::raii::PdhQuery;

const ERROR_SUCCESS: u32 = 0;
const PDH_MORE_DATA: u32 = 0x8000_07D2;
const MAX_ADAPTERS: u32 = 16;

/// Adaptateur DXGI retenu (plus grande VRAM dédiée, hors adaptateur logiciel).
#[derive(Clone, Debug)]
pub struct DxgiAdapterInfo {
    pub name: String,
    pub vram_total_bytes: u64,
    /// Préfixe d'instance PDH : `luid_0xHHHHHHHH_0xLLLLLLLL`.
    luid_tag: String,
}

/// Source fallback persistante : infos DXGI figées + requête PDH réutilisée.
pub struct DxgiGpu {
    pub adapter: DxgiAdapterInfo,
    vram_usage: Option<(PdhQuery, PDH_HCOUNTER)>,
}

// SAFETY: `PDH_HCOUNTER` est un handle opaque rattaché à la requête possédée par la
// même structure ; tous les accès sont sérialisés par le `Mutex` du moteur.
unsafe impl Send for DxgiGpu {}

impl DxgiGpu {
    /// Énumère les adaptateurs DXGI. `None` si aucun GPU matériel n'est trouvé.
    pub fn open() -> Option<Self> {
        let adapter = primary_adapter()?;
        let vram_usage = open_vram_counter();
        Some(Self { adapter, vram_usage })
    }

    /// VRAM dédiée utilisée (octets) sur l'adaptateur retenu, tous processus confondus.
    pub fn vram_used_bytes(&mut self) -> Option<u64> {
        let (query, counter) = self.vram_usage.as_ref()?;
        // SAFETY: requête valide possédée par la garde RAII.
        if unsafe { PdhCollectQueryData(query.raw()) } != ERROR_SUCCESS {
            return None;
        }
        sum_counter_for(*counter, &self.adapter.luid_tag)
    }
}

fn wide_to_string(raw: &[u16]) -> String {
    let len = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
    String::from_utf16_lossy(&raw[..len]).trim().to_string()
}

fn primary_adapter() -> Option<DxgiAdapterInfo> {
    // SAFETY: création de fabrique DXGI user-mode, aucun prérequis COM.
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
    let mut best: Option<DXGI_ADAPTER_DESC1> = None;
    for index in 0..MAX_ADAPTERS {
        // SAFETY: `EnumAdapters1` retourne une erreur (fin de liste) au-delà du dernier index.
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
            break;
        };
        // SAFETY: lecture de la description d'un adaptateur valide.
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        if desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
            continue;
        }
        let better = best
            .as_ref()
            .map_or(true, |current| desc.DedicatedVideoMemory > current.DedicatedVideoMemory);
        if better {
            best = Some(desc);
        }
    }
    let desc = best?;
    Some(DxgiAdapterInfo {
        name: wide_to_string(&desc.Description),
        vram_total_bytes: desc.DedicatedVideoMemory as u64,
        luid_tag: format!(
            "luid_0x{:08x}_0x{:08x}",
            desc.AdapterLuid.HighPart as u32, desc.AdapterLuid.LowPart
        ),
    })
}

fn open_vram_counter() -> Option<(PdhQuery, PDH_HCOUNTER)> {
    let mut raw_query = PDH_HQUERY::default();
    // SAFETY: `raw_query` est un pointeur de sortie local valide.
    if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut raw_query) } != ERROR_SUCCESS {
        return None;
    }
    // SAFETY: `raw_query` vient d'être ouverte par `PdhOpenQueryW` et est cédée exclusivement.
    let query = unsafe { PdhQuery::new(raw_query) }?;
    let mut counter = PDH_HCOUNTER::default();
    // SAFETY: requête valide ; chemin de compteur anglais constant ; sortie locale valide.
    let status = unsafe {
        PdhAddEnglishCounterW(
            query.raw(),
            w!("\\GPU Adapter Memory(*)\\Dedicated Usage"),
            0,
            &mut counter,
        )
    };
    (status == ERROR_SUCCESS).then_some((query, counter))
}

/// Somme les instances du compteur dont le nom commence par `luid_tag`.
fn sum_counter_for(counter: PDH_HCOUNTER, luid_tag: &str) -> Option<u64> {
    let mut size: u32 = 0;
    let mut count: u32 = 0;
    // SAFETY: premier appel de dimensionnement (tampon absent).
    let status =
        unsafe { PdhGetFormattedCounterArrayW(counter, PDH_FMT_LARGE, &mut size, &mut count, None) };
    if status != PDH_MORE_DATA || size == 0 {
        return None;
    }
    // Tampon aligné sur u64 (les éléments contiennent des i64).
    let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
    let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
    // SAFETY: `buffer` fait au moins `size` octets, aligné sur 8, et vit pendant l'appel.
    let status = unsafe {
        PdhGetFormattedCounterArrayW(counter, PDH_FMT_LARGE, &mut size, &mut count, Some(items))
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let mut total: u64 = 0;
    let mut matched = false;
    for i in 0..count as usize {
        // SAFETY: PDH a écrit `count` éléments contigus en tête du tampon ; les chaînes
        // `szName` pointent dans ce même tampon, toujours vivant ici.
        let item = unsafe { &*items.add(i) };
        // SAFETY: `szName` est une chaîne UTF-16 terminée par NUL fournie par PDH.
        let name = unsafe { item.szName.to_string() }.unwrap_or_default();
        if !name.to_ascii_lowercase().starts_with(luid_tag) || item.FmtValue.CStatus != ERROR_SUCCESS {
            continue;
        }
        // SAFETY: format `PDH_FMT_LARGE` demandé : le champ actif de l'union est `largeValue`.
        let value = unsafe { item.FmtValue.Anonymous.largeValue };
        total = total.saturating_add(value.max(0) as u64);
        matched = true;
    }
    matched.then_some(total)
}
