//! Human-readable topic handles are local to a collection. A bare number
//! may occur in both scopes. A prefixed handle selects exactly one.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Selection<'a> {
    Titles(Option<&'a str>),
    Topic { personal: Option<bool>, id: u64 },
    Words(&'a str),
}

impl<'a> Selection<'a> {
    pub fn parse(query: &'a str) -> Self {
        let query = query.trim();
        if query.is_empty() {
            return Self::Titles(None);
        }
        if let Some(section) = query.strip_prefix('@')
            && !section.is_empty()
        {
            return Self::Titles(Some(section.trim()));
        }
        if let Some(arg) = query.strip_prefix('#') {
            let (personal, number) = if let Some(n) = arg.strip_prefix('p') {
                (Some(true), n)
            } else if let Some(n) = arg.strip_prefix('t') {
                (Some(false), n)
            } else {
                (None, arg)
            };
            if let Ok(id) = number.parse::<u64>() {
                return Self::Topic { personal, id };
            }
        }
        Self::Words(query)
    }

    pub fn visible(self, personal: bool, entry: &super::Entry) -> bool {
        match self {
            Self::Topic { personal: only, id } => only.is_none_or(|p| p == personal) && entry.id == id,
            Self::Titles(Some(section)) => super::directory::section(entry).eq_ignore_ascii_case(section),
            _ => true,
        }
    }

    pub fn titles(self) -> bool {
        matches!(self, Self::Titles(_))
    }
}
