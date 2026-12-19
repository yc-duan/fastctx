//! Messages may race a delivery receipt on another device. Retry only an
//! explicit revision conflict and keep the original message id.
use super::{Answer, CHANGED, Error, Reader};
use fastctx_types::memories::dialogue::{self, Dialogue, Update};

impl Reader<'_> {
    pub(super) async fn dialogue(&self, key: String) -> Result<Answer, Error> {
        self.project(&key)?;
        let (_, dialogue) = self.read::<Dialogue>(&dialogue::key(&key)).await?;
        Ok(Answer::Dialogue { key, dialogue: dialogue.unwrap_or_default() })
    }

    pub(super) async fn tell(&self, key: String, expected: u64, id: String, text: String) -> Result<Answer, Error> {
        self.project(&key)?;
        let key = dialogue::key(&key);
        let change = Update::Send { settings: expected, id, text };
        for _ in 0..4 {
            let (version, _) = self.read::<Dialogue>(&key).await?;
            match self.write(&key, version, &change).await {
                Err(Error::Other(reason)) if reason == CHANGED => continue,
                result => return result,
            }
        }
        Err(Error::Other(CHANGED.into()))
    }
}
