//! `doom guide`: the guides of this version, for people and agents without a network.

/// The word to ask for, and the text. The guides are those of the repository, so they cannot differ.
const TOPICS: [(&str, &str); 13] = [
    ("start", include_str!("../../../docs/getting-started.md")),
    ("language", include_str!("../../../docs/language.md")),
    ("contracts", include_str!("../../../docs/contracts.md")),
    ("cookbook", include_str!("../../../docs/cookbook.md")),
    ("web", include_str!("../../../docs/web.md")),
    ("packages", include_str!("../../../docs/packages.md")),
    ("tools", include_str!("../../../docs/tools.md")),
    ("editors", include_str!("../../../docs/editors.md")),
    ("security", include_str!("../../../docs/security.md")),
    ("performance", include_str!("../../../docs/performance.md")),
    ("architecture", include_str!("../../../docs/architecture.md")),
    ("contributing", include_str!("../../../CONTRIBUTING.md")),
    ("specification", include_str!("../../../SPEC.md")),
];

/// The first heading of a guide.
fn title(text: &str) -> &str {
    text.lines().find_map(|l| l.strip_prefix("# ")).unwrap_or_default()
}

pub(crate) fn topics() -> Vec<String> {
    TOPICS.iter().map(|(name, text)| format!("{name:14}{}", title(text))).collect()
}

/// The guide with this name, or the beginning of one that fits no other.
pub(crate) fn find(topic: &str) -> Option<String> {
    let topic = topic.to_ascii_lowercase();
    let exact = TOPICS.iter().find(|(name, _)| *name == topic);
    let mut near = TOPICS.iter().filter(|(name, _)| !topic.is_empty() && name.starts_with(&topic));
    let only = near.next().filter(|_| near.next().is_none());
    exact.or(only).map(|(_, text)| plain(text))
}

/// Markdown reads well in a terminal, except for pictures and the addresses behind links.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut code = false;
    for line in text.lines() {
        let fence = line.starts_with("```") || line.starts_with("~~~");
        code ^= fence;
        if fence || code {
            out += line;
        } else if !line.starts_with("![") {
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
