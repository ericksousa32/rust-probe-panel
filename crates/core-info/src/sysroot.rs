//! Read-only access to the system tree under an injectable root, so tests can
//! point the providers at fixtures.

use crate::{InventoryError, io_error};
use model::{DataSource, Field, SourceKind, field};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

/// Upper bound for a single file; far above anything the providers read.
const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;

/// Root of the file system the providers read from.
#[derive(Debug, Clone)]
pub struct SysRoot {
    root: PathBuf,
    /// Paths that behave as unreadable. File modes cannot simulate this in
    /// tests, because they do not apply when the tests run as root.
    #[cfg(test)]
    denied: Vec<String>,
}

impl SysRoot {
    /// The running system.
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

    /// Real location of `path`, given relative to the root (`sys/class/net`).
    fn locate(&self, path: &str) -> io::Result<PathBuf> {
        #[cfg(test)]
        if self.denied.iter().any(|d| d == path) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(self.root.join(path))
    }

    /// Opens a file without reading it, to find out whether it is accessible.
    pub(crate) fn open(&self, path: &str) -> io::Result<File> {
        File::open(self.locate(path)?)
    }

    /// File content with surrounding whitespace and NULs removed.
    pub(crate) fn read(&self, path: &str) -> io::Result<String> {
        let mut bytes = Vec::new();
        self.open(path)?
            .take(MAX_FILE_BYTES)
            .read_to_end(&mut bytes)?;
        Ok(String::from_utf8_lossy(&bytes)
            .trim_matches(|c: char| c.is_whitespace() || c == '\0')
            .to_owned())
    }

    /// Content of a file that is optional: any failure yields `None`.
    pub(crate) fn text(&self, path: &str) -> Option<String> {
        self.read(path).ok().filter(|t| !t.is_empty())
    }

    /// Reads and parses one value. Denied access becomes
    /// [`Field::Restricted`]; a missing or unparsable file, [`Field::Absent`].
    pub(crate) fn field<T>(&self, path: &str, parse: impl FnOnce(&str) -> Option<T>) -> Field<T> {
        match self.read(path) {
            Ok(text) => match parse(&text) {
                Some(value) => field(value, source(path)),
                None => Field::Absent,
            },
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                Field::restricted(source(path))
            }
            Err(_) => Field::Absent,
        }
    }

    /// Non-empty text value.
    pub(crate) fn string(&self, path: &str) -> Field<String> {
        self.field(path, non_empty)
    }

    /// Entry names of a directory, in natural order (`cpu2` before `cpu10`).
    pub(crate) fn list(&self, path: &str) -> io::Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in fs::read_dir(self.locate(path)?)? {
            if let Ok(name) = entry?.file_name().into_string() {
                names.push(name);
            }
        }
        names.sort_by_cached_key(|name| natural_key(name));
        Ok(names)
    }

    /// [`SysRoot::list`] for directories a system may not have: a missing one
    /// is empty, any other error is also empty but kept in `failure`, unless an
    /// earlier one is already there.
    pub(crate) fn list_or_note(
        &self,
        path: &str,
        failure: &mut Option<InventoryError>,
    ) -> Vec<String> {
        self.list(path).unwrap_or_else(|e| {
            if e.kind() != io::ErrorKind::NotFound {
                failure.get_or_insert_with(|| io_error(path, e));
            }
            Vec::new()
        })
    }

    /// Whether `path` is there. Being denied the answer counts as present, so
    /// that reading it then reports the restriction.
    pub(crate) fn exists(&self, path: &str) -> bool {
        match self.locate(path).and_then(|p| p.try_exists()) {
            Ok(found) => found,
            Err(e) => e.kind() == io::ErrorKind::PermissionDenied,
        }
    }

    /// Whether `path` is there; an error when the system does not let us know.
    pub(crate) fn probe(&self, path: &str) -> io::Result<bool> {
        self.locate(path)?.try_exists()
    }

    /// Final component of a symlink target (e.g. the driver of a device).
    pub(crate) fn link_name(&self, path: &str) -> Option<String> {
        let target = fs::read_link(self.root.join(path)).ok()?;
        target.file_name()?.to_str().map(str::to_owned)
    }

    /// Follows symlinks and returns the path relative to the root; `None` if
    /// it does not exist or leads outside the root.
    pub(crate) fn resolve(&self, path: &str) -> Option<String> {
        let root = self.root.canonicalize().ok()?;
        let real = self.root.join(path).canonicalize().ok()?;
        real.strip_prefix(root).ok()?.to_str().map(str::to_owned)
    }
}

/// Provenance of a path relative to the root.
pub(crate) fn source(path: &str) -> DataSource {
    let kind = if path.starts_with("sys/") {
        SourceKind::Sysfs
    } else if path.starts_with("proc/") {
        SourceKind::Procfs
    } else {
        SourceKind::File
    };
    DataSource::new(kind, format!("/{path}"))
}

pub(crate) fn non_empty(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// Parent of a `/`-separated relative path.
pub(crate) fn parent(path: &str) -> Option<&str> {
    Path::new(path).parent()?.to_str().filter(|p| !p.is_empty())
}

fn natural_key(name: &str) -> (String, u64, String) {
    let prefix: String = name.chars().take_while(|c| !c.is_ascii_digit()).collect();
    let digits: String = name[prefix.len()..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    (prefix, digits.parse().unwrap_or(0), name.to_owned())
}
