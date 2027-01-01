//! An expression as a person reads it, for messages.

use doom_syntax::{BinOp, Expr, ExprKind, UnOp, UNWRAPPED};

const MAX_SHOWN: usize = 100;

/// An expression on one line. Texts are left out, because one could be a key.
pub(crate) fn shown(e: &Expr) -> String {
    let mut out = String::new();
    write(e, 0, true, &mut out);
    if out.chars().count() > MAX_SHOWN {
        out = out.chars().take(MAX_SHOWN - 3).chain("...".chars()).collect();
    }
    out
}

/// An expression as it can stand in the source.
pub(crate) fn source(e: &Expr) -> String {
    let mut out = String::new();
    write(e, 0, false, &mut out);
    out
}

/// `short` is for somebody who only looks at the beginning, and leaves the texts out.
fn write(e: &Expr, around: u8, short: bool, out: &mut String) {
    if short && out.len() > MAX_SHOWN * 4 {
        return;
    }
    let list = |items: &[Expr], out: &mut String| {
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            write(item, 0, short, out);
        }
    };
    let fields = |fields: &[(String, Expr)], out: &mut String| {
        out.push_str(" { ");
        for (i, (name, value)) in fields.iter().enumerate() {
            out.push_str(if i > 0 { ", " } else { "" });
            out.push_str(&format!("{name}: "));
            write(value, 0, short, out);
        }
        out.push_str(" }");
    };
    if let Some(name) = &e.written {
        out.push_str(name);
        if let ExprKind::List(items) = &e.kind {
            // The list of all variants, which nobody wrote one by one. A constant that is a list has only its name.
            let all = items.iter().any(|item| matches!(item.kind, ExprKind::Variant(..)));
            return out.push_str(if all { "()" } else { "" });
        }
        let mut between = "(";
        e.children(&mut |value| {
            out.push_str(between);
            write(value, 0, short, out);
            between = ", ";
        });
        return out.push_str(if between == "(" { "" } else { ")" });
    }
    match &e.kind {
        ExprKind::Int(n) => out.push_str(&n.to_string()),
        ExprKind::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        ExprKind::Str(t) if t.plain() == Some("") => out.push_str("\"\""),
        ExprKind::Str(_) if short => out.push_str("\"...\""),
        ExprKind::Str(t) => {
            out.push('"');
            for (i, lit) in t.lits.iter().enumerate() {
                for c in lit.chars() {
                    match c {
                        '"' | '\\' => out.extend(['\\', c]),
                        '{' | '}' => out.extend([c, c]),
                        '\n' => out.push_str("\\n"),
                        '\t' => out.push_str("\\t"),
                        c => out.push(c),
                    }
                }
                if let Some(hole) = t.holes.get(i) {
                    out.push('{');
                    write(hole, 0, short, out);
                    out.push('}');
                }
            }
            out.push('"');
        }
        ExprKind::Var(name) => out.push_str(name),
        ExprKind::List(items) => {
            out.push('[');
            list(items, out);
            out.push(']');
        }
        ExprKind::Unary(op, a) => {
            out.push(if *op == UnOp::Neg { '-' } else { '!' });
            write(a, 7, short, out);
        }
        ExprKind::Binary(op, a, b) => {
            let (sign, strength) = sign(*op);
            let open = strength < around;
            out.push_str(if open { "(" } else { "" });
            write(a, strength, short, out);
            out.push_str(&format!(" {sign} "));
            write(b, strength + 1, short, out);
            out.push_str(if open { ")" } else { "" });
        }
        ExprKind::Index(a, b) => {
            write(a, 8, short, out);
            out.push('[');
            write(b, 0, short, out);
            out.push(']');
        }
        ExprKind::Call(name, args) => {
            out.push_str(&format!("{name}("));
            list(args, out);
            out.push(')');
        }
        ExprKind::Query(..) => out.push_str("db.query(...)"),
        ExprKind::Parse(..) => out.push_str("json.parse(...)"),
        ExprKind::Read(..) => out.push_str("json.read(...)"),
        ExprKind::Schema(..) => out.push_str("json.schema(...)"),
        ExprKind::None => out.push_str("none"),
        ExprKind::Some(a) => {
            out.push_str("some(");
            write(a, 0, short, out);
            out.push(')');
        }
        ExprKind::Struct(name, values) => {
            out.push_str(name);
            fields(values, out);
        }
        ExprKind::Field(a, name) => {
            write(a, 8, short, out);
            out.push_str(&format!(".{name}"));
        }
        ExprKind::With(a, values) => {
            write(a, 8, short, out);
            out.push_str(" with");
            fields(values, out);
        }
        ExprKind::Match(value, name, _, none) if name == UNWRAPPED => {
            out.push_str(if around > 0 { "(" } else { "" });
            write(value, 1, short, out);
            out.push_str(" ?? ");
            write(none, 0, short, out);
            out.push_str(if around > 0 { ")" } else { "" });
        }
        ExprKind::If(cond, a, b) => {
            for (word, part) in [("if ", cond), (" { ", a), (" } else { ", b)] {
                out.push_str(word);
                write(part, 0, short, out);
            }
            out.push_str(" }");
        }
        ExprKind::Choose(value, _) => {
            out.push_str("match ");
            write(value, 0, short, out);
            out.push_str(" { ... }");
        }
        ExprKind::Each(each) => {
            out.push('[');
            write(&each.value, 0, short, out);
            let names: Vec<&str> = each.names().map(String::as_str).collect();
            out.push_str(&format!(" for {} in ", names.join(", ")));
            write(&each.over, 0, short, out);
            if let Some(cond) = &each.cond {
                out.push_str(" if ");
                write(cond, 0, short, out);
            }
            out.push(']');
        }
        // The checker wrote down how these were called.
        ExprKind::Variant(..) | ExprKind::VariantName(..) | ExprKind::VariantParse(..) => out.push('?'),
        ExprKind::Match(value, name, some, none) => {
            out.push_str("match ");
            write(value, 0, short, out);
            out.push_str(&format!(" {{ some({name}) => "));
            write(some, 0, short, out);
            out.push_str(", none => ");
            write(none, 0, short, out);
            out.push_str(" }");
        }
        ExprKind::AllAny(each) => {
            out.push_str(if around > 0 { "(" } else { "" });
            out.push_str(if each.all { "all " } else { "any " });
            out.push_str(&format!("{} in ", each.item));
            write(&each.over, 0, short, out);
            out.push_str(": ");
            write(&each.cond, 0, short, out);
            out.push_str(if around > 0 { ")" } else { "" });
        }
    }
}

fn sign(op: BinOp) -> (&'static str, u8) {
    match op {
        BinOp::Or => ("||", 1),
        BinOp::And => ("&&", 2),
        BinOp::Eq => ("==", 3),
        BinOp::Ne => ("!=", 3),
        BinOp::Lt => ("<", 4),
        BinOp::Le => ("<=", 4),
        BinOp::Gt => (">", 4),
        BinOp::Ge => (">=", 4),
        BinOp::Add => ("+", 5),
        BinOp::Sub => ("-", 5),
        BinOp::Mul => ("*", 6),
        BinOp::Div => ("/", 6),
        BinOp::Mod => ("%", 6),
    }
}
