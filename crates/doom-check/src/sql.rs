//! Turning string-built SQL into a statement with bound parameters (SPEC.md section 6.3).

/// The statement text with one `?` per hole, or `None` if a hole sits inside a quoted fragment,
/// where it cannot be bound. The holes keep their order.
pub(crate) fn bind(parts: &[&str]) -> Option<String> {
    let mut out = String::new();
    let mut quotes = 0usize; // number of ' in `out`
    let mut cut = false; // drop the leading ' of the next part
    for (i, &lit) in parts.iter().enumerate() {
        let lit = if std::mem::take(&mut cut) { lit.strip_prefix('\'').unwrap_or(lit) } else { lit };
        out.push_str(lit);
        quotes += lit.matches('\'').count();
        let Some(next) = parts.get(i + 1) else { break };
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

    #[test]
    fn quoted_and_bare_holes_become_parameters() {
        assert_eq!(bind(&["a = '", "'"]).unwrap(), "a = ?");
        assert_eq!(bind(&["a = ", ""]).unwrap(), "a = ?");
        assert_eq!(bind(&["('", "','", "', 'it''s', ", ")"]).unwrap(), "(?,?, 'it''s', ?)");
        assert_eq!(bind(&["SELECT 'x'"]).unwrap(), "SELECT 'x'");
    }

    #[test]
    fn holes_inside_a_quoted_fragment_are_refused() {
        for lits in [&["LIKE '%", "%'"][..], &["'", " x'"], &["'a", "'"], &["'", "", "'"]] {
            assert_eq!(bind(lits), None, "{lits:?}");
        }
    }
}
