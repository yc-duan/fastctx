//! The account's skills (`world-user-config.md`, 技能): instructions the
//! user keeps under a name, each with a sentence on when it applies, for the
//! agents that work for the account. They are the account's alone: kept in
//! its records at its hub, one record a skill and one index of their names
//! and sentences, written only by the user. A session working for one
//! account is told that account's index; it reads a skill whole when it
//! needs it, and never another account's.

use serde::{Deserialize, Serialize};

/// The record kind each skill is kept under, by its name.
pub const KIND: &str = "skill";
/// The record kind of the index of names and sentences, kept under `INDEX_KEY`.
pub const INDEX_KIND: &str = "skill-index";
pub const INDEX_KEY: &str = "index";

/// The most skills an account keeps: the index stays one record.
pub const MOST: usize = 200;
/// The most characters of the sentence on when a skill applies.
pub const DESCRIPTION_MOST: usize = 300;
/// The most bytes of a skill's instructions, within a record's limit.
pub const INSTRUCTIONS_MOST: usize = 60 * 1024;

/// One skill, as its record keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skill {
    pub name: String,
    /// When it applies, in a sentence: all a session is told of it until it
    /// reads it.
    pub description: String,
    /// What to do, in Markdown.
    pub instructions: String,
    /// Complete folder; absence is the legacy instructions-only format.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<crate::skill_files::File>>,
}

/// The names and sentences of an account's skills.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Index {
    pub skills: Vec<Listed>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
    pub name: String,
    pub description: String,
}

impl Skill {
    /// Legacy instructions become a folder containing only SKILL.md.
    pub fn folder(&self) -> Result<Vec<crate::skill_files::File>, String> {
        if let Some(files) = &self.files {
            return Ok(files.clone());
        }
        let text = format!(
            "---\nname: {}\ndescription: {}\n---\n\n{}\n",
            serde_json::to_string(&self.name).map_err(|error| error.to_string())?,
            serde_json::to_string(&self.description).map_err(|error| error.to_string())?,
            self.instructions
        );
        Ok(vec![crate::skill_files::File::text("SKILL.md", &text)])
    }

    /// What is wrong with it, said as the interface says it.
    pub fn validate(&self) -> Result<(), String> {
        if !valid_name(&self.name) {
            return Err(words::NAME.into());
        }
        let description = self.description.trim();
        if description.is_empty() || description.chars().count() > DESCRIPTION_MOST || description.contains('\n') {
            return Err(words::DESCRIPTION.into());
        }
        if self.instructions.trim().is_empty() || (self.files.is_none() && self.instructions.len() > INSTRUCTIONS_MOST)
        {
            return Err(words::INSTRUCTIONS.into());
        }
        Ok(())
    }
}

/// A skill's name: lowercase letters, digits and hyphens, starting with a
/// letter, at most 64 characters, as hosts name their own.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && !name.ends_with('-')
        && name.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// The most characters a session is told of its skills in: past it the
/// longer sentences are cut, then only names are told, and the rest are
/// counted with how to list them.
pub const TOLD_MOST: usize = 8000;

/// What a session is told of its account's skills: their names and when
/// each applies, and how to read one; nothing when there are none. Within
/// `TOLD_MOST` characters: names are never cut, sentences are where all of
/// them do not fit, and past even the names the rest are counted.
pub fn context(index: &Index) -> String {
    if index.skills.is_empty() {
        return String::new();
    }
    let sentence = |description: &str| description.split_whitespace().collect::<Vec<_>>().join(" ");
    let whole: Vec<String> =
        index.skills.iter().map(|skill| format!("\n- {}: {}", skill.name, sentence(&skill.description))).collect();
    let length =
        |lines: &[String]| words::INTRO.chars().count() + lines.iter().map(|line| line.chars().count()).sum::<usize>();
    if length(&whole) <= TOLD_MOST {
        return format!("{}{}", words::INTRO, whole.concat());
    }
    // Every sentence cut to the same share of what is left once the names
    // are told, at least a few words of each.
    let names: usize = index.skills.iter().map(|skill| skill.name.chars().count() + 5).sum();
    let share = TOLD_MOST.saturating_sub(words::INTRO.chars().count() + names + words::MORE.len()) / index.skills.len();
    if share >= 40 {
        let cut: Vec<String> = index
            .skills
            .iter()
            .map(|skill| {
                let said = sentence(&skill.description);
                let said = if said.chars().count() > share {
                    format!("{}…", said.chars().take(share - 1).collect::<String>())
                } else {
                    said
                };
                format!("\n- {}: {said}", skill.name)
            })
            .collect();
        if length(&cut) <= TOLD_MOST {
            return format!("{}{}", words::INTRO, cut.concat());
        }
    }
    let mut text = String::from(words::INTRO);
    let mut told = 0;
    for skill in &index.skills {
        let line = format!("\n- {}", skill.name);
        if text.chars().count() + line.chars().count() + words::MORE.len() + 16 > TOLD_MOST {
            break;
        }
        text.push_str(&line);
        told += 1;
    }
    if told < index.skills.len() {
        text.push_str(&format!("\n{} more. {}", index.skills.len() - told, words::MORE));
    } else {
        text.push_str(&format!("\n{}", words::MORE));
    }
    text
}

pub mod words {
    pub const INTRO: &str = "SKILLS\nInstructions the user keeps for kinds of work. Before work one of them applies to, read it with `fastctx skill NAME` and follow it. A message from the user beginning with `$NAME` asks you to do it with that skill.";
    pub const MORE: &str = "`fastctx skill --list` lists every skill with what it is for, and `fastctx skill --find WORD` finds them by a word.";
    pub const NAME: &str =
        "a skill's name is lowercase letters, digits and hyphens, starting with a letter, at most 64 characters";
    pub const DESCRIPTION: &str = "a skill needs a sentence on when it applies, on one line, at most 300 characters";
    pub const INSTRUCTIONS: &str = "a skill needs its instructions, at most 60 KiB";
    pub const TOO_MANY: &str = "an account keeps at most 200 skills";
    pub const ONE_ACCOUNT: &str = "only a conversation working for one account has skills";
    pub const USER_ONLY: &str = "skills are changed by the user, in the Fastctx app";
    pub const BUSY: &str = "the skills changed meanwhile; try again";
    pub fn missing(name: &str) -> String {
        format!("there is no skill {name}; the skills are listed in your context")
    }
    /// The skills block `text` with where the skills are folders on this
    /// computer; a block of its own where there are no skills yet.
    pub fn kept_at(text: &str, folder: &str) -> String {
        if text.is_empty() {
            return format!(
                "SKILLS\nInstructions the user keeps for kinds of work are folders under `{folder}` on this computer, each with a SKILL.md saying when it applies and what to do; there are none yet. Make one there with any program, and it reaches the user's other computers."
            );
        }
        format!(
            "{text}\nOn this computer they are the folders under `{folder}`: make, change or remove one there with any program, and it reaches the user's other computers."
        )
    }
}
