//! Local SQLite persistence for fabric profiles, digitizing sessions, and model weights.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use core_geom::{
    DesignDocument, FabricProfile, GeometryFeatures, ObjectKind, extract_geometry_features,
};
use rusqlite::{Connection, OptionalExtension, params};

use crate::error::CopilotError;
use crate::snapshot::{ParamSnapshot, fabric_id};

const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS fabric_profiles (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    base_pull_comp REAL NOT NULL,
    base_density_mult REAL NOT NULL,
    default_underlay TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS digitizing_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    timestamp INTEGER NOT NULL,
    fabric_id TEXT NOT NULL,
    object_kind TEXT NOT NULL,
    area REAL NOT NULL,
    perimeter REAL NOT NULL,
    min_w REAL NOT NULL,
    avg_w REAL NOT NULL,
    max_w REAL NOT NULL,
    max_curv REAL NOT NULL,
    hole_count INTEGER NOT NULL,
    suggested_json TEXT NOT NULL,
    final_json TEXT NOT NULL,
    accepted_unchanged INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_digitizing_context
    ON digitizing_events (fabric_id, object_kind);

CREATE TABLE IF NOT EXISTS model_weights (
    context_key TEXT PRIMARY KEY,
    weights_blob BLOB NOT NULL,
    sample_count INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
"#;

/// Recorded digitizing session event persisted in SQLite.
#[derive(Debug, Clone, PartialEq)]
pub struct DigitizingEvent {
    pub id: i64,
    pub timestamp: i64,
    pub features: GeometryFeatures,
    pub suggested: ParamSnapshot,
    pub confirmed: ParamSnapshot,
    pub accepted_unchanged: bool,
}

/// Local SQLite store for the adaptive embroidery copilot.
pub struct CopilotDb {
    conn: Connection,
}

impl CopilotDb {
    /// Opens (or creates) a local SQLite copilot database at `path` and ensures the schema exists.
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self, CopilotError> {
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA_SQL)?;
        Ok(Self { conn })
    }

    /// Opens an in-memory SQLite database (useful for tests and ephemeral sessions).
    pub fn open_in_memory() -> Result<Self, CopilotError> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA_SQL)?;
        Ok(Self { conn })
    }

    /// Inserts or updates a [`FabricProfile`] record in `fabric_profiles`.
    pub fn upsert_fabric_profile(&self, profile: &FabricProfile) -> Result<(), CopilotError> {
        let id = fabric_id(profile);
        let pull = profile.pull_comp_mm.unwrap_or(0.25);
        let dens = profile.satin_density_factor.unwrap_or(1.0);
        let underlay = format!("{:?}", profile.default_underlay);
        self.conn.execute(
            "INSERT INTO fabric_profiles (id, name, base_pull_comp, base_density_mult, default_underlay)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               base_pull_comp = excluded.base_pull_comp,
               base_density_mult = excluded.base_density_mult,
               default_underlay = excluded.default_underlay",
            params![id, profile.name, pull, dens, underlay],
        )?;
        Ok(())
    }

    /// Records a single confirmed digitizing event.
    pub fn record_event(
        &self,
        features: &GeometryFeatures,
        suggested: ParamSnapshot,
        confirmed: ParamSnapshot,
    ) -> Result<i64, CopilotError> {
        let ts = unix_timestamp_secs();
        let accepted = i64::from(suggested == confirmed);
        self.conn.execute(
            "INSERT INTO digitizing_events (
                timestamp, fabric_id, object_kind, area, perimeter,
                min_w, avg_w, max_w, max_curv, hole_count,
                suggested_json, final_json, accepted_unchanged
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                ts,
                features.fabric_profile_id,
                features.object_kind.as_str(),
                features.area_mm2,
                features.perimeter_mm,
                features.min_width_mm,
                features.avg_width_mm,
                features.max_width_mm,
                features.max_curvature,
                features.hole_count as i64,
                suggested.to_json(),
                confirmed.to_json(),
                accepted,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Persists all confirmed objects from a saved [`DesignDocument`] (`.stf`) in one transaction.
    pub fn record_saved_document(
        &mut self,
        doc: &DesignDocument,
        suggested_per_object: &[Option<ParamSnapshot>],
    ) -> Result<usize, CopilotError> {
        self.upsert_fabric_profile(&doc.fabric)?;
        let fid = fabric_id(&doc.fabric);
        let ts = unix_timestamp_secs();
        let tx = self.conn.transaction()?;
        let mut count = 0_usize;

        {
            let mut stmt = tx.prepare(
                "INSERT INTO digitizing_events (
                    timestamp, fabric_id, object_kind, area, perimeter,
                    min_w, avg_w, max_w, max_curv, hole_count,
                    suggested_json, final_json, accepted_unchanged
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            )?;

            for (idx, obj) in doc.objects.iter().enumerate() {
                let feats = extract_geometry_features(obj, &fid);
                let confirmed = ParamSnapshot::from_object(doc, obj);
                let suggested = suggested_per_object
                    .get(idx)
                    .and_then(|s| *s)
                    .unwrap_or(confirmed);
                let accepted = i64::from(suggested == confirmed);

                stmt.execute(params![
                    ts,
                    feats.fabric_profile_id,
                    feats.object_kind.as_str(),
                    feats.area_mm2,
                    feats.perimeter_mm,
                    feats.min_width_mm,
                    feats.avg_width_mm,
                    feats.max_width_mm,
                    feats.max_curvature,
                    feats.hole_count as i64,
                    suggested.to_json(),
                    confirmed.to_json(),
                    accepted,
                ])?;
                count += 1;
            }
        }

        tx.commit()?;
        Ok(count)
    }

    /// Counts persisted events for a `(fabric_id, object_kind)` pair.
    pub fn count_events(&self, fabric_id: &str, kind: ObjectKind) -> Result<usize, CopilotError> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM digitizing_events WHERE fabric_id = ?1 AND object_kind = ?2",
            params![fabric_id, kind.as_str()],
            |row| row.get(0),
        )?;
        Ok(count.max(0) as usize)
    }

    /// Lists recorded events for a `(fabric_id, object_kind)` context ordered oldest-first.
    pub fn list_events(
        &self,
        fabric_id: &str,
        kind: ObjectKind,
    ) -> Result<Vec<DigitizingEvent>, CopilotError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, timestamp, fabric_id, object_kind, area, perimeter,
                    min_w, avg_w, max_w, max_curv, hole_count,
                    suggested_json, final_json, accepted_unchanged
             FROM digitizing_events
             WHERE fabric_id = ?1 AND object_kind = ?2
             ORDER BY id ASC",
        )?;

        let rows = stmt.query_map(params![fabric_id, kind.as_str()], |row| {
            let kind_str: String = row.get(3)?;
            let sug_str: String = row.get(11)?;
            let fin_str: String = row.get(12)?;
            let accepted_int: i64 = row.get(13)?;
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                kind_str,
                row.get::<_, f64>(4)?,
                row.get::<_, f64>(5)?,
                row.get::<_, f64>(6)?,
                row.get::<_, f64>(7)?,
                row.get::<_, f64>(8)?,
                row.get::<_, f64>(9)?,
                row.get::<_, i64>(10)?,
                sug_str,
                fin_str,
                accepted_int != 0,
            ))
        })?;

        let mut events = Vec::new();
        for item in rows {
            let (
                id,
                timestamp,
                fid,
                kind_str,
                area_mm2,
                perimeter_mm,
                min_width_mm,
                avg_width_mm,
                max_width_mm,
                max_curvature,
                hole_count,
                sug_str,
                fin_str,
                accepted_unchanged,
            ) = item?;

            let object_kind = ObjectKind::from_str_id(&kind_str).unwrap_or(kind);
            let suggested = ParamSnapshot::from_json(&sug_str)?;
            let confirmed = ParamSnapshot::from_json(&fin_str)?;

            events.push(DigitizingEvent {
                id,
                timestamp,
                features: GeometryFeatures {
                    object_kind,
                    area_mm2,
                    perimeter_mm,
                    min_width_mm,
                    avg_width_mm,
                    max_width_mm,
                    max_curvature,
                    hole_count: hole_count.max(0) as usize,
                    fabric_profile_id: fid,
                },
                suggested,
                confirmed,
                accepted_unchanged,
            });
        }

        Ok(events)
    }

    /// Saves serialized model weights for `context_key`.
    pub fn save_model_weights(
        &self,
        context_key: &str,
        weights_blob: &[u8],
        sample_count: usize,
    ) -> Result<(), CopilotError> {
        let ts = unix_timestamp_secs();
        self.conn.execute(
            "INSERT INTO model_weights (context_key, weights_blob, sample_count, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(context_key) DO UPDATE SET
               weights_blob = excluded.weights_blob,
               sample_count = excluded.sample_count,
               updated_at = excluded.updated_at",
            params![context_key, weights_blob, sample_count as i64, ts],
        )?;
        Ok(())
    }

    /// Loads serialized model weights and sample count for `context_key` if present.
    pub fn load_model_weights(
        &self,
        context_key: &str,
    ) -> Result<Option<(Vec<u8>, usize)>, CopilotError> {
        let res: Option<(Vec<u8>, i64)> = self
            .conn
            .query_row(
                "SELECT weights_blob, sample_count FROM model_weights WHERE context_key = ?1",
                params![context_key],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;

        Ok(res.map(|(blob, n)| (blob, n.max(0) as usize)))
    }
}

fn unix_timestamp_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_geom::{
        ContourEl, ContourPath, EmbroideryObject, FabricKind, HoopConfig, ObjectOverrides,
        PullCompParams, StitchParams, TatamiParams, TemplateDefaults, ThreadColor, TieParams,
        UnderlayParams,
    };

    fn sample_doc() -> DesignDocument {
        let rect = ContourPath {
            elements: vec![
                ContourEl::MoveTo(0.0, 0.0),
                ContourEl::LineTo(15.0, 0.0),
                ContourEl::LineTo(15.0, 10.0),
                ContourEl::LineTo(0.0, 10.0),
                ContourEl::ClosePath,
            ],
        };
        let obj = EmbroideryObject {
            id: 1,
            color_index: 0,
            geometry: rect,
            holes: Vec::new(),
            rail_b: None,
            stitch_lines: Vec::new(),
            entry_point: (0.0, 0.0),
            exit_point: (15.0, 10.0),
            params: StitchParams::Tatami(TatamiParams::default()),
            underlay: UnderlayParams::default(),
            pull_comp: PullCompParams::default(),
            ties: TieParams::default(),
            overrides: ObjectOverrides {
                pull_comp_mm: Some(0.36),
                ..ObjectOverrides::default()
            },
            cached_stitches: Vec::new(),
        };

        DesignDocument {
            name: "Copilot Test".to_string(),
            order_id: "ORD-17".to_string(),
            colorway: vec![ThreadColor {
                name: "Blue".to_string(),
                code: "100".to_string(),
                rgb: [0, 0, 255],
            }],
            template: TemplateDefaults::default(),
            fabric: FabricProfile::for_kind(FabricKind::Pique),
            hoop: HoopConfig::default(),
            objects: vec![obj],
        }
    }

    #[test]
    fn sqlite_persists_saved_document_features_and_weights() {
        let Ok(mut db) = CopilotDb::open_in_memory() else {
            panic!("failed to open in-memory CopilotDb");
        };
        let doc = sample_doc();
        let suggested = ParamSnapshot {
            pull_comp_mm: 0.32,
            density_value: 0.40,
            stitch_angle_deg: 0.0,
            underlay_layers: 1,
        };

        let Ok(inserted) = db.record_saved_document(&doc, &[Some(suggested)]) else {
            panic!("record_saved_document failed");
        };
        assert_eq!(inserted, 1);

        let Ok(count) = db.count_events("pique", ObjectKind::Tatami) else {
            panic!("count_events failed");
        };
        assert_eq!(count, 1);

        let Ok(events) = db.list_events("pique", ObjectKind::Tatami) else {
            panic!("list_events failed");
        };
        assert_eq!(events.len(), 1);
        assert!(!events[0].accepted_unchanged);
        assert!((events[0].confirmed.pull_comp_mm - 0.36).abs() < 1e-4);
        assert!((events[0].features.area_mm2 - 150.0).abs() < 1e-3);

        if let Err(err) = db.save_model_weights("pique:tatami", &[1, 2, 3, 4], 12) {
            panic!("save_model_weights failed: {err}");
        }
        let Ok(Some((blob, n))) = db.load_model_weights("pique:tatami") else {
            panic!("load_model_weights failed");
        };
        assert_eq!(blob, vec![1, 2, 3, 4]);
        assert_eq!(n, 12);
    }
}
