//! `doom inspect`. Everything from the artifact is printed as ASCII JSON, so that a hostile file
//! cannot send control sequences to the terminal.

use doom_code::{body_of, canonical, Program};
use doom_judge::Judged;
use serde_json::{json, Value};
use std::io::{self, Write};

fn ascii(v: &Value) -> String {
    canonical(v).unwrap_or_else(|| "?".into())
}

pub(crate) fn show(judged: &Judged, out: &mut dyn Write) -> io::Result<()> {
    let program: &Program = judged.program();
    let body = body_of(program, Value::Null);
    writeln!(out, "module   {}", ascii(&body["module"]))?;
    match body["modules"].as_object() {
        Some(modules) => {
            for (name, part) in modules {
                writeln!(out, "manifest of {}  {}", ascii(&json!(name)), ascii(&part["manifest"]))?;
            }
        }
        None => writeln!(out, "manifest {}", ascii(&body["manifest"]))?,
    }
    if let Some(login) = body.get("login") {
        writeln!(out, "login    {}", ascii(login))?;
    }
    for route in body["routes"].as_array().into_iter().flatten() {
        writeln!(out, "route    {}", ascii(route))?;
    }
    for job in body["jobs"].as_array().into_iter().flatten() {
        writeln!(out, "job      {}", ascii(job))?;
    }
    for migration in body["migrations"].as_array().into_iter().flatten() {
        writeln!(out, "migrate  {}", ascii(migration))?;
    }
    for tool in body["tools"]["list"].as_array().into_iter().flatten() {
        writeln!(out, "tool     {} at {}", ascii(tool), ascii(&body["tools"]["path"]))?;
    }
    writeln!(out, "signed   {}", crate::signature(judged))?;
    writeln!(out, "verdict")?;
    match judged.verdict() {
        Value::Object(entries) => {
            for (key, value) in entries {
                writeln!(out, "  {}: {}", ascii(&json!(key)), ascii(value))?;
            }
        }
        other => writeln!(out, "  {}", ascii(other))?,
    }
    for (at, f) in program.functions.iter().enumerate() {
        let public = if f.public { "pub " } else { "" };
        let name = ascii(&json!(program.shown(f)));
        writeln!(out, "\n{public}fn {name} (params={}, locals={})", f.params, f.nlocals)?;
        let lines = program.lines.functions.get(at);
        if let Some(file) = program.lines.files.get(f.module) {
            writeln!(out, "  in {}", ascii(&json!(file)))?;
        }
        let functions = match program.modules.get(f.module) {
            Some(m) if body["modules"].is_object() => &body["modules"][&m.name]["functions"],
            _ => &body["functions"],
        };
        let code = functions[&f.name]["code"].as_array();
        for (pc, instr) in code.into_iter().flatten().enumerate() {
            if let Some((_, line)) = lines.and_then(|l| l.runs.iter().find(|(start, _)| *start == pc)) {
                writeln!(out, "  line {line}")?;
            }
            let op = instr[0].as_str().unwrap_or("?");
            let operand = match op {
                "CONST" => ascii(&body["consts"][instr[1].as_u64().unwrap_or(0) as usize]),
                "CALL" | "CALLB" => format!("{} /{}", ascii(&instr[1]), instr[2]),
                "LOAD" | "STORE" | "JMP" | "JMPF" | "MKLIST" | "CONCAT" => instr[1].to_string(),
                _ => String::new(),
            };
            writeln!(out, "  {}", format!("{pc:4}  {op:<7}{operand}").trim_end())?;
        }
    }
    Ok(())
}
