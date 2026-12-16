//! Score de Santé PC (0–100) : fonction pure, sans I/O, testée unitairement.
use serde::Serialize;

/// Mesures d'entrée (pourcentages 0–100 ; valeurs non finies traitées comme 0).
#[derive(Clone, Copy, Debug, Default)]
pub struct HealthInput {
    pub cpu_percent: f32,
    pub ram_percent: f32,
    pub gpu_temp_c: Option<u32>,
    pub disk_free_percent: Option<f32>,
    pub ping_ms: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum HealthStatus {
    Smooth,
    Moderate,
    Strained,
    CpuSaturated,
    RamSaturated,
    HighTemperature,
    DiskAlmostFull,
}

impl HealthStatus {
    pub fn label(self) -> &'static str {
        match self {
            HealthStatus::Smooth => "Fluide",
            HealthStatus::Moderate => "Charge modérée",
            HealthStatus::Strained => "Sous tension",
            HealthStatus::CpuSaturated => "Processeur saturé",
            HealthStatus::RamSaturated => "RAM saturée",
            HealthStatus::HighTemperature => "Température élevée",
            HealthStatus::DiskAlmostFull => "Disque presque plein",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            HealthStatus::Smooth => "Tout va bien, votre PC a de la marge.",
            HealthStatus::Moderate => "Votre PC travaille, mais reste confortable.",
            HealthStatus::Strained => "Plusieurs ressources sont sollicitées : fermez ce qui ne sert pas.",
            HealthStatus::CpuSaturated => "Le processeur tourne à plein régime.",
            HealthStatus::RamSaturated => "La mémoire est presque pleine : fermez des applications lourdes.",
            HealthStatus::HighTemperature => "La carte graphique chauffe : vérifiez la ventilation.",
            HealthStatus::DiskAlmostFull => "Le disque système manque d'espace libre.",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthReport {
    pub score: u8,
    pub status: HealthStatus,
    pub label: &'static str,
    pub hint: &'static str,
}

const CPU_SATURATED: f32 = 90.0;
const RAM_SATURATED: f32 = 90.0;
const GPU_TEMP_HIGH: u32 = 85;
const DISK_FREE_LOW: f32 = 10.0;

fn pct(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 100.0)
    } else {
        0.0
    }
}

/// Calcule le score (100 = idéal) et l'état prioritaire lisible.
pub fn compute(input: &HealthInput) -> HealthReport {
    let cpu = pct(input.cpu_percent);
    let ram = pct(input.ram_percent);
    let disk_free = input.disk_free_percent.map(pct);

    let cpu_penalty = (cpu - 60.0).max(0.0) * 0.8; // max 32
    let ram_penalty = (ram - 70.0).max(0.0) * 1.2; // max 36
    let temp_penalty = input
        .gpu_temp_c
        .map_or(0.0, |t| (t.saturating_sub(75) as f32 * 2.0).min(30.0));
    let disk_penalty = match disk_free {
        Some(free) if free < DISK_FREE_LOW => 10.0,
        _ => 0.0,
    };
    let ping_penalty = match input.ping_ms {
        Some(ms) if ms > 150 => 5.0,
        _ => 0.0,
    };

    let raw = 100.0 - cpu_penalty - ram_penalty - temp_penalty - disk_penalty - ping_penalty;
    let score = raw.clamp(0.0, 100.0).round() as u8;

    let status = if input.gpu_temp_c.is_some_and(|t| t >= GPU_TEMP_HIGH) {
        HealthStatus::HighTemperature
    } else if ram >= RAM_SATURATED {
        HealthStatus::RamSaturated
    } else if cpu >= CPU_SATURATED {
        HealthStatus::CpuSaturated
    } else if disk_free.is_some_and(|free| free < DISK_FREE_LOW) {
        HealthStatus::DiskAlmostFull
    } else if score >= 85 {
        HealthStatus::Smooth
    } else if score >= 60 {
        HealthStatus::Moderate
    } else {
        HealthStatus::Strained
    };

    HealthReport { score, status, label: status.label(), hint: status.hint() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(cpu: f32, ram: f32) -> HealthInput {
        HealthInput { cpu_percent: cpu, ram_percent: ram, ..HealthInput::default() }
    }

    #[test]
    fn idle_pc_is_smooth_and_perfect() {
        let report = compute(&input(5.0, 30.0));
        assert_eq!(report.score, 100);
        assert_eq!(report.status, HealthStatus::Smooth);
        assert_eq!(report.label, "Fluide");
    }

    #[test]
    fn moderate_load() {
        let report = compute(&input(80.0, 80.0));
        assert_eq!(report.score, 72);
        assert_eq!(report.status, HealthStatus::Moderate);
        assert_eq!(report.label, "Charge modérée");
    }

    #[test]
    fn strained_when_multiple_resources_high() {
        let report = compute(&input(88.0, 88.0));
        assert_eq!(report.score, 56);
        assert_eq!(report.status, HealthStatus::Strained);
    }

    #[test]
    fn ram_saturated_takes_priority_over_cpu() {
        let report = compute(&input(95.0, 95.0));
        assert_eq!(report.status, HealthStatus::RamSaturated);
        assert_eq!(report.label, "RAM saturée");
    }

    #[test]
    fn cpu_saturated() {
        let report = compute(&input(97.0, 40.0));
        assert_eq!(report.status, HealthStatus::CpuSaturated);
        assert!(report.score < 85);
    }

    #[test]
    fn high_gpu_temperature_has_top_priority() {
        let report = compute(&HealthInput { gpu_temp_c: Some(90), ..input(99.0, 99.0) });
        assert_eq!(report.status, HealthStatus::HighTemperature);
        assert_eq!(report.label, "Température élevée");
    }

    #[test]
    fn disk_almost_full() {
        let report = compute(&HealthInput { disk_free_percent: Some(4.0), ..input(10.0, 40.0) });
        assert_eq!(report.status, HealthStatus::DiskAlmostFull);
        assert_eq!(report.score, 90);
    }

    #[test]
    fn worst_case_clamps_to_zero() {
        let report = compute(&HealthInput {
            cpu_percent: 100.0,
            ram_percent: 100.0,
            gpu_temp_c: Some(110),
            disk_free_percent: Some(0.0),
            ping_ms: Some(900),
        });
        assert_eq!(report.score, 0);
        assert_eq!(report.status, HealthStatus::HighTemperature);
    }

    #[test]
    fn non_finite_and_out_of_range_inputs_are_sanitized() {
        let report = compute(&input(f32::NAN, f32::INFINITY));
        assert_eq!(report.score, 100);
        let report = compute(&input(-50.0, 250.0));
        assert_eq!(report.status, HealthStatus::RamSaturated);
        assert_eq!(report.score, 64);
    }

    #[test]
    fn high_ping_costs_a_little_and_offline_costs_nothing() {
        assert_eq!(compute(&HealthInput { ping_ms: Some(300), ..input(0.0, 0.0) }).score, 95);
        assert_eq!(compute(&HealthInput { ping_ms: None, ..input(0.0, 0.0) }).score, 100);
    }

    #[test]
    fn score_is_monotonic_with_cpu_load() {
        let mut previous = u8::MAX;
        for cpu in (0..=100).step_by(5) {
            let score = compute(&input(cpu as f32, 50.0)).score;
            assert!(score <= previous, "score remonte à cpu={cpu}");
            previous = score;
        }
    }
}
