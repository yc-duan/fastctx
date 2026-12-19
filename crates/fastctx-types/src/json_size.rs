//! Count the compact wire representation without keeping a second copy
//! of a conversation, attachment description or handover in memory.
use std::io::{self, Write};

#[derive(Default)]
struct Size(usize);

impl Write for Size {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0 = self.0.checked_add(data.len()).ok_or_else(|| io::Error::other("JSON length overflow"))?;
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The byte length of the same encoding that `serde_json::to_vec` would return.
pub fn json_size<T: serde::Serialize + ?Sized>(value: &T) -> serde_json::Result<usize> {
    let mut size = Size::default();
    serde_json::to_writer(&mut size, value)?;
    Ok(size.0)
}
