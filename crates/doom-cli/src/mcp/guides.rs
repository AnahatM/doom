//! The tool `guide`: guides in parts that a model can read at once.

use super::tools::{Answer, Asked, Done};
use crate::guide::{self, Section};

/// Longest guide that is shown as a whole, in bytes.
const WHOLE: usize = 24_000;
/// Longest answer, for a section or a search.
const MOST: usize = 24_000;

pub(super) fn answer(asked: &Asked) -> Done {
    if let Some(words) = asked.text("search") {
        let found = guide::search(words);
        if found.is_empty() {
            return Err("no guide says anything about this; try other words, or read the topic short".into());
        }
        return Ok(Answer::Text(cut(found.iter().map(shown).collect())));
    }
    let Some(topic) = asked.text("topic") else {
        return Ok(Answer::Text(guide::topics().join("\n")));
    };
    let unknown = || format!("there is no topic {topic:?}. There are:\n{}", guide::topics().join("\n"));
    let parts = guide::parts(topic).ok_or_else(unknown)?;
    if let Some(wanted) = asked.text("section") {
        let wanted = wanted.trim().trim_start_matches('#').trim().to_lowercase();
        let named: Vec<&Section> =
            parts.iter().filter(|p| p.title.to_lowercase().contains(&wanted)).collect();
        if named.is_empty() {
            return Err(format!("{topic} has no such section. It has:\n{}", titles(&parts)));
        }
        return Ok(Answer::Text(cut(named.into_iter().map(shown).collect())));
    }
    let whole: String = parts.iter().map(|p| p.text.as_str()).collect();
    if whole.len() <= WHOLE {
        return Ok(Answer::Text(whole));
    }
    Ok(Answer::Text(format!("{topic} is long. Ask for one section, or search. It has:\n{}", titles(&parts))))
}

fn titles(parts: &[Section]) -> String {
    parts
        .iter()
        .filter(|p| !p.title.is_empty())
        .map(|p| format!("- {}", p.title))
        .collect::<Vec<_>>()
        .join("\n")
}

fn shown(section: &Section) -> String {
    format!("[{}]\n{}\n", section.topic, section.text)
}

fn cut(mut text: String) -> String {
    if let Some((at, _)) = text.char_indices().find(|(at, _)| *at >= MOST) {
        text.truncate(at);
        text += "\n[cut here; ask for a section]";
    }
    text
}
