//! An expression as a person reads it, for messages.

use doom_syntax::{BinOp, Expr, ExprKind, UnOp};

const MAX_SHOWN: usize = 100;

/// An expression on one line. Texts are left out, because one could be a key.
pub(crate) fn shown(e: &Expr) -> String {
    let mut out = String::new();
    write(e, 0, &mut out);
    if out.chars().count() > MAX_SHOWN {
        out = out.chars().take(MAX_SHOWN - 3).chain("...".chars()).collect();
    }
    out
}

fn write(e: &Expr, around: u8, out: &mut String) {
    // Whoever reads it sees only the beginning.
    if out.len() > MAX_SHOWN * 4 {
        return;
    }
    let list = |items: &[Expr], out: &mut String| {
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            write(item, 0, out);
        }
    };
    let fields = |fields: &[(String, Expr)], out: &mut String| {
        out.push_str(" { ");
        for (i, (name, value)) in fields.iter().enumerate() {
            out.push_str(if i > 0 { ", " } else { "" });
            out.push_str(&format!("{name}: "));
            write(value, 0, out);
        }
        out.push_str(" }");
    };
    match &e.kind {
        ExprKind::Int(n) => out.push_str(&n.to_string()),
        ExprKind::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        ExprKind::Str(t) if t.plain() == Some("") => out.push_str("\"\""),
        ExprKind::Str(_) => out.push_str("\"...\""),
        ExprKind::Var(name) => out.push_str(name),
        ExprKind::List(items) => {
            out.push('[');
            list(items, out);
            out.push(']');
        }
        ExprKind::Unary(op, a) => {
            out.push(if *op == UnOp::Neg { '-' } else { '!' });
            write(a, 7, out);
        }
        ExprKind::Binary(op, a, b) => {
            let (sign, strength) = sign(*op);
            let open = strength < around;
            out.push_str(if open { "(" } else { "" });
            write(a, strength, out);
            out.push_str(&format!(" {sign} "));
            write(b, strength + 1, out);
            out.push_str(if open { ")" } else { "" });
        }
        ExprKind::Index(a, b) => {
            write(a, 8, out);
            out.push('[');
            write(b, 0, out);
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
        ExprKind::None => out.push_str("none"),
        ExprKind::Some(a) => {
            out.push_str("some(");
            write(a, 0, out);
            out.push(')');
        }
        ExprKind::Struct(name, values) => {
            out.push_str(name);
            fields(values, out);
        }
        ExprKind::Field(a, name) => {
            write(a, 8, out);
            out.push_str(&format!(".{name}"));
        }
        ExprKind::With(a, values) => {
            write(a, 8, out);
            out.push_str(" with");
            fields(values, out);
        }
        ExprKind::Match(value, name, some, none) => {
            out.push_str("match ");
            write(value, 0, out);
            out.push_str(&format!(" {{ some({name}) => "));
            write(some, 0, out);
            out.push_str(", none => ");
            write(none, 0, out);
            out.push_str(" }");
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
