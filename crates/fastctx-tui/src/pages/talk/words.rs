//! The words of a conversation's page that the first pages did not need.

use crate::words::Words;

impl Words {
    pub fn key_unfold_tool(&self) -> &'static str {
        self.pick("展开", "unfold")
    }

    pub fn key_fold_tool(&self) -> &'static str {
        self.pick("收起", "fold")
    }

    /// From one turn to the next, and back.
    pub fn key_turns(&self) -> &'static str {
        self.pick("上一轮 下一轮", "turn before, turn after")
    }

    pub fn key_read_back(&self) -> &'static str {
        self.pick("读记录", "read back")
    }
}
