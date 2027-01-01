//! The tools that agents may call (SPEC.md section 14.17): what each entry names, and that every entry says
//! who may call it and what it does.

use crate::routes::Found;
use crate::scope::Scope;
use crate::Report;
use doom_code::described::{fits, ABOUT};
use doom_code::route::{Access, Login, Path};
use doom_code::tool::{self, Tool};
use doom_code::{hides_something, visible, Cap, Manifest};
use doom_syntax::Access as Written;

/// A tool whose names all mean something.
pub(crate) struct FoundTool {
    pub name: String,
    pub about: String,
    pub access: Access,
    pub shared: bool,
    pub reads: bool,
    pub aside: bool,
    pub handler: usize,
    pub line: u32,
}

impl FoundTool {
    /// How messages call it.
    pub fn shown(&self) -> String {
        format!("the tool '{}'", self.name)
    }

    pub fn guard(&self) -> Option<usize> {
        if let Access::Guard(guard) = self.access {
            Some(guard)
        } else {
            None
        }
    }

    /// The tool with its arguments, which the types tell.
    pub fn with(self, takes: doom_code::described::Described, keeps: Option<usize>) -> Tool {
        let FoundTool { name, about, access, shared, reads, aside, handler, .. } = self;
        Tool { name, about, takes, keeps, access, shared, reads, aside, handler }
    }
}

#[derive(Default)]
pub(crate) struct Tools {
    /// Where agents are answered, and the line that says so.
    pub path: Option<(Path, u32)>,
    pub all: Vec<FoundTool>,
}

const LOGIN: &str =
    "a tool is not for people who signed in on a page: their browser would send the cookie along with \
                     requests of other web sites; write guard(function), which looks at a token in \
                     req.headers[\"authorization\"]";

/// Agents and models read what `///` says, and do it. So a person has to see all of it, in every module: the
/// descriptions of a dependency reach them too.
fn seen(scope: &Scope, report: &mut Report) {
    for (at, m) in scope.modules.iter().enumerate() {
        report.module = at;
        let structs = m
            .structs
            .iter()
            .flat_map(|s| s.fields.iter().map(|f| &f.doc).chain([&s.doc]).map(|d| (s.line, d)));
        let functions = m
            .functions
            .iter()
            .flat_map(|f| f.params.iter().map(|p| &p.doc).chain([&f.doc]).map(|d| (f.line, d)));
        let served =
            m.routes.iter().map(|r| (r.line, &r.doc)).chain(m.tools.iter().map(|t| (t.line, &t.doc)));
        for (line, doc) in structs.chain(functions).chain(served).chain([(1, &m.doc)]) {
            if hides_something(doc) {
                let msg = format!(
                    "this description has characters that nobody sees and a model reads: {}",
                    visible(doc)
                );
                report.error(line, "B001", msg);
            }
        }
    }
    report.module = 0;
}

/// `routes` and `login` are what the server answers besides.
pub(crate) fn resolve(
    scope: &Scope,
    manifests: &[Manifest],
    routes: &[Found],
    login: Option<&Login>,
    report: &mut Report,
) -> Tools {
    seen(scope, report);
    let mut found = Tools::default();
    for (at, module) in scope.modules.iter().enumerate() {
        report.module = at;
        let lines = module.toolboxes.iter().map(|t| t.line).chain(module.tools.iter().map(|t| t.line));
        for line in lines {
            if at != 0 {
                let msg =
                    "tools stand in the module that is run, so that one file shows everything that can be reached";
                report.error(line, "B001", msg);
            } else if !manifests.first().is_some_and(|m| m.contains_key(&Cap::HttpServe)) {
                let msg = "a server needs capability 'http.serve', which this module does not declare";
                report.error(line, "B010", msg);
            }
        }
    }
    report.module = 0;
    let Some(entry) = scope.modules.first() else { return found };
    for b in &entry.toolboxes {
        if let Some((_, line)) = &found.path {
            let msg = format!("a program answers agents at one path, and line {line} names it already");
            report.error(b.line, "B005", msg);
            continue;
        }
        match crate::routes::text(&b.path).and_then(|p| tool::path(&p)) {
            Err(why) => report.error(b.line, "B001", why),
            Ok(path) => {
                let fresh = routes.iter().any(|r| r.route.fresh.is_some());
                let pages = login.map(|l| l.pages(fresh)).unwrap_or_default();
                if routes.iter().any(|r| r.route.path.meets(&path))
                    || login.is_some_and(|l| l.owns(&path, &pages))
                {
                    let msg = format!("something else answers requests for {path}; pick another path");
                    report.error(b.line, "B005", msg);
                }
                found.path = Some((path, b.line));
            }
        }
        if entry.tools.is_empty() {
            let msg = "there is nothing to call; write 'tool name guard(who) => function' for each function \
                       that agents may use";
            report.error(b.line, "B013", msg);
        }
    }
    for t in &entry.tools {
        if entry.toolboxes.is_empty() {
            let msg = "nothing says where agents reach this tool; write tools \"/mcp\" above it";
            report.error(t.line, "B001", msg);
        }
        if !tool::named(&t.name) {
            report.error(t.line, "B001", "the name of a tool has at most 64 characters");
        }
        if let Some(other) = found.all.iter().find(|other| other.name == t.name) {
            let msg = format!("line {} has a tool '{}' already", other.line, t.name);
            report.error(t.line, "B005", msg);
        }
        let mut function =
            |name: &str| scope.function(0, name).map_err(|why| report.error(t.line, "B003", why)).ok();
        let handler = function(&t.handler);
        let access = match &t.access {
            Written::Public => Some(Access::Public),
            Written::Guard(by) => function(by).map(Access::Guard),
            Written::Login => {
                report.error(t.line, "B001", LOGIN);
                None
            }
        };
        let (Some(handler), Some(access)) = (handler, access) else { continue };
        let own = scope.functions.get(handler).map_or("", |(_, f)| f.doc.as_str());
        let about = if t.doc.is_empty() { own } else { &t.doc }.to_string();
        if about.is_empty() {
            let msg = format!(
                "nothing tells an agent what '{0}' does; write a line above it, such as /// Adds an order.",
                t.name
            );
            report.error(t.line, "B001", msg);
        } else if !fits(&about) {
            report.error(t.line, "B001", format!("a description has at most {ABOUT} characters"));
        }
        let (name, shared, line) = (t.name.clone(), t.shared, t.line);
        let (reads, aside) = (t.reads, t.aside);
        found.all.push(FoundTool { name, about, access, shared, reads, aside, handler, line });
    }
    if let Some(t) = found.all.get(tool::MOST) {
        report.error(t.line, "B001", format!("a program has at most {} tools", tool::MOST));
    }
    found
}
