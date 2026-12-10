//! One step of an agent as the conversation shows it: a small dot that
//! tells how it stands, what was done and to what, the lines it added and
//! took out right after; under an L, what came of it. Each step stands by
//! itself: steps are not gathered into groups.

use fastctx_client::shown;
use fastctx_types::MachineName;
use fastctx_types::session::{AgentAct, ChangeHow, Content, Does, Tool, ToolStatus};
use jiff::Timestamp;
use ratatui::text::{Line, Span};

use super::Use;
use crate::app::Ctx;
use crate::design::Role;
use crate::{paint, text};

/// The dot before a step, and before one that was not done.
pub(crate) const DOT: &str = "•";
pub(crate) const HOLLOW: &str = "◦";
/// The corner what came of a step hangs under.
const CORNER: &str = "└";

/// Lines of a step's output shown under it while it is shut, and of a
/// change's diff; and once it is opened.
const SHUT: (usize, usize) = (3, 4);
const OPEN: (usize, usize) = (20, 40);

/// What a step does, in the words the graphical interface says it in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Read,
    Edit,
    Create,
    Delete,
    Move,
    Write,
    Command,
    Search,
    Image,
    Ask,
    Message,
    Fetch,
    WebSearch,
    Tasks,
    Delegate,
    Wait,
    Stop,
    Resume,
    List,
    Reflex,
}

/// Whether a step is done, being done, or failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tense {
    Done,
    Running,
    Failed,
}

/// What a step's first line says after its dot.
struct Headline {
    /// What it does; none for a tool that goes by its own name.
    act: Option<Act>,
    name: String,
    object: Option<String>,
    /// Whether what it was done to is a file.
    file: bool,
    added: Option<u64>,
    removed: Option<u64>,
}

impl Headline {
    fn of(act: Act, object: Option<String>, file: bool) -> Self {
        Self { act: Some(act), name: String::new(), object, file, added: None, removed: None }
    }
}

/// The last part of a path.
fn base(path: &str) -> String {
    path.rsplit(['/', '\\']).find(|part| !part.is_empty()).unwrap_or(path).to_string()
}

/// The script a command runs, without the `on MACHINE` that may wrap it:
/// what stands after it on its line, or between the marks of its
/// here-document.
fn script(command: &str) -> &str {
    let command = command.trim();
    let Some(rest) = command.strip_prefix("on ") else { return command };
    let rest = rest.trim_start();
    let Some(at) = rest.find(char::is_whitespace) else { return command };
    let after = rest[at..].trim_start_matches([' ', '\t']);
    let Some(marked) = after.strip_prefix("<<") else { return after };
    let first = marked.find('\n').unwrap_or(marked.len());
    let mark = marked[..first].trim().trim_start_matches('-').trim_matches(['\'', '"']);
    let body = marked.get(first + 1..).unwrap_or_default();
    let (mut end, mut offset) = (body.len(), 0);
    for line in body.split_inclusive('\n') {
        if line.trim() == mark {
            end = offset;
            break;
        }
        offset += line.len();
    }
    body[..end].trim()
}

/// The first line of a command's script that says anything, as words.
fn words_of(command: &str) -> Vec<&str> {
    script(command).lines().find(|line| !line.trim().is_empty()).unwrap_or_default().split_whitespace().collect()
}

/// A command's script in a line: its first line that says anything, with
/// `…` where more follow.
fn script_said(command: &str) -> String {
    let mut lines = script(command).lines().filter(|line| !line.trim().is_empty());
    let first = lines.next().unwrap_or_default().trim().to_string();
    if lines.next().is_some() { format!("{first} …") } else { first }
}

/// The files a command does nothing but show: one plain `fastctx view`.
fn viewing(command: &str) -> Option<Vec<String>> {
    if script(command).contains(['\n', '|', ';', '&', '<', '>', '$', '`', '(', ')']) {
        return None;
    }
    let words = words_of(command);
    let rest = match words.as_slice() {
        ["fastctx", "view", rest @ ..] | ["view", rest @ ..] => rest,
        _ => return None,
    };
    let mut paths = Vec::new();
    let mut skip = false;
    for word in rest {
        if std::mem::take(&mut skip) {
            continue;
        }
        if word.starts_with("--") {
            // An option's value follows it, but for the one that takes none.
            skip = !word.contains('=') && *word != "--image";
            continue;
        }
        paths.push(base(word.trim_matches(['"', '\''])));
    }
    (!paths.is_empty()).then_some(paths)
}

/// Whether a command is one of the World's that writes a file and nothing
/// else: `edit` or `write`.
fn writes_only(command: &str) -> bool {
    matches!(words_of(command).first(), Some(&("edit" | "write")))
}

fn headline(tool: &Tool) -> Headline {
    let input = |key: &str| tool.input.get(key).and_then(|value| value.as_str()).map(str::to_string);
    match &tool.does {
        Does::Command { command, .. } => {
            let writes = tool.run.as_ref().map(|run| run.writes.as_slice()).unwrap_or_default();
            let counted = |writes: &[fastctx_types::run_facts::WriteFact]| {
                let sum = |of: fn(&fastctx_types::run_facts::WriteFact) -> Option<u32>| {
                    let known: Vec<u64> = writes.iter().filter_map(|write| of(write).map(u64::from)).collect();
                    (!known.is_empty()).then(|| known.iter().sum::<u64>())
                };
                (sum(|write| write.added), sum(|write| write.removed))
            };
            if writes_only(command) && !writes.is_empty() {
                use fastctx_types::write::ChangeKind;
                let (added, removed) = counted(writes);
                let (act, object) = match writes {
                    [one] => {
                        let act = match one.kind {
                            ChangeKind::Added => Act::Create,
                            ChangeKind::Deleted => Act::Delete,
                            _ => Act::Edit,
                        };
                        (act, base(&one.path))
                    }
                    many => (Act::Edit, many.iter().map(|write| base(&write.path)).collect::<Vec<_>>().join(", ")),
                };
                return Headline { added, removed, ..Headline::of(act, Some(object), true) };
            }
            if let Some(paths) = viewing(command) {
                return Headline::of(Act::Read, Some(paths.join(", ")), true);
            }
            let (added, removed) = counted(writes);
            Headline { added, removed, ..Headline::of(Act::Command, Some(script_said(command)), false) }
        }
        Does::Edit { changes } => {
            let (mut added, mut removed) = (0, 0);
            for change in changes {
                added += change.diff.lines().filter(|line| line.starts_with('+') && !line.starts_with("+++")).count();
                removed += change.diff.lines().filter(|line| line.starts_with('-') && !line.starts_with("---")).count();
            }
            let (act, object) = match changes.as_slice() {
                [one] => match &one.how {
                    ChangeHow::Moved { to } => (Act::Move, format!("{} → {}", base(&one.path), base(to))),
                    ChangeHow::Added => (Act::Create, base(&one.path)),
                    ChangeHow::Deleted => (Act::Delete, base(&one.path)),
                    ChangeHow::Replaced => (Act::Write, base(&one.path)),
                    ChangeHow::Updated => (Act::Edit, base(&one.path)),
                },
                many => (Act::Edit, many.iter().map(|change| base(&change.path)).collect::<Vec<_>>().join(", ")),
            };
            let counted = |count: usize| (!changes.is_empty() && count > 0).then_some(count as u64);
            Headline { added: counted(added), removed: counted(removed), ..Headline::of(act, Some(object), true) }
        }
        Does::Search { query } => Headline::of(Act::Search, Some(query.clone()), false),
        Does::Image { path } => Headline::of(Act::Image, path.as_deref().map(base), true),
        Does::Colleague { to, task } => {
            if matches!(tool.name.as_str(), "Agent" | "Task" | "spawnAgent") {
                return Headline::of(Act::Delegate, task.as_deref().map(text::first_line), false);
            }
            let act = if tool.name == "ask_colleague" { Act::Ask } else { Act::Message };
            let object = match (to, task) {
                (Some(to), Some(task)) => Some(format!("{to}  {}", text::first_line(task))),
                (Some(one), None) | (None, Some(one)) => Some(text::first_line(one)),
                (None, None) => None,
            };
            Headline::of(act, object, false)
        }
        Does::Agent { act, kind, task, .. } => {
            let task = task.as_deref().map(text::first_line);
            let (act, object) = match act {
                AgentAct::Start => (Act::Delegate, task.or_else(|| kind.clone())),
                AgentAct::Message => (Act::Message, task),
                AgentAct::Resume => (Act::Resume, task),
                AgentAct::Wait => (Act::Wait, task),
                AgentAct::Stop => (Act::Stop, task),
                AgentAct::List => (Act::List, task),
            };
            Headline::of(act, object, false)
        }
        Does::Call => match tool.name.as_str() {
            "Read" => Headline::of(Act::Read, input("file_path").as_deref().map(base), true),
            "Grep" | "Glob" => Headline::of(Act::Search, input("pattern"), false),
            "WebFetch" => Headline::of(Act::Fetch, input("url"), false),
            "WebSearch" => Headline::of(Act::WebSearch, input("query"), false),
            "TodoWrite" | "update_plan" => Headline::of(Act::Tasks, None, false),
            "install_reflex" => Headline::of(Act::Reflex, input("id"), false),
            // Another server's tool keeps the name it acts by.
            name => Headline {
                act: None,
                name: match &tool.server {
                    Some(server) => format!("{server} {name}"),
                    None => name.to_string(),
                },
                object: Some(shown::tool_detail(tool)).filter(|detail| !detail.is_empty()),
                file: false,
                added: None,
                removed: None,
            },
        },
    }
}

/// A step's first line: the dot that tells how it stands (green done, red
/// failed, the text's own colour breathing while it runs, hollow where it
/// was not done), what it does in heavier words, what it was done to, the
/// lines it added and took out, and quieter after them how long it took or
/// how it ended. A tool read back from a host's record that keeps no times
/// began and ended at the same instant: how long it took is not shown.
pub(super) fn title(
    ctx: &Ctx,
    tool: &Tool,
    at: Timestamp,
    ended: Option<(Timestamp, Use)>,
    here: Option<&MachineName>,
    width: usize,
    waits: bool,
) -> Line<'static> {
    let look = &ctx.look;
    let words = &ctx.words;
    let seconds = match ended {
        Some((end, _)) => end.as_second() - at.as_second(),
        None => ctx.now.as_second() - at.as_second(),
    };
    let took = match (tool.duration_ms, ended) {
        (Some(ms), Some(_)) => Some(ms / 1000),
        (None, Some((end, _))) if end == at => None,
        _ => Some(seconds.max(0) as u64),
    };
    // Said only where it took long enough to be worth knowing.
    let long = took.filter(|seconds| *seconds >= 3).map(|seconds| words.duration(seconds));
    let (exit, job) = match &tool.does {
        Does::Command { exit, job, .. } => (*exit, job.clone()),
        _ => (None, None),
    };
    let failed_exit = exit.filter(|code| *code != 0 && job.is_none());
    let (dot, tense, said) = match ended {
        // Held for the user's answer: the dot in the colour of the user's
        // own hand.
        None if waits => {
            (Span::styled(DOT, look.text(Role::Accent)), Tense::Running, Some(words.tool_waiting().to_string()))
        }
        None => (
            Span::styled(DOT, look.faded(Role::Text, ctx.breath)),
            Tense::Running,
            took.map(|seconds| words.duration(seconds)),
        ),
        Some((_, Use::Done)) => match (failed_exit, job) {
            (_, Some(job)) => (Span::styled(DOT, look.text(Role::Alive)), Tense::Done, Some(words.went_on_as(&job))),
            (Some(code), None) => {
                (Span::styled(DOT, look.text(Role::Wrong)), Tense::Failed, Some(words.exited(code, long.as_deref())))
            }
            _ => (Span::styled(DOT, look.text(Role::Alive)), Tense::Done, long),
        },
        Some((_, Use::Failed)) => (Span::styled(DOT, look.text(Role::Wrong)), Tense::Failed, long),
        Some((_, Use::Declined)) => {
            (Span::styled(HOLLOW, look.text(Role::Wrong)), Tense::Done, Some(words.tool_declined().to_string()))
        }
        Some((_, Use::Cut)) => {
            (Span::styled(HOLLOW, look.text(Role::Faint)), Tense::Done, Some(words.tool_cut().to_string()))
        }
        Some((_, Use::Unknown)) => (Span::styled(HOLLOW, look.text(Role::Faint)), Tense::Done, None),
    };
    let head = headline(tool);
    let name = match head.act {
        Some(act) => words.act(act, tense).to_string(),
        None if tense == Tense::Failed => words.act_failed(&head.name),
        None => head.name.clone(),
    };
    let mut spans = vec![
        dot,
        Span::raw(" "),
        Span::styled(name, look.text(Role::Text).add_modifier(ratatui::style::Modifier::BOLD)),
    ];
    let object = head.object.filter(|object| !object.is_empty());
    let mut tail = Vec::new();
    // The lines it added and took out, right after what it was done to.
    let (added, removed) = (head.added.filter(|added| *added > 0), head.removed.filter(|removed| *removed > 0));
    if let Some(added) = added {
        tail.push(Span::styled(format!("  +{added}"), look.text(Role::Alive)));
    }
    if let Some(removed) = removed {
        let gap = if added.is_some() { " " } else { "  " };
        tail.push(Span::styled(format!("{gap}−{removed}"), look.text(Role::Wrong)));
    }
    if let Some(machine) = tool.machine.as_ref().filter(|machine| Some(*machine) != here) {
        tail.push(Span::styled(format!("  {machine}"), look.text(Role::Faint)));
    }
    if let Some(said) = said {
        let role = if tense == Tense::Failed { Role::Wrong } else { Role::Faint };
        tail.push(Span::styled(format!("  {said}"), look.text(role)));
    }
    // What it was done to gives way; what came after it is kept whole. A
    // path gives way from its start, so that its file's name stays.
    let kept: usize = tail.iter().map(|span| text::width(&span.content)).sum();
    if let Some(object) = object {
        let role = if head.file { Role::Link } else { Role::Text };
        let before: usize = spans.iter().map(|span| text::width(&span.content)).sum();
        let room = width.saturating_sub(kept + before + 2).max(8);
        let object = if head.file { text::fit_tail(&object, room) } else { object };
        spans.push(Span::styled(format!("  {object}"), look.text(role)));
    }
    let mut line = paint::fit_line(&Line::from(spans), width.saturating_sub(kept));
    line.spans.extend(tail);
    line
}

/// What came of a step, to hang under it: while it is shut, a few lines of
/// what it changed or what it printed, and how many more there are; once it
/// is opened, the command and what it printed, the diff of each file it
/// changed, its arguments and its answer, as far as they go.
pub(super) fn under(ctx: &Ctx, tool: &Tool, open: bool, width: usize) -> Vec<Line<'static>> {
    let look = &ctx.look;
    let words = &ctx.words;
    let (most_output, most_diff) = if open { OPEN } else { SHUT };
    // The L and a space stand before the first line, as much room before
    // the rest.
    let inner = width.saturating_sub(2);
    let mut lines: Vec<Line<'static>> = Vec::new();
    let plain = |lines: &mut Vec<Line<'static>>, text: &str, role: Role| {
        if open {
            lines.extend(text::wrap_plain(text, look.text(role), inner));
        } else {
            lines.push(paint::fit_line(&Line::from(Span::styled(text.to_string(), look.text(role))), inner));
        }
    };
    let failed = matches!(tool.status, ToolStatus::Failed)
        || matches!(&tool.does, Does::Command { exit: Some(code), job: None, .. } if *code != 0);
    let reading = matches!(&tool.does, Does::Command { command, .. } if viewing(command).is_some())
        || (matches!(tool.does, Does::Call) && tool.name == "Read");
    if open {
        match &tool.does {
            Does::Command { command, cwd, .. } => {
                for (index, line) in command.lines().enumerate() {
                    let lead = if index == 0 { "$ " } else { "  " };
                    plain(&mut lines, &format!("{lead}{line}"), Role::Text);
                }
                if let Some(cwd) = cwd {
                    plain(&mut lines, &words.in_directory(cwd), Role::Faint);
                }
            }
            Does::Edit { .. } => {}
            _ => {
                if let Some(input) = tool.input.as_object() {
                    for (key, value) in input {
                        let value = match value {
                            serde_json::Value::String(text) => text.clone(),
                            other => other.to_string(),
                        };
                        let mut value_lines = value.lines();
                        let first = value_lines.next().unwrap_or_default();
                        let more = value_lines.count();
                        let said = if more > 0 {
                            format!("{key}: {first} {}", words.more_lines_after(more))
                        } else {
                            format!("{key}: {first}")
                        };
                        plain(&mut lines, &said, Role::Muted);
                    }
                }
            }
        }
    }
    // What it changed: the diff of each file, its changed lines first while
    // it is shut.
    let mut changed = false;
    if let Does::Edit { changes } = &tool.does {
        for change in changes {
            changed = true;
            if open || changes.len() > 1 {
                let path = match &change.how {
                    ChangeHow::Moved { to } => format!("{} → {to}", change.path),
                    _ => change.path.clone(),
                };
                plain(&mut lines, &path, Role::Muted);
            }
            let diff: Vec<(Option<u64>, &str)> =
                numbered(&change.diff).into_iter().filter(|(_, line)| open || line.starts_with(['+', '-'])).collect();
            let digits = digits(diff.iter().take(most_diff).filter_map(|(number, _)| *number));
            for (number, line) in diff.iter().take(most_diff) {
                let role = match line.chars().next() {
                    Some('+') => Role::Alive,
                    Some('-') => Role::Wrong,
                    _ => Role::Faint,
                };
                plain(&mut lines, &format!("{} {line}", number_cell(*number, digits)), role);
            }
            if diff.len() > most_diff {
                plain(&mut lines, &words.more_lines_after(diff.len() - most_diff), Role::Faint);
            }
            if !open {
                break;
            }
        }
    }
    // What a World run's `edit`, `write` and `apply_patch` changed, from the
    // rows kept with the conversation; a larger change says only how much.
    if let Some(run) = &tool.run {
        use fastctx_types::run_facts::DiffLineKind;
        for write in &run.writes {
            changed = true;
            if open || run.writes.len() > 1 {
                let counted = match (write.added, write.removed) {
                    (Some(added), Some(removed)) => format!(" +{added} −{removed}"),
                    _ => String::new(),
                };
                plain(&mut lines, &format!("{}{counted}", write.path), Role::Muted);
            }
            let Some(rows) = write.diff.as_ref().and_then(|diff| diff.lines.as_ref()) else { continue };
            // A first hunk at the very top of the file stands for nothing.
            let top = rows.first().is_some_and(|row| row.kind == DiffLineKind::Hunk && row.before == Some(1));
            let rows: Vec<_> = rows[usize::from(top)..]
                .iter()
                .filter(|row| open || matches!(row.kind, DiffLineKind::Added | DiffLineKind::Removed))
                .collect();
            // Each line by its number in the file: what it is now, or
            // what it was for a line taken out.
            let number = |row: &&fastctx_types::run_facts::DiffLine| match row.kind {
                DiffLineKind::Removed => row.before,
                DiffLineKind::Hunk => None,
                _ => row.after,
            };
            let digits = digits(rows.iter().take(most_diff).filter_map(number));
            for row in rows.iter().take(most_diff) {
                let cell = number_cell(number(row), digits);
                let (text, role) = match row.kind {
                    DiffLineKind::Added => (format!("{cell} + {}", row.text), Role::Alive),
                    DiffLineKind::Removed => (format!("{cell} - {}", row.text), Role::Wrong),
                    DiffLineKind::Context => (format!("{cell}   {}", row.text), Role::Faint),
                    DiffLineKind::Hunk => (format!("{cell} …"), Role::Faint),
                };
                plain(&mut lines, &text, role);
            }
            if rows.len() > most_diff {
                plain(&mut lines, &words.more_lines_after(rows.len() - most_diff), Role::Faint);
            }
            if !open {
                break;
            }
        }
    }
    let mut output: Vec<String> = Vec::new();
    // A World run that went slimmed carries the model's copy of its output
    // as facts alone (`fastctx_net::history::slim`).
    if let Some(run) = &tool.run
        && !tool.output.iter().any(|piece| matches!(piece, Content::Text { .. }))
    {
        use fastctx_types::run_facts::DisplayPiece;
        for span in &run.spans {
            match &span.piece {
                DisplayPiece::Text { text, .. } | DisplayPiece::PartOfLine { text, .. } => {
                    output.extend(text.lines().map(str::to_string))
                }
                DisplayPiece::Omitted { first_line, last_line } => {
                    output.push(words.more_lines_after((last_line.saturating_sub(*first_line) + 1) as usize))
                }
                DisplayPiece::Image { .. } => {}
                DisplayPiece::Unreadable { reason, .. } => output.push(reason.clone()),
            }
        }
    }
    for piece in &tool.output {
        match piece {
            Content::Text { text } => output.extend(text.lines().map(str::to_string)),
            Content::Image { mime, .. } | Content::ImageRef { mime, .. } => output.push(words.image(mime)),
            Content::ImageUrl { url } | Content::AudioUrl { url } => output.push(url.clone()),
            // A block of a kind the World does not read, by its type.
            Content::Other { block } => {
                output.push(words.block(block.get("type").and_then(serde_json::Value::as_str).unwrap_or("?")))
            }
        }
    }
    let role = if failed { Role::Wrong } else { Role::Faint };
    if !open {
        output.retain(|line| !line.trim().is_empty());
    }
    if changed && tool.status == ToolStatus::Done && !failed {
        // What it wrote says all there is of it.
    } else if !open && reading && !failed {
        if !output.is_empty() {
            plain(&mut lines, &words.lines_read(output.len()), Role::Faint);
        }
    } else if matches!(tool.does, Does::Command { .. }) || open {
        // A command's last lines say how it went.
        if output.len() > most_output {
            plain(&mut lines, &words.more_lines_before(output.len() - most_output), Role::Faint);
        }
        for line in output.iter().skip(output.len().saturating_sub(most_output)) {
            plain(&mut lines, line, role);
        }
    } else {
        for line in output.iter().take(most_output) {
            plain(&mut lines, line, role);
        }
        if output.len() > most_output {
            plain(&mut lines, &words.more_lines_after(output.len() - most_output), Role::Faint);
        }
    }
    let corner = Span::styled(format!("{CORNER} "), look.text(Role::Faint));
    lines
        .into_iter()
        .enumerate()
        .map(|(index, mut line)| {
            line.spans.insert(0, if index == 0 { corner.clone() } else { Span::raw("  ") });
            line
        })
        .collect()
}

/// The lines of a unified diff, without its file headers, each with its
/// number in the file: what it is now, or what it was for a line taken out;
/// none for a hunk's head.
fn numbered(diff: &str) -> Vec<(Option<u64>, &str)> {
    let (mut before, mut after) = (0u64, 0u64);
    let mut out = Vec::new();
    for line in diff.lines() {
        if line.starts_with("+++") || line.starts_with("---") {
            continue;
        }
        if let Some(head) = line.strip_prefix("@@") {
            // `@@ -12,5 +12,6 @@`: where each side of the hunk begins.
            let start = |sign: char| {
                head.split_whitespace()
                    .find_map(|part| part.strip_prefix(sign))
                    .and_then(|part| part.split(',').next())
                    .and_then(|first| first.parse::<u64>().ok())
            };
            before = start('-').unwrap_or(before);
            after = start('+').unwrap_or(after);
            out.push((None, line));
            continue;
        }
        match line.chars().next() {
            Some('+') => {
                out.push((Some(after), line));
                after += 1;
            }
            Some('-') => {
                out.push((Some(before), line));
                before += 1;
            }
            _ => {
                out.push((Some(after), line));
                before += 1;
                after += 1;
            }
        }
    }
    out
}

/// How many digits the largest of `numbers` takes.
fn digits(numbers: impl Iterator<Item = u64>) -> usize {
    numbers.max().map_or(1, |most| most.to_string().len())
}

/// A line's number set right in `digits` cells; blank for none.
fn number_cell(number: Option<u64>, digits: usize) -> String {
    match number {
        Some(number) => format!("{number:>digits$}"),
        None => " ".repeat(digits),
    }
}
