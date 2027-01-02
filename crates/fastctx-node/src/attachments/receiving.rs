//! A data line carries bytes, not the verdict. Keep the writer's exact
//! refusal separate from a lost connection for both storage and host uploads.
use super::*;

impl Arriving {
    pub(super) async fn receive(self, stream: &mut Stream, resumes: bool) -> Result<Self, Failure> {
        let size = self.attachment.file.size;
        if resumes {
            stream.say(&UploadStart { from: self.received }).await.map_err(broke)?;
        }
        let skip = Skipping(if resumes { 0 } else { self.received });
        let wanted = if resumes { size - self.received } else { size };
        let ((arriving, _, refused), taken) = stream
            .take_writing(wanted, (self, skip, None), |(arriving, skip, refused), bytes| {
                arriving.write(skip.past(bytes)).map_err(|error| {
                    let reason = error.message.clone();
                    *refused = Some(error);
                    reason
                })
            })
            .await
            .map_err(failure)?;
        if let Err(why) = taken {
            return Err(refused.unwrap_or_else(|| broke(why)));
        }
        if stream.hear_step::<String>("uploaded").await.map_err(broke)? != "uploaded" {
            return Err(failure("the uploader did not end the file"));
        }
        Ok(arriving)
    }
}
