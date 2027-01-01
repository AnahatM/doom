//! Functions with contracts, tried by `doom test` with values that it makes (SPEC.md section 2.5).

use super::{secret_word, stopped, with_main, Ready, Wanted};
use crate::compile;
use crate::doomfile::Doomfile;
use crate::finding::Finding;
use crate::package::Package;
use crate::property::Wish;
use crate::Extent;
use doom_check::Alone;
use doom_syntax::Function;
use std::collections::HashSet;
use std::path::PathBuf;

/// The functions with contracts in the modules of this program that nobody has tried yet. One that does not
/// compile with text from outside, such as one for secrets, is left out.
pub(super) fn promised(
    package: &Package,
    rules: Option<&Doomfile>,
    seen: &mut HashSet<(PathBuf, String)>,
) -> Result<Vec<Ready>, Vec<Finding>> {
    let mut ready = Vec::new();
    for Alone { module: at, function, needs, numbers, texts } in doom_check::alone(&package.modules) {
        let (Some(module), Some(file)) = (package.modules.get(at), package.files.get(at)) else { continue };
        let Some(f) = module.functions.iter().find(|f| f.name == function) else { continue };
        let test = at == 0 && (f.name.starts_with("test_") || stopped(f).is_some());
        // Whoever wrote a dependency tests it.
        let foreign = at != 0 && rules.is_some_and(|r| r.dependencies.holder(&module.name).is_some());
        let wishes = f.params.iter().map(|p| Wish::within(p, &package.modules, at));
        let Some(wishes) = wishes.collect::<Option<Vec<_>>>().filter(|w| !w.is_empty()) else { continue };
        if test || foreign || !seen.insert((file.path.clone(), function.clone())) {
            continue;
        }
        let (passed, began) = (secret_word("passed")?, secret_word("began")?);
        // Without the names of the parameters: a function for passwords gets text that is none.
        let args: Vec<String> =
            wishes.iter().enumerate().map(|(i, w)| w.read_as(&format!("generated {i}"))).collect();
        let body = format!("{function}({}) print(\"{passed}\")", args.join(", "));
        let mut modules = package.modules.clone();
        if let Some(entry) = modules.get_mut(at) {
            *entry = with_main(&file.path, &file.text, &body, Some((&function, &began)))?;
        }
        // Nothing but this function and what it calls, so that nothing else can be wrong.
        for (i, m) in modules.iter_mut().enumerate() {
            let called = |f: &Function| needs.contains(&(i, f.name.clone())) || (i == at && f.name == "main");
            m.functions.retain(called);
            m.routes.clear();
            m.logins.clear();
            m.jobs.clear();
            m.migrations.clear();
            m.toolboxes.clear();
            m.tools.clear();
            m.needs.clear();
        }
        let mut files = package.files.clone();
        modules.swap(0, at);
        files.swap(0, at);
        let Ok(sealed) = compile(&Package { modules, files }, rules, Extent::Part, None, &[]) else {
            continue;
        };
        ready.push(Ready {
            file: file.path.clone(),
            line: f.line,
            name: format!("{}.{function}", module.name),
            wishes,
            near: Some((numbers.into_iter().collect(), texts.into_iter().collect())),
            wanted: Wanted::Kept,
            program: sealed.judged,
            passed,
            began: Some(began),
            trace: None,
        });
    }
    Ok(ready)
}
