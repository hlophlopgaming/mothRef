// SPDX-License-Identifier: GPL-3.0-or-later
//! Device-local reference metadata, separate from portable board contents.
use super::super::DesktopStorage;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::{self, Read},
    path::Path,
};
const LIMIT: usize = 8 * 1024 * 1024;

/// A named viewport in board coordinates.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bookmark {
    /// Display name chosen by the user.
    pub name: String,
    /// Camera origin in board units.
    pub origin: [f32; 2],
    /// Logical points per board unit.
    pub zoom: f32,
    /// Size in points for the thumbnail.
    pub size: [f32; 2],
}

/// Per-board library data. Keys are stable item UUIDs.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct References {
    /// Comma-separated image tags.
    pub tags: BTreeMap<String, String>,
    /// Slots one through nine.
    pub views: [Option<Bookmark>; 9],
}
fn filename(path: &Path) -> io::Result<String> {
    let path = path.canonicalize()?;
    Ok(format!(
        "references/{}.json",
        blake3::hash(path.as_os_str().as_encoded_bytes()).to_hex()
    ))
}
impl References {
    fn validate(&self) -> io::Result<()> {
        if self.views.iter().flatten().any(|b| {
            b.name.len() > 256
                || !(0.00001..=100000.).contains(&b.zoom)
                || b.origin.iter().any(|x| !x.is_finite() || x.abs() > 1e15)
                || b.size.iter().any(|x| !(1.0..=100000.).contains(x))
        }) || self
            .tags
            .iter()
            .any(|(id, t)| uuid::Uuid::parse_str(id).is_err() || t.len() > 1024)
        {
            return Err(io::Error::other("Invalid local reference data"));
        }
        Ok(())
    }
    /// Read on a worker, preserving unreadable data for recovery.
    pub fn load(storage: &DesktopStorage, path: &Path) -> io::Result<Self> {
        let file = match std::fs::File::open(storage.base_directory()?.join(filename(path)?)) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        let mut bytes = Vec::new();
        file.take(LIMIT as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > LIMIT {
            return Err(io::Error::other("Local reference data exceeds budget"));
        }
        let data: Self = serde_json::from_slice(&bytes)?;
        data.validate()?;
        Ok(data)
    }
    /// Atomically replace one local record on the storage worker.
    pub fn save(&self, storage: &DesktopStorage, path: &Path) -> io::Result<()> {
        self.validate()?;
        super::write_file(storage, &filename(path)?, &serde_json::to_vec(self)?, LIMIT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_views_survive_reopen_and_invalid_replacements() {
        let root = std::env::temp_dir().join(uuid::Uuid::now_v7().to_string());
        std::fs::create_dir(&root).unwrap();
        let storage = DesktopStorage::in_directory(root.clone());
        let board = root.join("board.moth");
        std::fs::write(&board, []).unwrap();
        let mut data = References::default();
        data.views[8] = Some(Bookmark {
            name: "Голова".into(),
            origin: [-10., 5.],
            size: [1024., 768.],
            zoom: 3.,
        });
        data.save(&storage, &board).unwrap();
        data.views[8].as_mut().unwrap().zoom = 0.;
        assert!(data.save(&storage, &board).is_err());
        let reopened = References::load(&storage, &board).unwrap();
        assert_eq!(reopened.views[8].as_ref().unwrap().zoom, 3.);
        std::fs::remove_dir_all(root).unwrap();
    }
}
