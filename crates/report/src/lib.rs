//! Report export.
//!
//! Stage 1: JSON serialization with schema version check. Markdown, HTML and
//! run-to-run diff arrive in stage 6.

use model::{Report, SCHEMA_VERSION};

/// Report export/import errors.
#[derive(Debug, thiserror::Error)]
pub enum ReportError {
    #[error("invalid JSON")]
    Json(#[from] serde_json::Error),
    #[error("unsupported schema version {found} (maximum: {supported})")]
    UnsupportedSchema { found: u32, supported: u32 },
}

/// Serializes the report as pretty-printed JSON.
pub fn to_json(report: &Report) -> Result<String, ReportError> {
    Ok(serde_json::to_string_pretty(report)?)
}

/// Reads a JSON report, rejecting schemas newer than the supported one.
pub fn from_json(json: &str) -> Result<Report, ReportError> {
    #[derive(serde::Deserialize)]
    struct Header {
        schema_version: u32,
    }
    let header: Header = serde_json::from_str(json)?;
    if header.schema_version > SCHEMA_VERSION {
        return Err(ReportError::UnsupportedSchema {
            found: header.schema_version,
            supported: SCHEMA_VERSION,
        });
    }
    Ok(serde_json::from_str(json)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_roundtrip() {
        let report = Report::new("0.1.0");
        let back = from_json(&to_json(&report).unwrap()).unwrap();
        assert_eq!(back, report);
    }

    #[test]
    fn rejects_newer_schema() {
        let json = format!(
            r#"{{"schema_version":{},"generated_at":0,"tool_version":"x"}}"#,
            SCHEMA_VERSION + 1
        );
        assert!(matches!(
            from_json(&json),
            Err(ReportError::UnsupportedSchema { .. })
        ));
    }

    #[test]
    fn rejects_invalid_json() {
        assert!(matches!(from_json("{"), Err(ReportError::Json(_))));
    }
}
