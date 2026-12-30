//! Turning string-built SQL into a statement with bound parameters (SPEC.md section 6.3).

use doom_syntax::StrLit;

/// The statement text with one `?` per hole, or `None` if a hole sits inside a quoted fragment,
/// where it cannot be bound. The holes keep their order.
pub(crate) fn bind(t: &StrLit) -> Option<String> {
    let mut out = String::new();
    let mut quotes = 0usize; // number of ' in `out`
    let mut cut = false; // drop the leading ' of the next part
    for (i, lit) in t.lits.iter().enumerate() {
        let lit = if std::mem::take(&mut cut) { lit.strip_prefix('\'').unwrap_or(lit) } else { lit };
        out.push_str(lit);
        quotes += lit.matches('\'').count();
        let Some(next) = t.lits.get(i + 1) else { break };
        if quotes % 2 == 1 {
            if !(out.ends_with('\'') && next.starts_with('\'')) {
                return None;
            }
            out.pop();
            quotes -= 1;
            cut = true;
        }
        out.push('?');
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::bind;
    use doom_syntax::StrLit;

    fn sql(lits: &[&str]) -> Option<String> {
        let holes = vec!["x".to_string(); lits.len() - 1];
        bind(&StrLit { lits: lits.iter().map(|s| s.to_string()).collect(), holes })
    }

    #[test]
    fn quoted_and_bare_holes_become_parameters() {
        assert_eq!(sql(&["a = '", "'"]).unwrap(), "a = ?");
        assert_eq!(sql(&["a = ", ""]).unwrap(), "a = ?");
        assert_eq!(sql(&["('", "','", "', 'it''s', ", ")"]).unwrap(), "(?,?, 'it''s', ?)");
        assert_eq!(sql(&["SELECT 'x'"]).unwrap(), "SELECT 'x'");
    }

    #[test]
    fn holes_inside_a_quoted_fragment_are_refused() {
        for lits in [&["LIKE '%", "%'"][..], &["'", " x'"], &["'a", "'"], &["'", "", "'"]] {
            assert_eq!(sql(lits), None, "{lits:?}");
        }
    }
}
