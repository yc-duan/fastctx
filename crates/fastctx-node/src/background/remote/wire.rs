//! One bounded request stream per active assignment. The reader owns an
//! entire frame even when a local stop, steer or tool completion wins a race.
use super::super::Answer;
use fastctx_net::data::{ReadHalf, WriteHalf};
use fastctx_types::memories::problems;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use tokio::sync::mpsc;

const MAX: usize = 8 * 1024 * 1024;
pub(super) const CLOSED: &str = problems::WORKBENCH;
pub(super) const INVALID: &str = "unexpected background task message";

#[derive(Serialize, Deserialize)]
pub(super) enum Request {
    Start { input: String },
    Steer { input: String },
    Stop,
    Close,
    Replied { id: u64, reply: Result<String, String> },
}

#[derive(Serialize, Deserialize)]
pub(super) enum Event {
    Ready { window: Option<u64> },
    Started,
    Steered(bool),
    Compacted,
    Tool { id: u64, name: String, input: Value },
    Finished(Answer),
    Failed(Problem),
}

#[derive(Serialize, Deserialize)]
pub(super) enum Problem {
    Closed,
    Login,
    Model,
    Limit,
    Busy,
    Failed,
}
impl Problem {
    pub fn of(why: &str) -> Self {
        match why {
            problems::WORKBENCH => Self::Closed,
            problems::LOGIN => Self::Login,
            problems::MODEL => Self::Model,
            problems::LIMIT => Self::Limit,
            problems::BUSY => Self::Busy,
            _ => Self::Failed,
        }
    }
    pub fn message(self) -> String {
        match self {
            Self::Closed => problems::WORKBENCH,
            Self::Login => problems::LOGIN,
            Self::Model => problems::MODEL,
            Self::Limit => problems::LIMIT,
            Self::Busy => problems::BUSY,
            Self::Failed => problems::UNFINISHED,
        }
        .into()
    }
}

pub(super) async fn read<T: DeserializeOwned>(mut input: ReadHalf, sender: mpsc::Sender<T>) -> Result<(), String> {
    loop {
        let size: usize = input.hear().await?;
        if !(1..=MAX).contains(&size) {
            return Err(INVALID.into());
        }
        let mut buf = Vec::new();
        input
            .take(size as u64, |bytes| {
                buf.extend_from_slice(bytes);
                Ok(())
            })
            .await?;
        let frame = serde_json::from_slice(&buf).map_err(|_| INVALID)?;
        sender.send(frame).await.map_err(|_| CLOSED)?;
    }
}
pub(super) async fn send(output: &mut WriteHalf, value: impl Serialize) -> Result<(), String> {
    let bytes = serde_json::to_vec(&value).map_err(|_| INVALID)?;
    if bytes.len() > MAX {
        return Err("the background task message is too large".into());
    }
    output.say(&bytes.len()).await?;
    output.send(&bytes).await
}
