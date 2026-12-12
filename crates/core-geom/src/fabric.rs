//! Auto-Fabric profiles and 3-layer parameter inheritance (`Template -> Fabric -> Object`).

use serde::{Deserialize, Serialize};

use crate::stitch::ABS_MIN_STITCH_LENGTH_MM;
use crate::underlay::UnderlayLayer;

/// Standard fabric categories for automatic embroidery physics presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FabricKind {
    #[default]
    Cotton,
    Pique,
    Fleece,
    Denim,
    CapBuckram,
    Silk,
    Custom,
}

/// Base template defaults (Layer 1 of 3-layer inheritance).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TemplateDefaults {
    pub tatami_row_spacing_mm: f64,
    pub satin_density_factor: f64,
    pub pull_comp_mm: f64,
    pub min_stitch_length_mm: f64,
}

impl Default for TemplateDefaults {
    fn default() -> Self {
        Self {
            tatami_row_spacing_mm: 0.40,
            satin_density_factor: 1.0,
            pull_comp_mm: 0.25,
            min_stitch_length_mm: 0.40,
        }
    }
}

/// Fabric-specific physical adjustments (Layer 2 of 3-layer inheritance).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FabricProfile {
    pub kind: FabricKind,
    pub name: String,
    pub tatami_row_spacing_mm: Option<f64>,
    pub satin_density_factor: Option<f64>,
    pub pull_comp_mm: Option<f64>,
    pub default_underlay: Vec<UnderlayLayer>,
}

impl FabricProfile {
    /// Returns deterministic physics defaults for a standard [`FabricKind`].
    #[must_use]
    pub fn for_kind(kind: FabricKind) -> Self {
        match kind {
            FabricKind::Cotton => Self {
                kind,
                name: "Cotton".to_string(),
                tatami_row_spacing_mm: Some(0.40),
                satin_density_factor: Some(1.00),
                pull_comp_mm: Some(0.22),
                default_underlay: vec![UnderlayLayer::edge_run(1.0)],
            },
            FabricKind::Pique => Self {
                kind,
                name: "Pique Polo".to_string(),
                tatami_row_spacing_mm: Some(0.40),
                satin_density_factor: Some(0.95),
                pull_comp_mm: Some(0.32),
                default_underlay: vec![
                    UnderlayLayer::edge_run(1.0),
                    UnderlayLayer::tatami(1.2, 2.5),
                ],
            },
            FabricKind::Fleece => Self {
                kind,
                name: "Fleece".to_string(),
                tatami_row_spacing_mm: Some(0.42),
                satin_density_factor: Some(0.90),
                pull_comp_mm: Some(0.38),
                default_underlay: vec![
                    UnderlayLayer::edge_run(1.0),
                    UnderlayLayer::tatami(1.2, 2.2),
                ],
            },
            FabricKind::Denim => Self {
                kind,
                name: "Denim".to_string(),
                tatami_row_spacing_mm: Some(0.40),
                satin_density_factor: Some(1.05),
                pull_comp_mm: Some(0.20),
                default_underlay: vec![UnderlayLayer::edge_run(1.0)],
            },
            FabricKind::CapBuckram => Self {
                kind,
                name: "Cap Buckram".to_string(),
                tatami_row_spacing_mm: Some(0.38),
                satin_density_factor: Some(0.95),
                pull_comp_mm: Some(0.35),
                default_underlay: vec![UnderlayLayer::center_run(), UnderlayLayer::edge_run(0.9)],
            },
            FabricKind::Silk => Self {
                kind,
                name: "Silk / Delicate".to_string(),
                tatami_row_spacing_mm: Some(0.46),
                satin_density_factor: Some(1.12),
                pull_comp_mm: Some(0.18),
                default_underlay: vec![UnderlayLayer::edge_run(1.2)],
            },
            FabricKind::Custom => Self {
                kind,
                name: "Custom".to_string(),
                tatami_row_spacing_mm: None,
                satin_density_factor: None,
                pull_comp_mm: None,
                default_underlay: Vec::new(),
            },
        }
    }
}

impl Default for FabricProfile {
    fn default() -> Self {
        Self::for_kind(FabricKind::Cotton)
    }
}

/// Per-object parameter overrides (Layer 3 of 3-layer inheritance).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct ObjectOverrides {
    pub tatami_row_spacing_mm: Option<f64>,
    pub satin_density_factor: Option<f64>,
    pub pull_comp_mm: Option<f64>,
}

/// Resolved effective parameters after 3-layer inheritance (`Template -> Fabric -> Object`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EffectivePhysics {
    pub tatami_row_spacing_mm: f64,
    pub satin_density_factor: f64,
    pub pull_comp_mm: f64,
    pub min_stitch_length_mm: f64,
}

/// Resolves effective physics by cascading `TemplateDefaults -> FabricProfile -> ObjectOverrides`.
#[must_use]
pub fn resolve_effective_physics(
    template: &TemplateDefaults,
    fabric: &FabricProfile,
    overrides: &ObjectOverrides,
) -> EffectivePhysics {
    EffectivePhysics {
        tatami_row_spacing_mm: overrides
            .tatami_row_spacing_mm
            .or(fabric.tatami_row_spacing_mm)
            .unwrap_or(template.tatami_row_spacing_mm)
            .max(0.20),
        satin_density_factor: overrides
            .satin_density_factor
            .or(fabric.satin_density_factor)
            .unwrap_or(template.satin_density_factor)
            .max(0.20),
        pull_comp_mm: overrides
            .pull_comp_mm
            .or(fabric.pull_comp_mm)
            .unwrap_or(template.pull_comp_mm)
            .max(0.0),
        min_stitch_length_mm: template.min_stitch_length_mm.max(ABS_MIN_STITCH_LENGTH_MM),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_layer_inheritance_respects_priority_object_fabric_template() {
        let tpl = TemplateDefaults::default();
        let fabric = FabricProfile::for_kind(FabricKind::Pique);
        let obj_override = ObjectOverrides {
            pull_comp_mm: Some(0.45),
            ..ObjectOverrides::default()
        };

        let eff = resolve_effective_physics(&tpl, &fabric, &obj_override);
        // Object override wins for pull_comp_mm.
        assert!((eff.pull_comp_mm - 0.45).abs() < 1e-9);
        // Fabric wins over template for satin_density_factor (0.95 vs 1.00).
        assert!((eff.satin_density_factor - 0.95).abs() < 1e-9);
        // Tatami spacing stays 0.40 mm.
        assert!((eff.tatami_row_spacing_mm - 0.40).abs() < 1e-9);
    }
}
