//! Native parametric `.stf` ("Grade A") binary codec with `STF1` header and CRC32 verification.

use std::io::{Read, Write};

use core_geom::DesignDocument;
use thiserror::Error;

/// Magic header bytes identifying a StitchForge native `.stf` file.
pub const STF_MAGIC: [u8; 4] = *b"STF1";

/// Current binary format version.
pub const STF_VERSION: u16 = 1;

/// Errors returned while reading or writing `.stf` files.
#[derive(Debug, Error)]
pub enum StfError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid STF magic header")]
    InvalidMagic,
    #[error("unsupported STF format version {0}")]
    UnsupportedVersion(u16),
    #[error("truncated STF header or payload")]
    Truncated,
    #[error("CRC32 checksum mismatch (expected {expected:#010x}, actual {actual:#010x})")]
    ChecksumMismatch { expected: u32, actual: u32 },
    #[error("bincode serialization error: {0}")]
    Bincode(#[from] bincode::Error),
}

/// Serializes and writes a [`DesignDocument`] in `.stf` format (`STF1` + version + CRC32 + bincode).
pub fn write_stf<W: Write>(mut writer: W, doc: &DesignDocument) -> Result<(), StfError> {
    let payload = bincode::serialize(doc)?;
    let checksum = crc32_ieee(&payload);
    let len = payload.len() as u64;

    writer.write_all(&STF_MAGIC)?;
    writer.write_all(&STF_VERSION.to_le_bytes())?;
    writer.write_all(&len.to_le_bytes())?;
    writer.write_all(&checksum.to_le_bytes())?;
    writer.write_all(&payload)?;
    Ok(())
}

/// Reads, verifies CRC32, and deserializes a [`DesignDocument`] from `.stf` format.
pub fn read_stf<R: Read>(mut reader: R) -> Result<DesignDocument, StfError> {
    let mut header = [0_u8; 18];
    if let Err(err) = reader.read_exact(&mut header) {
        if err.kind() == std::io::ErrorKind::UnexpectedEof {
            return Err(StfError::Truncated);
        }
        return Err(StfError::Io(err));
    }

    if header[0..4] != STF_MAGIC {
        return Err(StfError::InvalidMagic);
    }

    let version = u16::from_le_bytes([header[4], header[5]]);
    if version != STF_VERSION {
        return Err(StfError::UnsupportedVersion(version));
    }

    let len = u64::from_le_bytes([
        header[6], header[7], header[8], header[9], header[10], header[11], header[12], header[13],
    ]) as usize;
    let expected_crc = u32::from_le_bytes([header[14], header[15], header[16], header[17]]);

    let mut payload = vec![0_u8; len];
    if let Err(err) = reader.read_exact(&mut payload) {
        if err.kind() == std::io::ErrorKind::UnexpectedEof {
            return Err(StfError::Truncated);
        }
        return Err(StfError::Io(err));
    }

    let actual_crc = crc32_ieee(&payload);
    if actual_crc != expected_crc {
        return Err(StfError::ChecksumMismatch {
            expected: expected_crc,
            actual: actual_crc,
        });
    }

    let doc: DesignDocument = bincode::deserialize(&payload)?;
    Ok(doc)
}

/// Standard IEEE 802.3 CRC32 checksum.
#[must_use]
pub fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320_u32 & mask);
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_geom::{
        ContourEl, ContourPath, EmbroideryObject, FabricKind, FabricProfile, HoopConfig,
        ObjectOverrides, PullCompParams, StitchCommand, StitchParams, TatamiParams,
        TemplateDefaults, ThreadColor, TieParams, UnderlayParams, resolve_effective_physics,
    };
    use std::io::Cursor;

    fn sample_tatami_doc() -> DesignDocument {
        let rect = ContourPath {
            elements: vec![
                ContourEl::MoveTo(0.0, 0.0),
                ContourEl::LineTo(10.0, 0.0),
                ContourEl::LineTo(10.0, 10.0),
                ContourEl::LineTo(0.0, 10.0),
                ContourEl::ClosePath,
            ],
        };
        let mut obj = EmbroideryObject {
            id: 1,
            color_index: 0,
            geometry: rect,
            holes: Vec::new(),
            rail_b: None,
            stitch_lines: Vec::new(),
            entry_point: (0.0, 0.0),
            exit_point: (10.0, 10.0),
            params: StitchParams::Tatami(TatamiParams::default()),
            underlay: UnderlayParams::default(),
            pull_comp: PullCompParams::default(),
            ties: TieParams::default(),
            overrides: ObjectOverrides::default(),
            cached_stitches: Vec::new(),
        };
        let template = TemplateDefaults::default();
        let fabric = FabricProfile::for_kind(FabricKind::Cotton);
        let eff = resolve_effective_physics(&template, &fabric, &obj.overrides);
        obj.regenerate(eff);

        DesignDocument {
            name: "Patch 10x10".to_string(),
            order_id: "ORD-001".to_string(),
            colorway: vec![ThreadColor {
                name: "Royal Blue".to_string(),
                code: "1842".to_string(),
                rgb: [29, 78, 216],
            }],
            template,
            fabric,
            hoop: HoopConfig::default(),
            objects: vec![obj],
        }
    }

    #[test]
    fn stf_round_trip_and_scale_150_preserves_constant_density() {
        let doc = sample_tatami_doc();
        let orig_stitches = doc.objects[0]
            .cached_stitches
            .iter()
            .filter(|c| matches!(c, StitchCommand::Stitch(_, _)))
            .count();

        let mut buf = Vec::new();
        if let Err(err) = write_stf(&mut buf, &doc) {
            panic!("write_stf failed: {err}");
        }
        assert_eq!(&buf[0..4], &STF_MAGIC);

        let mut loaded = match read_stf(Cursor::new(&buf)) {
            Ok(d) => d,
            Err(err) => panic!("read_stf failed: {err}"),
        };
        assert_eq!(loaded, doc);

        // Scale to 150% and regenerate at constant 0.40 mm density.
        loaded.scale_and_regenerate(1.5);
        let scaled_stitches = loaded.objects[0]
            .cached_stitches
            .iter()
            .filter(|c| matches!(c, StitchCommand::Stitch(_, _)))
            .count();

        // Constant 0.40 mm density over 1.5x dimensions yields roughly ~2x+ stitches.
        assert!(
            scaled_stitches as f64 > orig_stitches as f64 * 1.8,
            "expected constant density to grow stitch count on 150% scale: orig={orig_stitches}, scaled={scaled_stitches}"
        );
        let eff = resolve_effective_physics(
            &loaded.template,
            &loaded.fabric,
            &loaded.objects[0].overrides,
        );
        assert!((eff.tatami_row_spacing_mm - 0.40).abs() < 1e-9);
    }

    #[test]
    fn stf_detects_crc_corruption_and_invalid_magic() {
        let doc = sample_tatami_doc();
        let mut buf = Vec::new();
        if let Err(err) = write_stf(&mut buf, &doc) {
            panic!("write_stf failed: {err}");
        }

        // Corrupt last payload byte.
        let last = buf.len() - 1;
        buf[last] ^= 0xFF;
        assert!(matches!(
            read_stf(Cursor::new(&buf)),
            Err(StfError::ChecksumMismatch { .. })
        ));

        buf[0] = b'X';
        assert!(matches!(
            read_stf(Cursor::new(&buf)),
            Err(StfError::InvalidMagic)
        ));
    }
}
