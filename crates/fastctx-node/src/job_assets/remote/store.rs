//! Reuse the conversation's immutable job-output stream as the resume
//! ledger. Facts become visible only after the bytes and end are durable.

use super::{Arc, Header, Link, Node, PIECE, Positions, Transfer};
use fastctx_content::v2::{JobFacts, JobOutput, Kind as _, LEASE, Library, Signer, Write, Writer};
use sha2::{Digest, Sha256};
use std::io;

pub(super) struct Archive {
    library: Library,
    output: Writer<JobOutput>,
    signer: Arc<dyn Signer>,
    scope: String,
    holding: i64,
    name: String,
    pub positions: Positions,
    out_hash: Sha256,
    err_hash: Sha256,
}

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl Archive {
    pub(super) fn open(node: &Arc<Node>, transfer: &Transfer, header: &Header) -> Result<Self, String> {
        let kept = node.assets.as_ref().ok_or("no local conversation library")?;
        let library = &kept.library;
        let (scope, holding) = super::super::conversation_writable(node, library, &transfer.capture.resident)?
            .ok_or("the conversation output stream is not writable here yet")?;
        let output = Writer::<JobOutput>::new(library, &scope, JobOutput::STREAM).map_err(error)?.in_holding(holding);
        let mut store = Self {
            library: library.clone(),
            output,
            signer: kept.signer(),
            scope,
            holding,
            name: transfer.name(),
            positions: Positions::default(),
            out_hash: Sha256::new(),
            err_hash: Sha256::new(),
        };
        store.resume("output", transfer.capture.output.size)?;
        if let Some(stderr) = &header.stderr {
            store.resume("stderr", stderr.size)?;
        }
        Ok(store)
    }

    fn advance(&mut self, part: &str, bytes: &[u8]) {
        if part == "stderr" {
            self.err_hash.update(bytes);
            self.positions.stderr += bytes.len() as u64;
        } else {
            self.out_hash.update(bytes);
            self.positions.output += bytes.len() as u64;
        }
    }

    fn at(&self, part: &str) -> u64 {
        if part == "stderr" { self.positions.stderr } else { self.positions.output }
    }

    fn item(&self, part: &str) -> Vec<u8> {
        format!("{}/{part}/{:016x}", self.name, self.at(part)).into_bytes()
    }

    /// Rehash only the prefix already committed on this computer. A local
    /// interruption after a blob write cannot cause it to be counted twice.
    fn resume(&mut self, part: &str, size: u64) -> Result<(), String> {
        while self.at(part) < size {
            let key = self.item(part);
            let Some(row) = self.library.item(&self.scope, JobOutput::STREAM, &key).map_err(error)? else { break };
            let [object] = row.objects.as_slice() else { return Err("invalid archived job output reference".into()) };
            if object.size != PIECE.min(size - self.at(part)) {
                return Err("unexpected job output block size".into());
            }
            let bytes = self.library.read(&object.hash, 0, object.size as u32).map_err(error)?;
            if bytes.len() as u64 != object.size {
                return Err("incomplete local job output".into());
            }
            self.advance(part, &bytes);
        }
        Ok(())
    }

    pub(super) fn write(&mut self, part: &str, bytes: &[u8]) -> Result<(), String> {
        let item = self.item(part);
        let lease = self.library.put(&mut io::Cursor::new(bytes), "job-output", LEASE).map_err(error)?;
        let value = serde_json::to_vec(&serde_json::json!({
            "job":self.name, "part":part, "offset":self.at(part), "length":bytes.len(),
        }))
        .map_err(error)?;
        self.output
            .write_all(
                vec![Write { order: item.clone(), item, value: Some(value), objects: vec![lease.object] }],
                vec![lease],
                false,
                self.signer.clone(),
            )
            .map_err(error)?;
        self.advance(part, bytes);
        Ok(())
    }

    pub(super) fn finish(
        self,
        node: &Arc<Node>,
        link: &Link,
        transfer: &Transfer,
        header: &Header,
    ) -> Result<(), String> {
        if !transfer.valid(node, link) {
            return Err("the output transfer lost permission".into());
        }
        let expected = &transfer.capture.output;
        if expected.size != self.positions.output
            || expected.sha256 != format!("{:x}", self.out_hash.finalize())
            || header.stderr.as_ref().is_some_and(|expected| {
                expected.size != self.positions.stderr || expected.sha256 != format!("{:x}", self.err_hash.finalize())
            })
        {
            return Err("the completed output did not match its fingerprint".into());
        }
        let target = super::super::conversation_writable(node, &self.library, &transfer.capture.resident)?;
        if target != Some((self.scope.clone(), self.holding)) {
            return Err("the conversation moved during collection".into());
        }
        let mut missing = Vec::new();
        if header.job.output_lost.is_some() {
            missing.push("output");
        }
        if header.job.stderr_lost.is_some() {
            missing.push("stderr");
        }
        let end = serde_json::to_vec(&serde_json::json!({
            "job":self.name, "end":true, "output":self.positions.output, "stderr":self.positions.stderr, "missing":missing,
        })).map_err(error)?;
        let item = format!("{}/end", self.name).into_bytes();
        if self.output.read(&item).map_err(error)?.as_ref() != Some(&end) {
            self.output
                .write_all(
                    vec![Write { order: item.clone(), item, value: Some(end), objects: Vec::new() }],
                    Vec::new(),
                    true,
                    self.signer.clone(),
                )
                .map_err(error)?;
        }
        let writer = Writer::<JobFacts>::new(&self.library, &self.scope, JobFacts::STREAM)
            .map_err(error)?
            .in_holding(self.holding);
        let item = self.name.into_bytes();
        if writer.read(&item).map_err(error)?.is_none() {
            let job = &header.job;
            let mut record = serde_json::to_value(job).map_err(error)?;
            let mut leases = Vec::new();
            if fastctx_types::json_size(&record).map_err(error)? > super::super::FACTS_BYTES {
                record["script"] = serde_json::json!({ "in_object": true, "bytes": job.script.len() });
                leases.push(self.library.put(&mut job.script.as_bytes(), "job-script", LEASE).map_err(error)?);
            }
            let value = Some(serde_json::to_vec(&record).map_err(error)?);
            let objects = leases.iter().map(|lease| lease.object).collect();
            writer
                .write_all(vec![Write { order: item.clone(), item, value, objects }], leases, true, self.signer)
                .map_err(error)?;
        }
        Ok(())
    }
}
