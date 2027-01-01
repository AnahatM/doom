//! Who may open a route or call a tool, the tools of a program, and the comments that describe things.

use super::{Parser, Res};
use crate::lexer::Lexed;
use crate::{Access, Tool, Toolbox};
use std::collections::HashMap;

/// What begins a comment that describes what stands below it.
const DOC: &str = "///";

/// The text of the `///` lines above each token, by the position of the token. A comment behind something on
/// its line is about that, and not about what comes next.
pub(super) fn docs(lexed: &Lexed) -> HashMap<usize, String> {
    let mut found: HashMap<usize, String> = HashMap::new();
    for c in &lexed.comments {
        let Some(text) = c.text.strip_prefix(DOC).filter(|text| !text.starts_with('/')) else { continue };
        let behind = c.before.checked_sub(1).and_then(|at| lexed.toks.get(at));
        if behind.is_some_and(|(_, line)| *line == c.line) {
            continue;
        }
        // Other blanks at the end are nothing that a person sees, and stay for whoever looks for that.
        let text = text.strip_prefix(' ').unwrap_or(text).trim_end_matches([' ', '\t', '\r']);
        let doc = found.entry(c.before).or_default();
        if !doc.is_empty() {
            doc.push('\n');
        }
        doc.push_str(text);
    }
    found
}

impl Parser<'_> {
    /// What is said above the token that comes next.
    pub(super) fn doc(&mut self) -> String {
        self.docs.remove(&self.at).unwrap_or_default()
    }

    /// `public`, `login`, or `guard(function)`, the last two also with `shared`.
    pub(super) fn access(&mut self, wanted: &str) -> Res<(Access, bool)> {
        let access = if self.said("public") {
            return Ok((Access::Public, false));
        } else if self.said("login") {
            Access::Login
        } else if self.said("guard") {
            self.eat("(")?;
            let by = self.dotted_name()?;
            self.eat(")")?;
            Access::Guard(by)
        } else {
            return self.expected(wanted);
        };
        Ok((access, self.said("shared")))
    }

    /// Passes over a word that has a meaning only in this place, if it is next.
    pub(super) fn said(&mut self, word: &str) -> bool {
        let said = self.word(word);
        self.at += usize::from(said);
        said
    }

    /// `tools "/mcp"`.
    pub(super) fn toolbox(&mut self) -> Res<Toolbox> {
        let line = self.line();
        self.at += 1;
        Ok(Toolbox { path: self.path("the path at which agents are answered, such as \"/mcp\"")?, line })
    }

    /// `tool add_order guard(client) => add`.
    pub(super) fn tool(&mut self, doc: String) -> Res<Tool> {
        let line = self.line();
        self.at += 1;
        let name = self.ident()?;
        let (access, shared) = self.access("who may call the tool: 'public' or 'guard(function)'")?;
        let reads = self.said("reads");
        let aside = !reads && self.said("aside");
        self.eat("=>")?;
        Ok(Tool { name, access, shared, reads, aside, handler: self.dotted_name()?, doc, line })
    }
}
