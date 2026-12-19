//! The notification names the source. A separate read brings its text.
//! Owner correspondence is an instruction, never an automatic citation.
use super::{Archive, Value, Wake, json};

impl Archive {
    pub(super) fn notice(wake: &Wake) -> Value {
        if let Some(owner) = &wake.owner {
            return json!({"event":"owner","id":owner.id,"text":owner.text});
        }
        if !wake.suggestions.is_empty() {
            return json!({"event":"suggestions","scope":wake.key(),"count":wake.suggestions.len(),
                "read":"read({suggestions:true})"});
        }
        let Some(source) = wake.source.as_ref() else {
            return json!({"event":"migration"});
        };
        json!({"event":wake.reason, "chat":source.address.resident, "machine":source.address.machine,
            "project":source.project, "latest_input":source.input.as_ref().map(|p|p.1),
            "latest_reply":source.ended.as_ref().map(|p|p.1),"plan_changed":wake.plan_changed})
    }

    pub(in crate::memories) fn owner_id(&self) -> Option<&str> {
        self.received.iter().find_map(|r| r.wake.owner.as_ref().map(|o| o.id.as_str()))
    }

    pub(in crate::memories) fn extract(&mut self, index: usize) -> super::Wake {
        self.received.remove(index).wake
    }
}
