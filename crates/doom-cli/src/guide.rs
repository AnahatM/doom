//! `doom guide`: the guides of this version, for people and agents without a network.

use crate::{say, REFUSED};
use std::io::{self, Write};

/// The word to ask for, and the text. The guides are those of the repository, so they cannot differ.
const TOPICS: &[(&str, &str)] = &[
    ("short", include_str!("../../../docs/short.md")),
    ("beginner", include_str!("../../../docs/beginners-guide.md")),
    ("start", include_str!("../../../docs/getting-started.md")),
    ("language", include_str!("../../../docs/language.md")),
    ("contracts", include_str!("../../../docs/contracts.md")),
    ("cookbook", include_str!("../../../docs/cookbook.md")),
    ("web", include_str!("../../../docs/web.md")),
    ("ui", include_str!("../../../docs/ui.md")),
    ("database", include_str!("../../../docs/database.md")),
    ("accounts", include_str!("../../../docs/accounts.md")),
    ("api", include_str!("../../../docs/api.md")),
    ("ai", include_str!("../../../docs/ai.md")),
    ("tools", include_str!("../../../docs/tools.md")),
    ("editors", include_str!("../../../docs/editors.md")),
    ("agents", include_str!("../../../docs/agents.md")),
    ("packages", include_str!("../../../docs/packages.md")),
    ("running", include_str!("../../../docs/running.md")),
    ("security", include_str!("../../../docs/security.md")),
    ("architecture", include_str!("../../../docs/architecture.md")),
    ("performance", include_str!("../../../docs/performance.md")),
    ("contributing", include_str!("../../../CONTRIBUTING.md")),
    ("specification", include_str!("../../../SPEC.md")),
];

/// How many sections a search shows, and lines of each. A long one is easier to find in its guide.
const SHOWN: usize = 5;
const LINES: usize = 40;

/// `doom guide`: a guide, the sections that fit some words, or the list of all guides.
pub(crate) fn show(topic: Option<&str>, words: Option<&str>) -> u8 {
    let text = match (topic, words) {
        (Some(topic), _) => find(topic),
        (_, Some(words)) => Some(search(words)).filter(|found| !found.is_empty()).map(|found| {
            let one = |s: Section| {
                let (text, all) = (s.text.trim_end(), s.text.trim_end().lines().count());
                let shown: Vec<&str> = text.lines().take(LINES).collect();
                let rest = match all.saturating_sub(LINES) {
                    0 => String::new(),
                    more => format!("\n... and {more} more lines in doom guide {}", s.topic),
                };
                format!("[doom guide {}]\n{}{rest}\n\n", s.topic, shown.join("\n"))
            };
            found.into_iter().map(one).collect()
        }),
        (None, None) => Some(format!(
            "{}\n\ndoom guide <topic> prints one; doom guide --search <words> looks into all; \
             doom explain <code> explains an error.\n",
            topics().join("\n")
        )),
    };
    match text {
        Some(text) => {
            let _ = io::stdout().write_all(text.as_bytes());
            0
        }
        None => {
            say(match (topic, words) {
                (Some(topic), _) => format!("error: there is no guide {topic:?}; doom guide lists them"),
                _ => "error: no guide says anything about this".into(),
            });
            REFUSED
        }
    }
}

/// A part of a guide, from one heading to the next.
pub(crate) struct Section {
    pub topic: &'static str,
    pub title: String,
    pub text: String,
}

fn sections(topic: &'static str, text: &str) -> Vec<Section> {
    let mut out: Vec<Section> = Vec::new();
    let mut code = false;
    for line in plain(text).lines() {
        code ^= line.starts_with("```") || line.starts_with("~~~");
        let heading =
            line.trim_start_matches('#').strip_prefix(' ').filter(|_| line.starts_with('#') && !code);
        if let (Some(title), _) | (None, Some(title)) = (heading, out.is_empty().then_some("")) {
            out.push(Section { topic, title: title.into(), text: String::new() });
        }
        if let Some(last) = out.last_mut() {
            last.text += line;
            last.text.push('\n');
        }
    }
    out
}

/// The sections of one guide.
pub(crate) fn parts(topic: &str) -> Option<Vec<Section>> {
    chosen(topic).map(|(name, text)| sections(name, text))
}

/// The sections of all guides that have the most of these words, the best first. A word in a heading counts
/// more, and a long section has to say more about it.
pub(crate) fn search(words: &str) -> Vec<Section> {
    let words = words.to_lowercase();
    let mut words: Vec<&str> = words.split(|c: char| !(c.is_alphanumeric() || "._".contains(c))).collect();
    words.retain(|w| w.len() > 1);
    words.sort_unstable();
    words.dedup();
    let score = |s: &Section| {
        let (title, text) = (s.title.to_lowercase(), s.text.to_lowercase());
        let found = |w: &&&str| title.contains(**w) || text.contains(**w);
        let all = words.iter().filter(found).count();
        let often: usize =
            words.iter().map(|w| 20 * title.matches(w).count() + text.matches(w).count()).sum();
        (all, often * 1000 / (text.len() + 500))
    };
    let all = TOPICS.iter().flat_map(|(name, text)| sections(name, text));
    let mut found: Vec<_> = all.map(|s| (score(&s), s)).filter(|((all, _), _)| *all > 0).collect();
    found.sort_by(|(a, _), (b, _)| b.cmp(a));
    found.into_iter().take(SHOWN).map(|(_, s)| s).collect()
}

/// The first heading of a guide.
fn title(text: &str) -> &str {
    text.lines().find_map(|l| l.strip_prefix("# ")).unwrap_or_default()
}

pub(crate) fn topics() -> Vec<String> {
    TOPICS.iter().map(|(name, text)| format!("{name:14}{}", title(text))).collect()
}

/// The guide with this name, or the beginning of one that fits no other.
pub(crate) fn find(topic: &str) -> Option<String> {
    chosen(topic).map(|(_, text)| plain(text))
}

fn chosen(topic: &str) -> Option<(&'static str, &'static str)> {
    let topic = topic.to_ascii_lowercase();
    let exact = TOPICS.iter().find(|(name, _)| *name == topic);
    let mut near = TOPICS.iter().filter(|(name, _)| !topic.is_empty() && name.starts_with(&topic));
    let only = near.next().filter(|_| near.next().is_none());
    exact.or(only).copied()
}

/// Markdown reads well in a terminal, except for pictures, comments and the addresses behind links.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut code = false;
    for line in text.lines() {
        let fence = line.starts_with("```") || line.starts_with("~~~");
        code ^= fence;
        if fence || code {
            out += line;
        } else if !line.starts_with("![") && !line.starts_with("<!--") {
            out += &links(line);
        } else {
            continue;
        }
        out.push('\n');
    }
    out
}

/// `[text](address)` as `text`, or with the address if it leads to another site.
fn links(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some((before, after)) = rest.split_once('[') {
        let link = after.split_once("](").and_then(|(label, tail)| Some((label, tail.split_once(')')?)));
        // Inside of `code`, a bracket is only a bracket.
        let quoted = (out.matches('`').count() + before.matches('`').count()) % 2 == 1;
        match link.filter(|(label, _)| !quoted && !label.contains('[')) {
            Some((label, (address, tail))) => {
                out += before;
                out += label;
                if address.starts_with("http") && address != label {
                    out += &format!(" ({address})");
                }
                rest = tail;
            }
            None => {
                out += before;
                out.push('[');
                rest = after;
            }
        }
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_guide_is_here_and_reads_without_a_browser() {
        for (name, text) in TOPICS {
            let shown = find(name).unwrap_or_default();
            assert!(!title(text).is_empty() && shown.len() > 300, "{name}");
            assert!(!shown.lines().any(|l| l.starts_with("![")), "{name}");
            // Programs stay as they are.
            let programs = |s: &str| s.split("```").skip(1).step_by(2).map(String::from).collect::<Vec<_>>();
            assert_eq!(programs(&shown), programs(&text.replace("\r\n", "\n")), "{name}");
        }
        assert_eq!(
            (find("sec").as_deref(), find("").is_none(), find("e").is_some()),
            (find("security").as_deref(), true, true)
        );
        assert!(find("no").is_none() && find("s").is_none());
    }

    #[test]
    fn links_become_words() {
        assert_eq!(
            links("See [a](b.md), [c](https://d/e) and `x[1](2)`."),
            "See a, c (https://d/e) and `x[1](2)`."
        );
        assert_eq!(links("List[Int] and [no link]"), "List[Int] and [no link]");
    }
}
