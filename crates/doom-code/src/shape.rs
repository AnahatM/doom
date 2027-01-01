//! The type of a value as `json` and `json.parse` pass it to the runtime (SPEC.md section 8).
//!
//! It is a list of texts. The first is a type; the others are the structs it mentions, by position,
//! as `name:type,name:type`. A type is `Int`, `Bool`, `Str`, `Id`, `Json`, `List[T]`, `Map[T]`, `Option[T]` or the
//! position of a struct.

use crate::limits;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Type {
    Int,
    Bool,
    Str,
    Id,
    /// JSON that is written already. It can only be a part of what is written, never of what is read.
    Json,
    List(Box<Type>),
    Map(Box<Type>),
    Option(Box<Type>),
    /// Position in [`Shape::structs`].
    Struct(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shape {
    pub root: Type,
    /// The fields of each struct, in the order in which a value holds them.
    pub structs: Vec<Vec<(String, Type)>>,
}

impl Shape {
    pub fn parse(texts: &[&str]) -> Option<Shape> {
        let (root, structs) = texts.split_first()?;
        let fields = |text: &&str| {
            let mut fields: Vec<(String, Type)> = Vec::new();
            for field in text.split(',').filter(|_| !text.is_empty()) {
                let (name, ty) = field.split_once(':')?;
                let named = !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
                if !named || fields.iter().any(|(n, _)| n == name) {
                    return None;
                }
                fields.push((name.into(), Type::parse(ty, structs.len())?));
            }
            Some(fields)
        };
        Some(Shape {
            root: Type::parse(root, structs.len())?,
            structs: structs.iter().map(fields).collect::<Option<_>>()?,
        })
    }
}

impl Shape {
    /// Whether JSON that is written already stands somewhere in it.
    pub fn holds_json(&self) -> bool {
        let fields = self.structs.iter().flatten().map(|(_, ty)| ty);
        fields.chain([&self.root]).any(|ty| *ty.innermost() == Type::Json)
    }

    /// The list of texts from which it was read. A shape has one form only.
    pub fn texts(&self) -> Vec<String> {
        let one = |fields: &Vec<(String, Type)>| {
            fields.iter().map(|(name, ty)| format!("{name}:{ty}")).collect::<Vec<_>>().join(",")
        };
        std::iter::once(self.root.to_string()).chain(self.structs.iter().map(one)).collect()
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Type::Int => f.write_str("Int"),
            Type::Bool => f.write_str("Bool"),
            Type::Str => f.write_str("Str"),
            Type::Id => f.write_str("Id"),
            Type::Json => f.write_str("Json"),
            Type::List(of) => write!(f, "List[{of}]"),
            Type::Map(of) => write!(f, "Map[{of}]"),
            Type::Option(of) => write!(f, "Option[{of}]"),
            Type::Struct(at) => write!(f, "{}", at + 1),
        }
    }
}

impl Type {
    /// What it holds in lists, maps and options, or itself.
    pub fn innermost(&self) -> &Type {
        let mut ty = self;
        while let Type::List(inner) | Type::Map(inner) | Type::Option(inner) = ty {
            ty = inner;
        }
        ty
    }

    fn parse(text: &str, structs: usize) -> Option<Type> {
        let mut rest = text;
        let mut around: Vec<fn(Box<Type>) -> Type> = Vec::new();
        let mut optional = false;
        while let Some((name, inner)) = rest.split_once('[') {
            let of: fn(Box<Type>) -> Type = match name {
                "List" => Type::List,
                "Map" => Type::Map,
                // `null` could mean two things.
                "Option" if optional => return None,
                "Option" => Type::Option,
                _ => return None,
            };
            optional = name == "Option";
            rest = inner.strip_suffix(']')?;
            around.push(of);
            if around.len() > limits::NESTING as usize {
                return None;
            }
        }
        let inner = match rest {
            "Int" => Type::Int,
            "Bool" => Type::Bool,
            "Str" => Type::Str,
            "Id" => Type::Id,
            "Json" => Type::Json,
            n => {
                let at =
                    n.parse::<usize>().ok().filter(|at| (1..=structs).contains(at) && at.to_string() == n)?;
                Type::Struct(at - 1)
            }
        };
        Some(around.into_iter().rev().fold(inner, |t, of| of(Box::new(t))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes() {
        assert_eq!(Shape::parse(&["Id"]).unwrap().root, Type::Id);
        let s = Shape::parse(&["List[1]", "id:Int,next:Option[1]", ""]).unwrap();
        assert_eq!(s.root, Type::List(Box::new(Type::Struct(0))));
        assert_eq!(s.structs[0][1], ("next".into(), Type::Option(Box::new(Type::Struct(0)))));
        assert!(s.structs[1].is_empty());
        assert_eq!(s.texts(), ["List[1]", "id:Int,next:Option[1]", ""]);
        for bad in [
            &[][..],
            &[""],
            &["Html"],
            &["1"],
            &["0", ""],
            &["2", ""],
            &["01", ""],
            &["+1", ""],
            &["List"],
            &["List[Int"],
            &["List[Int]]"],
            &["Set[Int]"],
            &["Option[Option[Int]]"],
            &["Int", "a"],
            &["Int", "a:"],
            &["Int", ":Int"],
            &["Int", "a:Int,"],
            &["Int", "a:Int,a:Str"],
            &["Int", "a b:Int"],
        ] {
            assert_eq!(Shape::parse(bad), None, "{bad:?}");
        }
        let deep = format!("{}Int{}", "List[".repeat(201), "]".repeat(201));
        assert_eq!(Shape::parse(&[&deep]), None);
    }
}
