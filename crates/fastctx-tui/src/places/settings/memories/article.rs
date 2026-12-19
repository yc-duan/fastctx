//! Reading a complete article keeps the account watch active.
use super::{Act, Memories, ReadPage};

impl Memories {
    pub(super) fn paper(&mut self) -> Act {
        let Some(entry) = self.selected() else { return Act::Stay };
        let mut crumbs = self.crumbs.clone();
        crumbs.push(entry.title.clone());
        self.document = Some(ReadPage::new(crumbs, "memory.md", &entry.text));
        Act::Stay
    }
}
