//! Incremental local trainer updating SQLite `model_weights` from saved `.stf` sessions.

use std::collections::BTreeSet;

use core_geom::{DesignDocument, ObjectKind, extract_geometry_features};

use crate::db::CopilotDb;
use crate::error::CopilotError;
use crate::predictor::{FEATURE_DIM, RidgeWeights, context_key, encode_feature_vector};
use crate::priors::compute_physical_prior;
use crate::snapshot::{ParamSnapshot, fabric_id};

/// Records confirmed objects from a saved `DesignDocument` and updates local Ridge weights.
pub fn train_on_saved_document(
    db: &mut CopilotDb,
    doc: &DesignDocument,
    suggested: &[Option<ParamSnapshot>],
) -> Result<usize, CopilotError> {
    let inserted = db.record_saved_document(doc, suggested)?;
    if inserted == 0 {
        return Ok(0);
    }

    let fid = fabric_id(&doc.fabric);
    let mut touched_kinds = BTreeSet::new();
    for obj in &doc.objects {
        let feats = extract_geometry_features(obj, &fid);
        touched_kinds.insert(feats.object_kind.as_str().to_string());
    }

    for kind_str in touched_kinds {
        if let Some(kind) = ObjectKind::from_str_id(&kind_str) {
            retrain_context(db, &fid, kind)?;
        }
    }

    Ok(inserted)
}

/// Retrains residual Ridge weights for a single `(fabric_id, object_kind)` context.
pub fn retrain_context(
    db: &CopilotDb,
    fabric_id: &str,
    kind: ObjectKind,
) -> Result<(), CopilotError> {
    let events = db.list_events(fabric_id, kind)?;
    if events.is_empty() {
        return Ok(());
    }

    // L2-regularized gradient descent over residual (confirmed - prior).
    let mut w = RidgeWeights::default();
    let lr = 0.08_f64;
    let l2 = 0.05_f64;
    let epochs = 40_usize;
    let n = events.len() as f64;

    for _ in 0..epochs {
        let mut g_pull = [0.0_f64; FEATURE_DIM];
        let mut g_dens = [0.0_f64; FEATURE_DIM];
        let mut g_ul = [0.0_f64; FEATURE_DIM];

        for ev in &events {
            let x = encode_feature_vector(&ev.features);
            let prior = compute_physical_prior(&ev.features);
            let (p_pull, p_dens, p_ul) = w.predict_delta(&x);

            let err_pull = p_pull - (ev.confirmed.pull_comp_mm - prior.pull_comp_mm);
            let err_dens = p_dens - (ev.confirmed.density_value - prior.density_value);
            let err_ul =
                p_ul - (ev.confirmed.underlay_layers as f64 - prior.underlay_layers as f64);

            for i in 0..FEATURE_DIM {
                g_pull[i] += err_pull * x[i];
                g_dens[i] += err_dens * x[i];
                g_ul[i] += err_ul * x[i];
            }
        }

        for i in 0..FEATURE_DIM {
            w.pull_comp[i] -= lr * (g_pull[i] / n + l2 * w.pull_comp[i]);
            w.density[i] -= lr * (g_dens[i] / n + l2 * w.density[i]);
            w.underlay[i] -= lr * (g_ul[i] / n + l2 * w.underlay[i]);
        }
    }

    let key = context_key(fabric_id, kind);
    db.save_model_weights(&key, &w.to_bytes(), events.len())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::predictor::predict_parameters;
    use crate::priors::PredictionSource;
    use core_geom::{
        ContourEl, ContourPath, EmbroideryObject, FabricKind, FabricProfile, HoopConfig,
        ObjectOverrides, PullCompParams, StitchParams, TatamiParams, TemplateDefaults, ThreadColor,
        TieParams, UnderlayLayer, UnderlayParams, extract_geometry_features,
    };

    fn make_pique_doc(pull_comp_mm: f64, two_underlays: bool) -> DesignDocument {
        let rect = ContourPath {
            elements: vec![
                ContourEl::MoveTo(0.0, 0.0),
                ContourEl::LineTo(20.0, 0.0),
                ContourEl::LineTo(20.0, 14.0),
                ContourEl::LineTo(0.0, 14.0),
                ContourEl::ClosePath,
            ],
        };
        let layers = if two_underlays {
            vec![
                UnderlayLayer::edge_run(1.0),
                UnderlayLayer::tatami(1.2, 2.5),
            ]
        } else {
            vec![UnderlayLayer::edge_run(1.0)]
        };
        let obj = EmbroideryObject {
            id: 1,
            color_index: 0,
            geometry: rect,
            holes: Vec::new(),
            rail_b: None,
            stitch_lines: Vec::new(),
            entry_point: (0.0, 0.0),
            exit_point: (20.0, 14.0),
            params: StitchParams::Tatami(TatamiParams::default()),
            underlay: UnderlayParams {
                enabled: true,
                cover_angle_deg: 25.0,
                layers,
            },
            pull_comp: PullCompParams::default(),
            ties: TieParams::default(),
            overrides: ObjectOverrides {
                pull_comp_mm: Some(pull_comp_mm),
                ..ObjectOverrides::default()
            },
            cached_stitches: Vec::new(),
        };

        DesignDocument {
            name: "Pique Polo".to_string(),
            order_id: "ORD".to_string(),
            colorway: vec![ThreadColor {
                name: "Navy".to_string(),
                code: "1".to_string(),
                rgb: [20, 40, 120],
            }],
            template: TemplateDefaults::default(),
            fabric: FabricProfile::for_kind(FabricKind::Pique),
            hoop: HoopConfig::default(),
            objects: vec![obj],
        }
    }

    #[test]
    fn cold_start_uses_priors_and_adapts_after_fifteen_saved_designs() {
        let Ok(mut db) = CopilotDb::open_in_memory() else {
            panic!("failed to open CopilotDb");
        };
        let doc = make_pique_doc(0.42, true);
        let feats = extract_geometry_features(&doc.objects[0], "pique");

        // Cold start (< 10 samples): returns PhysicalPrior (0.32 mm for Pique).
        let Ok(cold) = predict_parameters(&db, &feats) else {
            panic!("cold predict failed");
        };
        assert_eq!(cold.source, PredictionSource::PhysicalPrior);
        assert!((cold.snapshot.pull_comp_mm - 0.32).abs() < 1e-4);

        // Save 15 designs with user's preferred pull_comp = 0.44 mm & 2 underlays.
        let pref_doc = make_pique_doc(0.44, true);
        for _ in 0..15 {
            if let Err(err) = train_on_saved_document(&mut db, &pref_doc, &[None]) {
                panic!("train_on_saved_document failed: {err}");
            }
        }

        let Ok(adapted) = predict_parameters(&db, &feats) else {
            panic!("adapted predict failed");
        };
        assert_eq!(adapted.source, PredictionSource::AdaptiveLocal);
        assert_eq!(adapted.sample_count, 15);
        assert!(
            adapted.snapshot.pull_comp_mm > 0.38 && adapted.snapshot.pull_comp_mm <= 0.60,
            "expected pull_comp adapted toward 0.44 mm, got {}",
            adapted.snapshot.pull_comp_mm
        );
        assert_eq!(adapted.snapshot.underlay_layers, 2);
    }
}
