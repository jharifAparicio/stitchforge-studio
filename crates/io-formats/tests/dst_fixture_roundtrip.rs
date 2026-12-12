use std::fs::File;
use std::io::{BufReader, Cursor};
use std::path::PathBuf;

use io_formats::{audit_stitches, read_dst, render_svg, write_dst};

#[test]
fn sample_dst_fixture_round_trip_and_svg_export() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let fixture_path = manifest_dir
        .join("..")
        .join("..")
        .join("tests")
        .join("fixtures")
        .join("sample.dst");

    let Ok(file) = File::open(&fixture_path) else {
        panic!("failed to open fixture {}", fixture_path.display());
    };

    let Ok(design) = read_dst(BufReader::new(file)) else {
        panic!("failed to read sample.dst");
    };

    assert_eq!(design.header.label, "SAMPLE_PATCH");
    assert_eq!(design.header.color_changes, 1);

    let audit = audit_stitches(&design.commands);
    assert_eq!(audit.stitch_count, 12);
    assert_eq!(audit.jump_count, 2);
    assert_eq!(audit.trim_count, 1);
    assert_eq!(audit.color_changes, 1);
    assert_eq!(audit.short_stitch_violations, 0);
    assert_eq!(audit.long_step_violations, 0);

    // Round-trip write & re-read
    let mut out = Vec::new();
    if let Err(err) = write_dst(&mut out, &design.header.label, &design.commands) {
        panic!("write_dst failed: {err}");
    }

    let Ok(re_read) = read_dst(Cursor::new(&out)) else {
        panic!("re-read failed");
    };
    assert_eq!(re_read.commands, design.commands);

    let svg = render_svg(&design.commands);
    assert!(svg.contains(r#"id="stitches""#));
    assert!(svg.contains(r#"id="penetrations""#));
    assert!(svg.contains(r#"id="jumps""#));
    assert!(svg.contains(r#"id="trims""#));
}
