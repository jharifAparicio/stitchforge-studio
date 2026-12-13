pub mod booleans;
pub mod document;
pub mod fabric;
pub mod glyphs;
pub mod lettering;
pub mod metrics;
pub mod pull_comp;
pub mod routing;
pub mod run;
pub mod satin;
pub mod stitch;
pub mod tatami;
pub mod tie;
pub mod underlay;

pub use booleans::{
    BooleanOpKind, BooleanPolygon, apply_boolean_op, boolean_polygon_area_mm2, knife_cut_polygon,
};
pub use document::{
    AppliqueParams, ContourEl, ContourPath, DesignDocument, EmbroideryObject, HoopConfig,
    StitchParams, ThreadColor,
};
pub use fabric::{
    EffectivePhysics, FabricKind, FabricProfile, ObjectOverrides, TemplateDefaults,
    resolve_effective_physics,
};
pub use glyphs::{VectorGlyph, kerning_pair, lookup_glyph};
pub use lettering::{
    BaselineKind, EnvelopeKind, LetterUnderlay, LetteringParams, generate_lettering,
    underlay_for_letter_height,
};
pub use metrics::{GeometryFeatures, ObjectKind, extract_geometry_features};
pub use pull_comp::{
    DEFAULT_PULL_COMP_MM, PullCompMode, PullCompParams, apply_pull_comp_ring,
    apply_pull_compensation, flatten_ring, offset_closed_ring, ring_to_bezpath,
};
pub use routing::{BranchParams, RoutableObject, branch_same_color_group, optimize_closest_join};
pub use run::{
    DEFAULT_CHORD_GAP_MM, DEFAULT_RUN_MIN_LENGTH_MM, DEFAULT_RUN_NOMINAL_LENGTH_MM, RunParams,
    RunVariant, generate_run,
};
pub use satin::{
    DEFAULT_CAP_ANGLE_DEG, DEFAULT_FRACTIONAL_SPACING, DEFAULT_MITER_ANGLE_DEG,
    DEFAULT_SATIN_DENSITY_FACTOR, DEFAULT_SHORTENING_THRESHOLD_MM, DEFAULT_THREAD_DENIER,
    SatinColumn, SatinParams, auto_spacing_mm, generate_satin,
};
pub use stitch::{
    ABS_MIN_STITCH_LENGTH_MM, DEFAULT_MIN_STITCH_LENGTH_MM, MAX_DST_STEP_MM, MAX_EXP_STEP_MM,
    MAX_SATIN_LENGTH_MM, SanitizeOptions, StitchBounds, StitchCommand, StitchStats, compute_stats,
    sanitize_stitches, split_long_steps,
};
pub use tatami::{
    DEFAULT_TATAMI_OVERLAP_ROWS, DEFAULT_TATAMI_ROW_SPACING_MM, DEFAULT_TATAMI_STAGGER,
    DEFAULT_TATAMI_STITCH_LENGTH_MM, DEFAULT_TATAMI_TRAVEL_MARGIN_MM, TatamiParams, TatamiRegion,
    generate_tatami,
};
pub use tie::{
    DEFAULT_TIE_LENGTH_MM, TieMethod, TieParams, generate_tie_in, generate_tie_off, wrap_with_ties,
};
pub use underlay::{
    UnderlayKind, UnderlayLayer, UnderlayParams, generate_column_underlay, generate_region_underlay,
};
