//! Exportação de relatórios.
//!
//! Etapa 1: serialização JSON com verificação de versão de schema. Markdown,
//! HTML e diff entre execuções chegam na Etapa 6.

use model::{Report, SCHEMA_VERSION};

/// Erros de exportação/importação de relatório.
#[derive(Debug, thiserror::Error)]
pub enum ReportError {
    #[error("JSON inválido")]
    Json(#[from] serde_json::Error),
    #[error("versão de schema {found} não suportada (máxima: {supported})")]
    UnsupportedSchema { found: u32, supported: u32 },
}

/// Serializa o relatório em JSON legível.
pub fn to_json(report: &Report) -> Result<String, ReportError> {
    Ok(serde_json::to_string_pretty(report)?)
}

/// Lê um relatório JSON, rejeitando schemas mais novos que o suportado.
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
