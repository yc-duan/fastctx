//! The history instructions supplied to every host.

pub const DISABLED: &str = "Classic notes are read-only for this account. See Memory in the workbench.";

/// Why a note is not deleted for good where its hub is of a release before.
pub const DELETION_UNSUPPORTED: &str = "this network's hub must be updated before a note can be deleted for good; \
     write its file empty to take it down instead";

pub const TEMPLATE: &str = r####"HISTORY
Fastctx syncs these notes across the user's computers. Search with `rg` and read relevant files with `fastctx view`.
This project's history is in <path> on <machine>:

{{ name: description, one a line }}

Keep one Markdown file per topic. Search before creating one. Update an existing article in place so a later conversation can recover decisions and reasons, hard-won findings, failed approaches, open questions and next steps. Preserve the user's exact words where they matter. Leave routine change logs in git.

Use a stable topic name (lowercase letters, digits and hyphens) as the filename stem. Begin with
---
name: <topic>
description: <one line covering the topic and likely search terms>
---
Include symptoms, error text, code names and words readers use in either language. Add terms that would have helped a search that missed.

Edit files in place. For a full rewrite, `write` checks against the version last viewed. Saves sync and merge with concurrent edits. Check any reported conflicts. An empty file retires a topic reversibly. `fastctx history delete <file>` permanently deletes every version."####;
