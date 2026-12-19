//! A completed project record has two attestations. The hub signs the full
//! record. Keeping only the editor's original locations and encoding lets a
//! reader also verify the editor's signature without storing a second copy
//! of the project's description.

use super::Entry;
use crate::sign::{Domain, PublicKey, Signature};
use fastctx_types::MachineName;
use fastctx_types::project::{Listing, Location, Record};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Submission {
    key: PublicKey,
    signature: Signature,
    machines: Vec<MachineName>,
    places: Vec<Listing>,
    canon: Option<Location>,
    pretty: bool,
}

impl Submission {
    /// Bind the editor's signed record to the completion by the hub.
    pub fn new(entry: &Entry, original: Record, signature: Signature) -> Result<Box<Self>, String> {
        if entry.files.len() != 1 || entry.machines.as_ref() != Some(&original.machines) {
            return Err("a project record must name the machines in its ledger entry".into());
        }
        Ok(Box::new(Self {
            key: entry.key,
            signature,
            machines: original.machines,
            places: original.places,
            canon: original.canon,
            pretty: entry.files[0].bytes.0.ends_with(b"\n"),
        }))
    }

    pub(super) fn verify(&self, completed: &Entry) -> Result<(), String> {
        let [file] = completed.files.as_slice() else {
            return Err("a project submission must have one record".into());
        };
        let mut record: Record = serde_json::from_slice(&file.bytes.0).map_err(|e| e.to_string())?;
        if file.path != fastctx_types::project::record_path(record.version)
            || completed.machines.as_ref() != Some(&record.machines)
        {
            return Err("a completed entry does not match its project record".into());
        }
        record.machines.clone_from(&self.machines);
        record.places.clone_from(&self.places);
        record.canon.clone_from(&self.canon);
        let mut editor = completed.clone();
        editor.submission = None;
        editor.key = self.key;
        editor.machines = Some(self.machines.clone());
        editor.files[0].bytes.0 = if self.pretty {
            let mut bytes = serde_json::to_vec_pretty(&record).map_err(|e| e.to_string())?;
            bytes.push(b'\n');
            bytes
        } else {
            serde_json::to_vec(&record).map_err(|e| e.to_string())?
        };
        let bytes = serde_json::to_vec(&editor).map_err(|e| e.to_string())?;
        self.key.verify(Domain::Ledger, &bytes, &self.signature).map_err(|e| format!("project submission: {e}"))
    }
}
