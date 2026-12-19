//! Write portable names and original UTF-8 bytes. Each member is described
//! in the manifest so extracted files can be checked independently.

use super::{Source, TownRecord};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::{self, Write};
use std::path::Path;
use tempfile::NamedTempFile;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

#[derive(Serialize)]
struct Member {
    path: String,
    version: u64,
    bytes: usize,
    sha256: String,
}

#[derive(Serialize)]
struct Manifest<'a> {
    format: u8,
    source: &'a Source,
    files: &'a [Member],
}

pub(super) struct Package {
    zip: ZipWriter<NamedTempFile>,
    files: Vec<Member>,
}

impl Package {
    pub fn start(directory: &Path) -> io::Result<Self> {
        let file = tempfile::Builder::new().prefix("export-").suffix(".zip").tempfile_in(directory)?;
        Ok(Self { zip: ZipWriter::new(file), files: Vec::new() })
    }

    pub fn project(&mut self, project: &TownRecord) -> io::Result<()> {
        let record = &project.record;
        let version = u64::from(record.version);
        self.add("description.md", version, record.description.as_bytes())?;
        self.add("instructions.md", version, record.what.as_bytes())?;
        let fields = serde_json::json!({
            "project": project.town,
            "version": version,
            "name": record.name,
            "machines": record.machines,
            "places": record.places,
            "canon": record.canon,
            "updated": record.at,
        });
        self.add("project.json", version, &serde_json::to_vec_pretty(&fields)?)
    }

    pub fn note(&mut self, name: &str, version: u64, text: &str) -> io::Result<()> {
        self.add(&format!("notes/{name}.md"), version, text.as_bytes())
    }

    fn write(&mut self, name: &str, body: &[u8]) -> io::Result<()> {
        let options =
            SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).unix_permissions(0o600);
        self.zip.start_file(name, options)?;
        self.zip.write_all(body)
    }

    fn add(&mut self, path: &str, version: u64, body: &[u8]) -> io::Result<()> {
        self.write(path, body)?;
        self.files.push(Member {
            path: path.to_owned(),
            version,
            bytes: body.len(),
            sha256: format!("{:x}", Sha256::digest(body)),
        });
        Ok(())
    }

    pub fn finish(mut self, source: &Source) -> io::Result<NamedTempFile> {
        let manifest = Manifest { format: 1, source, files: &self.files };
        self.write("manifest.json", &serde_json::to_vec_pretty(&manifest)?)?;
        let file = self.zip.finish()?;
        file.as_file().sync_all()?;
        Ok(file)
    }
}
