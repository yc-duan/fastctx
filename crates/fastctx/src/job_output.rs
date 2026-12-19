//! A read-only view of a job's output. Only the original executor or
//! the conversation holding a verified archive serves the lines.

use anyhow::{bail, ensure};
use fastctx_client::World;
use fastctx_types::{
    JobId,
    access::Written,
    lines::{Decoding, Extent, OutputArchive, Request, Result as Page},
};
use std::io::Write as _;

#[derive(clap::Args)]
pub struct Args {
    /// Job id or JOB@MACHINE when the id is ambiguous.
    job: String,
    /// First line to show, numbered from 1.
    #[arg(long, value_parser=clap::value_parser!(u64).range(1..), conflicts_with="tail")]
    from: Option<u64>,
    /// Start with the last N lines. Zero follows only new output.
    #[arg(long)]
    tail: Option<u64>,
    /// Stop after reading this many lines.
    #[arg(long, value_parser=clap::value_parser!(u64).range(1..))]
    lines: Option<u64>,
    /// Print only lines containing this literal text, with line numbers.
    #[arg(long)]
    find: Option<String>,
    /// Display the separate error log of a job with split streams.
    #[arg(long)]
    stderr: bool,
    /// Keep reading until the log closes.
    #[arg(short = 'f', long)]
    follow: bool,
    /// Emit newline-delimited JSON with one record per line.
    #[arg(long)]
    json: bool,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let (id, at) = match args.job.split_once('@') {
        Some((job, name)) => (JobId::try_from(job)?, Some(Written::parse(name)?)),
        None => (JobId::try_from(args.job.as_str())?, None),
    };
    let world = World::here()?;
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
        let (machine,job)=world.job(&id,at.as_ref()).await?;
        let path=if args.stderr { job.stderr.as_ref().ok_or_else(||anyhow::anyhow!("this job has a single merged log"))? } else { &job.output };
        let archive=job.owner.resident().map(|owner|Box::new(OutputArchive{owner:owner.clone(),executor:machine.name.clone()}));
        let decoding=Decoding::Output{job:id.clone(),archive};
        let opened=world.open_lines(Some(machine.clone()),path.clone(),decoding).await?;
        let Page::Opened{source,extent,..}=opened.result else {bail!("expected a line source")};
        let result=read(&world,&machine,&source,extent,&args).await;
        let _=world.lines(machine.clone(),Request::Close{source}).await;
        let complete=result?;
        let finished=if complete && job.end.is_none() {
            let (_,updated)=world.job(&id,Some(&machine)).await?;
            ensure!(updated.owner==job.owner && updated.started_at==job.started_at,"job identity changed");
            updated
        } else {job};
        let loss=if args.stderr {finished.stderr_lost}else{finished.output_lost};
        if args.json {
            println!("{}",serde_json::json!({"job":id,"machine":machine,"complete":complete,"exit":finished.exit,"end":finished.end,"lost":loss}));
        } else if let Some(exit)=finished.exit {
            eprintln!("{id} on {machine} {}",exit.status);
        } else if let Some(end)=finished.end {
            eprintln!("{id} on {machine} {:?}",end.how);
        }
        if let Some(lost)=loss {
            bail!("the log retained only {} bytes: {}",lost.kept_bytes,lost.error);
        }
        Ok(())
    })
}

async fn read(world: &World, machine: &Written, source: &str, mut extent: Extent, args: &Args) -> anyhow::Result<bool> {
    let mut cursor = args.tail.map_or_else(|| args.from.unwrap_or(1) - 1, |n| extent.length.saturating_sub(n));
    let end = args.lines.map_or(u64::MAX, |count| cursor.saturating_add(count));
    let mut output = crate::output::out();
    loop {
        // The last logical row may still grow. Emit it exactly once.
        let available = if args.follow && !extent.complete { extent.length.saturating_sub(1) } else { extent.length };
        let until = available.min(end);
        while cursor < until {
            let req = Request::Read { source: source.into(), start: cursor, count: (until - cursor).min(256) };
            let Page::Lines { start, lines, .. } = world.lines(machine.clone(), req).await?.result else {
                bail!("expected output lines")
            };
            ensure!(start == cursor && !lines.is_empty(), "output changed while reading line {}", cursor + 1);
            for line in lines {
                cursor += 1;
                if args.find.as_ref().is_some_and(|query| !line.contains(query)) {
                    continue;
                }
                if args.json {
                    writeln!(output, "{}", serde_json::json!({"line":cursor,"text":line}))?;
                } else if args.find.is_some() {
                    writeln!(output, "{cursor}  {line}")?;
                } else {
                    writeln!(output, "{line}")?;
                }
            }
        }
        output.flush()?;
        if !args.follow || cursor >= end || extent.complete {
            return Ok(extent.complete);
        }
        let req = Request::Changed { source: source.into(), version: extent.version };
        let Page::Changed { extent: next, .. } = world.lines(machine.clone(), req).await?.result else {
            bail!("expected a change to the log")
        };
        ensure!(next.length >= extent.length, "job output was truncated while following");
        extent = next;
    }
}
