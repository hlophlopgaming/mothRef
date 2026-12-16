// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only file, ZIP-entry and journal-range sources share the import path.
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::PathBuf,
};

/// A worker can preview several entries without reopening the ZIP directory.
pub struct ZipImages(zip::ZipArchive<File>);

impl ZipImages {
    fn archive(file: File) -> io::Result<Self> {
        if file.metadata()?.len() > moth_io::MAX_INPUT_BYTES * 4 {
            return Err(io::Error::other("ZIP archive exceeds 1 GiB"));
        }
        zip::ZipArchive::new(file)
            .map(Self)
            .map_err(io::Error::other)
    }

    /// List supported entries in archive order without extracting files to disk.
    pub fn open(path: &std::path::Path) -> io::Result<(Self, Vec<String>)> {
        let archive = Self::archive(File::open(path)?)?;
        let mut names = Vec::new();
        for index in 0..archive.0.len() {
            let entry = archive.0.by_index_data(index).map_err(io::Error::other)?;
            let Ok(name) = entry.name() else { continue };
            if entry.is_file()
                && !entry.encrypted()
                && entry.size() <= moth_io::MAX_INPUT_BYTES
                && entry.enclosed_name().is_some()
                && matches!(
                    entry.compression(),
                    zip::CompressionMethod::Stored | zip::CompressionMethod::Deflated
                )
                && !name
                    .split('/')
                    .any(|part| part == "__MACOSX" || part.starts_with("._"))
                && std::path::Path::new(name.as_ref())
                    .extension()
                    .is_some_and(|ext| {
                        crate::IMAGE_EXTENSIONS
                            .iter()
                            .any(|suffix| ext.eq_ignore_ascii_case(suffix))
                    })
            {
                if names.len() >= crate::MAX_IMPORT_FILES {
                    return Err(io::Error::other("too many images in ZIP"));
                }
                names.push(name.into_owned());
            }
        }
        if names.is_empty() {
            return Err(io::Error::other("no supported images in ZIP"));
        }
        Ok((archive, names))
    }

    /// Bound both advertised and actual decompressed size.
    pub fn read(&mut self, member: &str) -> io::Result<Vec<u8>> {
        let mut entry = self.0.by_name(member).map_err(io::Error::other)?;
        if entry.is_dir() || entry.size() > moth_io::MAX_INPUT_BYTES {
            return Err(io::Error::other(
                "ZIP image exceeds input limit or is a directory",
            ));
        }
        let mut bytes = Vec::new();
        (&mut entry)
            .take(moth_io::MAX_INPUT_BYTES + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > moth_io::MAX_INPUT_BYTES {
            return Err(io::Error::other("ZIP image exceeds input limit"));
        }
        Ok(bytes)
    }
}

#[derive(Clone)]
pub(crate) struct Source {
    pub path: PathBuf,
    pub range: Option<moth_format::board::Blob>,
    pub member: Option<String>,
    /// Name shown for the image instead of the file's own (a reduced copy keeps the
    /// name of the file it was made from).
    pub label: Option<String>,
    /// Set for a copy staged in the board's recovery folder (pasted pixels, a
    /// download, a reduced image): where the copy came from, if anywhere. Images read
    /// straight from `path` came from that file, or from `member` inside it.
    pub staged: Option<Option<moth_scene::Source>>,
}

impl Source {
    pub fn open(&self) -> io::Result<Box<dyn moth_format::ReadSeek>> {
        let mut file = File::open(&self.path)?;
        if let Some(member) = &self.member {
            let bytes = ZipImages::archive(file)?.read(member)?;
            return Ok(Box::new(io::Cursor::new(bytes)));
        }
        let Some(range) = self.range else {
            return Ok(Box::new(file));
        };
        let end = range
            .offset
            .checked_add(range.length)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid original range"))?;
        if end > file.metadata()?.len() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "truncated original range",
            ));
        }
        file.seek(SeekFrom::Start(range.offset))?;
        Ok(Box::new(Range {
            file,
            range,
            position: 0,
        }))
    }
}

struct Range {
    file: File,
    range: moth_format::board::Blob,
    position: u64,
}

impl Read for Range {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let length = (self.range.length - self.position).min(bytes.len() as u64) as usize;
        let count = self.file.read(&mut bytes[..length])?;
        self.position += count as u64;
        Ok(count)
    }
}

impl Seek for Range {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let position = match from {
            SeekFrom::Start(offset) => i128::from(offset),
            SeekFrom::Current(offset) => i128::from(self.position) + i128::from(offset),
            SeekFrom::End(offset) => i128::from(self.range.length) + i128::from(offset),
        };
        if position < 0 || position > i128::from(self.range.length) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "seek outside original range",
            ));
        }
        self.file
            .seek(SeekFrom::Start(self.range.offset + position as u64))?;
        self.position = position as u64;
        Ok(self.position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zip_sources_read_only_the_selected_entry_and_reject_oversized_images() {
        use std::io::Write;
        let path = std::env::temp_dir().join(format!("mothref-zip-{}.zip", uuid::Uuid::now_v7()));
        let mut archive = zip::ZipWriter::new(File::create(&path).unwrap());
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        archive.start_file("folder/кот#.png", options).unwrap();
        archive.write_all(b"original image bytes").unwrap();
        for name in [
            "notes.txt",
            "folder/001.WEBP",
            "__MACOSX/._001.png",
            "../bad.png",
        ] {
            archive.start_file(name, options).unwrap();
            archive.write_all(b"data").unwrap();
        }
        archive.start_file("large.png", options).unwrap();
        io::copy(
            &mut io::repeat(0).take(moth_io::MAX_INPUT_BYTES + 1),
            &mut archive,
        )
        .unwrap();
        archive.finish().unwrap();
        let (_, names) = ZipImages::open(&path).unwrap();
        assert_eq!(names, ["folder/кот#.png", "folder/001.WEBP"]);
        let store = crate::DesktopStorage::default();
        let handle = store
            .register_zip(path.clone(), "folder/кот#.png".into())
            .unwrap();
        use moth_format::Storage;
        let mut bytes = Vec::new();
        store.open(handle).unwrap().read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"original image bytes");
        assert_eq!(store.source_name(handle), "кот#.png");
        assert!(store.append(handle).is_err());
        assert!(store.sync(handle).is_err());
        let large = store
            .register_zip(path.clone(), "large.png".into())
            .unwrap();
        assert!(store.open(large).is_err());
        let missing = store
            .register_zip(path.clone(), "missing.png".into())
            .unwrap();
        assert!(store.open(missing).is_err());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn ranges_isolate_reads_seeks_and_independent_cursors() {
        let path = std::env::temp_dir().join(format!("mothref-range-{}", uuid::Uuid::now_v7()));
        std::fs::write(&path, b"prefixIMAGEsuffix").unwrap();
        let source = Source {
            member: None,
            label: None,
            staged: None,
            path: path.clone(),
            range: Some(moth_format::board::Blob {
                offset: 6,
                length: 5,
            }),
        };
        let mut first = source.open().unwrap();
        let mut second = source.open().unwrap();
        assert_eq!(first.seek(SeekFrom::End(0)).unwrap(), 5);
        assert_eq!(first.seek(SeekFrom::End(-2)).unwrap(), 3);
        let mut bytes = Vec::new();
        first.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"GE");
        assert_eq!(first.read(&mut [0; 10]).unwrap(), 0);
        assert!(first.seek(SeekFrom::Current(1)).is_err());
        assert!(first.seek(SeekFrom::Start(6)).is_err());
        assert!(first.seek(SeekFrom::End(-6)).is_err());
        assert_eq!(first.seek(SeekFrom::Current(-5)).unwrap(), 0);
        bytes.clear();
        second.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"IMAGE");
        drop(first);
        drop(second);
        std::fs::write(&path, b"short").unwrap();
        assert!(matches!(source.open(), Err(e) if e.kind() == io::ErrorKind::UnexpectedEof));
        let overflow = Source {
            member: None,
            label: None,
            staged: None,
            path: path.clone(),
            range: Some(moth_format::board::Blob {
                offset: u64::MAX,
                length: 1,
            }),
        };
        assert!(matches!(overflow.open(), Err(e) if e.kind() == io::ErrorKind::InvalidInput));
        std::fs::remove_file(path).unwrap();
    }
}
