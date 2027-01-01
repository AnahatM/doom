//! Puts the types that cross into JSON where the runtime finds them: beside the routes and tools, and into the
//! calls that need them.

use super::lists::Made;
use super::{unresolved, Finding, Lower, Res};
use crate::routes::Found;
use crate::scope::Scope;
use crate::tools::Tools;
use crate::types::connected::{names, Shaped};
use crate::types::Facts;
use doom_code::ir::Expr as Ir;
use doom_code::route::{Access, Body, Route};
use doom_code::tool::Toolbox;
use doom_code::{Builtin, Const};
use doom_syntax::Expr;

/// The function that says whether what somebody sends for `handler` keeps every promise of its types. `skip` are
/// the parameters that the server fills in.
fn keeps<'a>(
    (handler, skip): (usize, usize),
    line: u32,
    scope: &'a Scope<'a>,
    facts: &'a Facts<'a>,
    made: &mut Made<'a>,
) -> Res<Option<usize>> {
    let (module, f) = scope.functions.get(handler).ok_or_else(|| unresolved(line))?;
    let types: Vec<_> = f.params.iter().skip(skip).map(|p| &p.ty).collect();
    Lower::new((*module, &f.name), scope, facts, made).arguments(&types, line)
}

/// Each route with the type of its JSON.
pub(super) fn routes<'a>(
    found: Vec<Found>,
    scope: &'a Scope<'a>,
    facts: &'a Facts<'a>,
    made: &mut Made<'a>,
) -> Res<Vec<Route>> {
    let one = |(at, f): (usize, Found)| {
        if !f.json {
            return Ok(f.route);
        }
        let shape = facts.bodies.get(&at).and_then(Shaped::shape).ok_or_else(|| unresolved(f.line))?;
        let skip = 1 + usize::from(f.route.access != Access::Public);
        let keeps = keeps((f.route.handler, skip), f.line, scope, facts, made)?;
        Ok(Route { json: Some(Body { shape, keeps }), ..f.route })
    };
    found.into_iter().enumerate().map(one).collect()
}

pub(super) fn toolbox<'a>(
    tools: Tools,
    scope: &'a Scope<'a>,
    facts: &'a Facts<'a>,
    made: &mut Made<'a>,
) -> Res<Option<Toolbox>> {
    let Some((path, _)) = tools.path else { return Ok(None) };
    let names = names(scope);
    let one = |(at, t): (usize, crate::tools::FoundTool)| {
        let line = t.line;
        let f = scope.functions.get(t.handler).map(|(_, f)| f);
        let skip = usize::from(t.guard().is_some());
        let own: Vec<String> =
            f.into_iter().flat_map(|f| &f.params).skip(skip).map(|p| p.doc.clone()).collect();
        let takes = facts.arguments.get(&at).and_then(|s| s.described(scope, &names, &own));
        let takes = takes.ok_or_else(|| unresolved(line))?;
        let keeps = keeps((t.handler, skip), line, scope, facts, made)?;
        Ok(t.with(takes, keeps))
    };
    let tools = tools.all.into_iter().enumerate().map(one).collect::<Result<_, Finding>>()?;
    // A package has a name of its own, which the command puts in the place of this one.
    let server = scope.modules.first().map(|m| m.name.chars().take(64).collect()).unwrap_or_default();
    Ok(Some(Toolbox { server, path, tools }))
}

impl<'a> Lower<'a, '_> {
    /// `json.schema[T]()` passes on the type and what the source says about it.
    pub(super) fn schema(&mut self, e: &'a Expr) -> Res<Ir> {
        let shaped = self.facts.shapes.get(&(self.module, e.id));
        let described = shaped.and_then(|s| s.described(self.scope, &names(self.scope), &[]));
        let described = described.ok_or_else(|| unresolved(e.line))?;
        let [shape, about] =
            [described.shape.texts(), described.about_texts()].map(|l| Ir::Const(Const::List(l)));
        Ok(Ir::Builtin(Builtin::JsonSchema, vec![shape, about]))
    }

    /// `json.answer(status, x)` makes the JSON as `json` does, and an answer of it.
    pub(super) fn json_answer(&mut self, e: &'a Expr, args: &'a [Expr]) -> Res<Ir> {
        let [status, value] = args else { return Err(unresolved(e.line)) };
        let status = self.expr(status)?;
        let made = self.shaped(Builtin::JsonBuild, e, std::slice::from_ref(value))?;
        Ok(Ir::Builtin(Builtin::JsonAnswer, vec![status, made]))
    }
}
