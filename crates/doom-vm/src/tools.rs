//! Answers agents at the path of the tools (SPEC.md section 14.17): who is calling, what they may call, and
//! the calls themselves.
//!
//! A cookie never counts here, so no web site can use somebody's session. Who is calling is what a guard of the
//! program finds out from the header `Authorization`.

use crate::doom::{doom, Doom, Res, FAULT};
use crate::machine::{Machine, May};
use crate::mcp::{self, Asked, What};
use crate::request::{Fields, Files, Refused, Request};
use crate::serve::Answer;
use crate::value::{Data, Label};
use doom_code::described::Reader;
use doom_code::tool::{Tool, Toolbox};
use doom_code::{Builtin, Instr, Program};
use serde_json::json;
use std::collections::BTreeSet;

const WRONG: Doom = doom("R004", "a tool must answer with Str, Json or an answer that json.answer made");
/// What a caller hears about a call that was stopped. The operator hears why.
const STOPPED: &str = "The tool was stopped, and nothing that it changed in the database was kept.";

/// Whether a function, or one that it calls, reaches other servers or programs.
fn reaches_out(program: &Program, function: usize) -> bool {
    let (mut seen, mut next) = (BTreeSet::from([function]), vec![function]);
    while let Some(f) = next.pop().and_then(|at| program.functions.get(at)) {
        for i in &f.code {
            match i {
                Instr::CallB(b) if b.requests() || matches!(b, Builtin::Exec | Builtin::NetSend) => {
                    return true
                }
                Instr::Call { func, .. } if seen.insert(*func) => next.push(*func),
                _ => {}
            }
        }
    }
    false
}

/// A tool as an agent sees it.
fn shown(program: &Program, tool: &Tool) -> serde_json::Value {
    json!({
        "name": tool.name,
        "description": tool.about,
        "inputSchema": tool.takes.schema(Reader::Sender),
        "annotations": {
            "readOnlyHint": tool.reads, "destructiveHint": !tool.reads, "idempotentHint": tool.reads,
            "openWorldHint": tool.aside || reaches_out(program, tool.handler),
        },
    })
}

/// Who a guard let in, with the label of what it says.
type Person = (String, Label);

/// What a tool answered.
struct Said {
    text: String,
    data: Option<serde_json::Value>,
    failed: bool,
}

impl Machine<'_> {
    fn toolbox(&self) -> Res<&'_ Toolbox> {
        self.program.toolbox.as_ref().ok_or(FAULT)
    }

    /// Answers one message of an agent.
    pub fn agent(&mut self, request: &Request) -> Res<Answer> {
        let again;
        let read = match request.message.as_ref().and_then(|m| m.read.as_ref()) {
            Some(read) => read,
            None => {
                again = mcp::read(request);
                &again
            }
        };
        let answer = match read {
            Err(refused) => {
                self.refused(Refused(refused.status, "no proper message for the tools"))?;
                refused.clone()
            }
            Ok(None) => Answer { status: 202, kind: "application/json", ..Answer::default() },
            Ok(Some(asked)) => self.asked(request, asked)?,
        };
        let path = self.toolbox()?.path.to_string();
        self.answered("POST", &path, None, answer)
    }

    fn asked(&mut self, request: &Request, asked: &Asked) -> Res<Answer> {
        let program = self.program;
        let tools = &program.toolbox.as_ref().ok_or(FAULT)?.tools;
        let wanted = match &asked.what {
            What::Call { name, .. } => tools.iter().find(|t| t.name == *name),
            _ => None,
        };
        // Such a call never comes here, and the connection to the database would refuse the change.
        if self.reader && wanted.is_some_and(|t| !t.reads && !t.aside) {
            return Err(FAULT);
        }
        // For a call only its own guard is asked, and for anything else all of them, each once.
        let guards: BTreeSet<usize> = match wanted {
            Some(tool) => tool.guard().into_iter().collect(),
            None => tools.iter().filter_map(Tool::guard).collect(),
        };
        let mut let_in: Vec<(usize, Person)> = Vec::new();
        for guard in guards {
            match self.stage(true, |m| m.caller(request, guard))? {
                Ok(person) => let_in.extend(person.map(|p| (guard, p))),
                Err(_) => {
                    return Ok(asked.error(500, mcp::INTERNAL, "who is calling could not be found out"))
                }
            }
        }
        let person = |t: &Tool| t.guard().map(|g| let_in.iter().find(|(guard, _)| *guard == g));
        let open = |t: &&Tool| person(t).is_none_or(|p| p.is_some());
        // Somebody who may call nothing learns nothing, not even what there is.
        if !wanted.map_or_else(|| tools.iter().any(|t| open(&t)), |t| open(&t)) {
            self.refused(Refused(401, "nobody whom a guard lets in"))?;
            return Ok(Answer::plain(401));
        }
        let server = &program.toolbox.as_ref().ok_or(FAULT)?.server;
        Ok(match &asked.what {
            What::Initialize(_) | What::Ping | What::Discover => asked.introduce(server),
            What::List => {
                let tools: Vec<_> = tools.iter().filter(open).map(|t| shown(program, t)).collect();
                asked.list(server, &tools)
            }
            What::Call { arguments, .. } => {
                let Some(tool) = wanted else {
                    self.refused(Refused(400, "no such tool"))?;
                    let msg = "there is no such tool; tools/list names them";
                    return Ok(asked.error(200, mcp::PARAMS, msg));
                };
                let person = person(tool).flatten().map(|(_, p)| p.clone());
                let user = person.as_ref().map(|(name, _)| name.clone());
                // The guard and the call are one request, so they share its budget.
                let left = if tool.guard().is_some() { self.fuel } else { self.config.fuel };
                // What the guard used is part of what is counted next.
                self.turn.used = 0;
                let may = if tool.aside { May::Ask } else { tool.reads.into() };
                let said = self.stage(may, |m| {
                    m.fuel = left;
                    m.use_tool(tool, person, &arguments.to_string())
                })?;
                let (outcome, said) = match said {
                    Ok(said) if said.failed => ("refused", said),
                    Ok(said) => ("done", said),
                    Err(_) => ("stopped", Said { text: STOPPED.into(), data: None, failed: true }),
                };
                let mut event = json!({ "event": "tool.call", "tool": tool.name, "outcome": outcome });
                if let Some(user) = user {
                    event = mcp::with(event, "user", json!(user));
                }
                self.note(event)?;
                asked.called(server, &said.text, said.data, said.failed)
            }
        })
    }

    /// Whom a guard lets in. It sees the headers without cookies, and nothing else of the request.
    fn caller(&mut self, request: &Request, guard: usize) -> Res<Option<Person>> {
        if !request.headers.contains_key("authorization") {
            return Ok(None);
        }
        let mut headers = request.headers.clone();
        headers.remove("cookie");
        let bare = Request {
            to: request.to,
            method: request.method.clone(),
            target: String::new(),
            session: None,
            known: None,
            link: None,
            live: None,
            path: Fields::new(),
            query: Fields::new(),
            form: Fields::new(),
            files: Files::new(),
            headers,
            body: String::new(),
            message: None,
            network: request.network,
        };
        let asked = self.received(&bare, Label::ASKED)?;
        let who = self.call(guard, vec![asked])?;
        // Someone without a name is nobody.
        let name = self.maybe(&who)?.filter(|name| !name.is_empty());
        Ok(name.map(|name| (name, who.deep())))
    }

    /// Runs the function of a tool.
    fn use_tool(&mut self, tool: &Tool, person: Option<Person>, arguments: &str) -> Res<Said> {
        let mut args = Vec::new();
        let mut label = Label::U;
        if let Some((name, known)) = person {
            label = label.join(Label::PRIVATE);
            if tool.personal() {
                label = label.join(Label::ALONE);
            }
            args.push(self.known(name, known, label)?);
        }
        let given = match self.typed(arguments, &tool.takes.shape, label)? {
            Ok(given) => {
                let mut given = given.as_list().ok_or(FAULT)?.items().to_vec();
                given.iter_mut().for_each(|v| v.label = v.label.join(label));
                self.unkept(tool.keeps, &given)?.map_or(Ok(given), Err)
            }
            Err(problem) => Err(problem),
        };
        match given {
            Ok(given) => args.extend(given),
            // A model can read this and try again.
            Err(problem) => return Ok(Said { text: problem.sentence(), data: None, failed: true }),
        }
        let answer = self.call(tool.handler, args)?;
        if let Data::Str(text) = &answer.data {
            crate::builtins::no_secret(&answer)?;
            if answer.label.number() {
                return Err(crate::builtins::NUMBERED);
            }
            return Ok(Said { text: text.as_str().into(), data: None, failed: false });
        }
        let answer = self.reply(&answer)?;
        if answer.kind != "application/json" {
            return Err(WRONG);
        }
        // `json` writes some characters in a way that is safe in a page. An agent gets the plain text.
        let data = serde_json::from_str::<serde_json::Value>(&answer.body).ok();
        let text = data.as_ref().map_or_else(|| answer.body.clone(), ToString::to_string);
        Ok(Said { text, data, failed: answer.status >= 400 })
    }
}
