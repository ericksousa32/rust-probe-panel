//! Read-only access to `/sys` and `/proc` under an injectable root.

use crate::reading::{Kind, State};
use model::{DataSource, SensorOrigin, SourceKind};
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

/// Far above any sensor attribute or `/proc/stat`.
const MAX_FILE_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone)]
pub struct SysRoot {
    root: PathBuf,
    /// File modes cannot simulate denial when tests run as root.
    #[cfg(test)]
    denied: Vec<String>,
}

impl SysRoot {
    pub fn system() -> Self {
        Self::new("/")
    }

    /// A tree laid out like `/`.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            #[cfg(test)]
            denied: Vec::new(),
        }
    }

    #[cfg(test)]
    pub(crate) fn deny(mut self, path: &str) -> Self {
        self.denied.push(path.to_owned());
        self
    }

    /// Trimmed content of `path`, given relative to the root.
    pub(crate) fn read(&self, path: &str) -> io::Result<String> {
        #[cfg(test)]
        if self.denied.iter().any(|d| d == path) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let mut bytes = Vec::new();
        File::open(self.root.join(path))?
            .take(MAX_FILE_BYTES)
            .read_to_end(&mut bytes)?;
        Ok(String::from_utf8_lossy(&bytes).trim().to_owned())
    }

    /// Text safe to show, at most 64 characters.
    pub(crate) fn name(&self, path: &str) -> Option<String> {
        let text: String = self
            .read(path)
            .ok()?
            .chars()
            .filter(|&c| !c.is_control() && !model::privileged::is_invisible(c))
            .take(64)
            .collect();
        (!text.is_empty()).then_some(text)
    }

    /// Reads an integer attribute and divides it by `scale`; `None` when the
    /// file is not there.
    pub(crate) fn measure(&self, path: &str, kind: Kind, scale: f64) -> Option<State> {
        Some(match self.read(path) {
            Ok(text) => text.parse::<i64>().map_or(State::Failed, |raw| {
                State::checked(kind, raw as f64 / scale)
            }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return None,
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => State::Restricted,
            Err(_) => State::Failed,
        })
    }

    /// Entry names in natural order; a missing directory is empty.
    pub(crate) fn list(&self, path: &str) -> Vec<String> {
        let Ok(entries) = fs::read_dir(self.root.join(path)) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .collect();
        names.sort_by_cached_key(|name| (number(name), name.clone()));
        names
    }

    pub(crate) fn exists(&self, path: &str) -> bool {
        self.root.join(path).exists()
    }

    /// Inode of `path`, following symlinks; `None` if it just went away.
    pub(crate) fn inode(&self, path: &str) -> Option<u64> {
        fs::metadata(self.root.join(path)).ok().map(|m| m.ino())
    }

    /// Content of an attribute that may not be there: empty when absent,
    /// `None` when it cannot be read.
    pub(crate) fn optional(&self, path: &str) -> Option<String> {
        match self.read(path) {
            Ok(text) => Some(text),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Some(String::new()),
            Err(_) => None,
        }
    }

    /// Follows symlinks and returns the path relative to the root.
    pub(crate) fn resolve(&self, path: &str) -> Option<String> {
        let root = self.root.canonicalize().ok()?;
        let real = self.root.join(path).canonicalize().ok()?;
        real.strip_prefix(root).ok()?.to_str().map(str::to_owned)
    }
}

/// First run of digits in `name`.
pub(crate) fn number(name: &str) -> u64 {
    name.chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .unwrap_or(0)
}

pub(crate) fn origin(
    kind: SourceKind,
    path: &str,
    chip: Option<&str>,
    label: Option<&str>,
) -> SensorOrigin {
    SensorOrigin {
        source: DataSource::new(kind, format!("/{path}")),
        chip: chip.map(str::to_owned),
        label: label.map(str::to_owned),
    }
}
