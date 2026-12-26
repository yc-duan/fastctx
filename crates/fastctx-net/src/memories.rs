//! Memory uses the account's existing record transport, including phone
//! clients. A grant to use someone else's login never opens this collection.

pub mod routing;

use crate::{
    directory::{Directory, Member},
    link::Link,
    storage,
};
use fastctx_types::{
    AccountName, MachineName,
    account_records::{Request, Response},
    memories::{Book, KIND, Project, SETTINGS, STATUS, Settings, Status},
};
use serde::{Serialize, de::DeserializeOwned};

pub fn private(directory: &Directory, account: &AccountName, machine: &MachineName) -> bool {
    directory.member(machine).is_some_and(|m| {
        storage::owned(m, account)
            && !directory.shares.iter().any(|share| share.machine == m.name && share.account != *account)
    })
}

pub fn runner<'a>(directory: &'a Directory, account: &AccountName, device: &str) -> Option<&'a Member> {
    storage::computer(directory, account, device).filter(|m| private(directory, account, &m.name))
}

pub fn projects(directory: &Directory, account: &AccountName) -> impl Iterator<Item = Project> {
    directory
        .projects
        .iter()
        .filter(|p| directory.in_project(account, &p.town))
        .map(|p| Project { id: p.town.clone(), name: p.name.clone() })
}

pub async fn read<T: DeserializeOwned>(
    link: &Link,
    account: &AccountName,
    key: &str,
) -> Result<(Option<u64>, Option<T>), String> {
    let request = Request::Read { kind: KIND.into(), key: key.into() };
    let Response::Read { record } = link.account_records(account, request).await? else {
        return Err("the hub did not return the requested memory".into());
    };
    let version = record.as_ref().map(|r| r.metadata.version);
    let value = record
        .filter(|r| !r.metadata.deleted)
        .map(|r| serde_json::from_value(r.body).map_err(|e| e.to_string()))
        .transpose()?;
    Ok((version, value))
}

pub async fn settings(link: &Link, account: &AccountName) -> Result<(Option<u64>, Option<Settings>), String> {
    read(link, account, SETTINGS).await
}

pub async fn status(link: &Link, account: &AccountName) -> Result<(Option<u64>, Status), String> {
    let (version, value) = read(link, account, STATUS).await?;
    Ok((version, value.unwrap_or_default()))
}

pub async fn book(link: &Link, account: &AccountName, project: Option<Project>) -> Result<(Option<u64>, Book), String> {
    let blank = Book { project, ..Book::default() };
    let (version, value) = read::<Book>(link, account, blank.key()).await?;
    let Some(mut current) = value else {
        return Ok((version, blank));
    };
    if current.key() != blank.key() {
        return Err("the memory collection belongs to another project".into());
    }
    // A renamed project keeps its identity and the name from the directory.
    current.project = blank.project;
    Ok((version, current))
}

/// Fill just the requested topic bodies. The hub verifies the directory
/// version and applies the source and ownership filters on every page.
pub async fn fill(link: &Link, account: &AccountName, version: Option<u64>, book: &mut Book) -> Result<(), String> {
    loop {
        let ids = book.missing();
        if ids.is_empty() {
            return Ok(());
        }
        let v = version.ok_or("a detached memory has no directory version")?;
        let response = link.account_records(account, book.request_page(v, &ids)).await?;
        book.fill_page(v, &ids, response)?;
    }
}

/// A conflict cannot be retried by overwriting a user's newer correction.
pub async fn write(
    link: &Link,
    account: &AccountName,
    key: &str,
    expected: Option<u64>,
    value: &impl Serialize,
) -> Result<u64, String> {
    let body = serde_json::to_value(value).map_err(|e| e.to_string())?;
    let request = Request::Write { kind: KIND.into(), key: key.into(), expected, body };
    match link.account_records(account, request).await? {
        Response::Written { metadata } => Ok(metadata.version),
        Response::Conflict { .. } => Err("memories changed while being updated".into()),
        _ => Err("the hub did not acknowledge the memory update".into()),
    }
}
