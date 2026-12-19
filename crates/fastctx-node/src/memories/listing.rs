//! A private introduction and two flat directories. Only the selected
//! project's headings belong in a project conversation.
use super::Library;
use fastctx_types::memories::{Project, directory};

pub(super) fn append(text: &mut String, library: &Library, scope: Option<&Project>) {
    let personal = library.books.held(None);
    let project = scope.and_then(|p| library.books.held(Some(p)));
    let intro = personal.as_deref().and_then(|book| library.books.introduction(book));
    if let Some(body) = intro.as_deref().filter(|s| !s.is_empty()) {
        text.push_str("\n[About Me]\n");
        text.push_str(body);
        text.push('\n');
    }
    if intro.is_none() || (scope.is_some() && project.is_none()) {
        text.push_str("Some memory is still loading. Use `fastctx memory search` to check the current archive.\n");
    }
    text.push_str("\n[Memory directory]\n");
    if let Some(book) = personal {
        directory::append(text, &book, None);
    }
    if let Some(book) = project {
        directory::append(text, &book, scope);
    }
}
