//! A type together with what its author wrote about it, and its JSON Schema (SPEC.md section 14.16).
//!
//! In an artifact it is two lists of texts: the shape, and for each struct its name, its description and a
//! description of each field. The compiler writes them, the judge checks them, and the runtime shows them to
//! the agents that may call a tool and to the models that shall answer in this form.

use crate::hides_something;
use crate::shape::{Shape, Type};
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;

/// Longest description, in scalar values.
pub const ABOUT: usize = 2_000;

/// What the author says about one struct. Texts are empty where nothing was said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About {
    pub name: String,
    pub text: String,
    /// For each field, in the order of the shape.
    pub fields: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Described {
    pub shape: Shape,
    /// For each struct of the shape.
    pub about: Vec<About>,
}

/// Who reads a schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reader {
    /// Somebody who sends such a value: what is an Option may be left out.
    Sender,
    /// A model that writes one. Each field has to be there, because the services that hold a model to a
    /// schema ask for that; `null` stands for `none`.
    Model,
}

/// Whether a description has no more than [`ABOUT`] characters.
pub fn fits(text: &str) -> bool {
    text.chars().count() <= ABOUT
}

/// Whether a text can stand in a description. A model reads it and does what it says, so there is nothing in it
/// that a person would not see.
pub fn told(text: &str) -> bool {
    fits(text) && !text.contains('\r') && !hides_something(text)
}

/// Whether a name is one that a schema can use as it is.
fn identifier(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

impl Described {
    /// `None` if the two lists do not belong together. The first struct may be without a name: that is the
    /// one for the arguments of a tool.
    pub fn parse(shape: &[&str], about: &[&str]) -> Option<Described> {
        let shape = Shape::parse(shape)?;
        let mut texts = about.iter().map(|t| told(t).then(|| (*t).to_string()));
        let mut next = || texts.next().flatten();
        let mut found: Vec<About> = Vec::with_capacity(shape.structs.len());
        let mut names = BTreeSet::new();
        for fields in &shape.structs {
            let (name, text) = (next()?, next()?);
            let named = identifier(&name) || (name.is_empty() && found.is_empty());
            if !named || !names.insert(name.clone()) {
                return None;
            }
            let fields = fields.iter().map(|_| next()).collect::<Option<_>>()?;
            found.push(About { name, text, fields });
        }
        texts.next().is_none().then_some(Described { shape, about: found })
    }

    /// The second list of texts. The first one is that of the shape.
    pub fn about_texts(&self) -> Vec<String> {
        let one = |a: &About| [a.name.clone(), a.text.clone()].into_iter().chain(a.fields.clone());
        self.about.iter().flat_map(one).collect()
    }

    /// The JSON Schema of the type, with the structs that it mentions under `$defs`.
    pub fn schema(&self, reader: Reader) -> Value {
        let writer = Writer { of: self, reader, place: "#/$defs/" };
        let mut out = match &self.shape.root {
            Type::Struct(at) => writer.object(*at),
            other => writer.of_type(other),
        };
        let used = self.used();
        if !used.is_empty() {
            out["$defs"] = writer.named(&used).into();
        }
        out
    }

    /// The structs that some type mentions. The root is there only if a value of it can hold another one.
    fn used(&self) -> BTreeSet<usize> {
        let fields = self.shape.structs.iter().flatten().map(|(_, ty)| ty);
        let root = Some(&self.shape.root).filter(|root| !matches!(root, Type::Struct(_)));
        fields.chain(root).filter_map(held).collect()
    }
}

/// The struct that a type is, or that it holds in lists, maps and options.
pub fn held(ty: &Type) -> Option<usize> {
    match ty.innermost() {
        Type::Struct(at) => Some(*at),
        _ => None,
    }
}

/// Writes the schemas of one shape. Each struct is written once and named everywhere else, so a schema grows
/// in line with its types, and one that holds itself has an end.
pub struct Writer<'a> {
    pub of: &'a Described,
    pub reader: Reader,
    /// Where the schemas of structs stand.
    pub place: &'a str,
}

impl Writer<'_> {
    fn name(&self, at: usize) -> &str {
        self.of.about.get(at).map_or("", |a| a.name.as_str())
    }

    pub fn of_type(&self, ty: &Type) -> Value {
        match ty {
            // Anything can stand there.
            Type::Json => json!({}),
            Type::Int => json!({ "type": "integer" }),
            Type::Bool => json!({ "type": "boolean" }),
            Type::Str => json!({ "type": "string" }),
            Type::Id => json!({ "type": "string", "format": "uuid" }),
            Type::List(item) => json!({ "type": "array", "items": self.of_type(item) }),
            Type::Map(value) => json!({ "type": "object", "additionalProperties": self.of_type(value) }),
            Type::Struct(at) => json!({ "$ref": format!("{}{}", self.place, self.name(*at)) }),
            Type::Option(inner) => {
                let mut inner = self.of_type(inner);
                match inner["type"].take() {
                    Value::Null if inner["$ref"].is_null() => json!({}),
                    Value::Null => json!({ "anyOf": [{ "$ref": inner["$ref"] }, { "type": "null" }] }),
                    ty => {
                        inner["type"] = json!([ty, "null"]);
                        inner
                    }
                }
            }
        }
    }

    pub fn object(&self, at: usize) -> Value {
        let none = Vec::new();
        let fields = self.of.shape.structs.get(at).unwrap_or(&none);
        let about = self.of.about.get(at);
        let mut properties = Map::new();
        let mut required = Vec::new();
        for (n, (name, ty)) in fields.iter().enumerate() {
            let mut property = self.of_type(ty);
            if let Some(text) = about.and_then(|a| a.fields.get(n)).filter(|t| !t.is_empty()) {
                property["description"] = json!(text);
            }
            properties.insert(name.clone(), property);
            if self.reader == Reader::Model || !matches!(ty, Type::Option(_)) {
                required.push(name);
            }
        }
        let mut out = json!({
            "type": "object", "properties": properties, "required": required, "additionalProperties": false,
        });
        if let Some(text) = about.map(|a| &a.text).filter(|t| !t.is_empty()) {
            out["description"] = json!(text);
        }
        out
    }

    /// The schemas of these structs, by name.
    pub fn named(&self, structs: &BTreeSet<usize>) -> Map<String, Value> {
        structs.iter().map(|at| (self.name(*at).to_string(), self.object(*at))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORDER: [&str; 3] = ["1", "id:Id,lines:List[2],note:Option[Str],next:Option[1]", "cents:Int"];
    const SAID: [&str; 9] = ["Order", "What was ordered.", "", "At least one.", "", "", "Line", "", "Net."];

    #[test]
    fn schemas() {
        let order = Described::parse(&ORDER, &SAID).unwrap();
        assert_eq!(order.about_texts(), SAID);
        assert_eq!(order.shape.texts(), ORDER);
        let line = json!({
            "type": "object", "additionalProperties": false, "required": ["cents"],
            "properties": { "cents": { "type": "integer", "description": "Net." } },
        });
        let object = json!({
            "type": "object", "additionalProperties": false, "required": ["id", "lines"],
            "description": "What was ordered.",
            "properties": {
                "id": { "type": "string", "format": "uuid" },
                "lines": { "type": "array", "items": { "$ref": "#/$defs/Line" }, "description": "At least one." },
                "note": { "type": ["string", "null"] },
                "next": { "anyOf": [{ "$ref": "#/$defs/Order" }, { "type": "null" }] },
            },
        });
        let mut root = object.clone();
        root["$defs"] = json!({ "Order": object, "Line": line });
        assert_eq!(order.schema(Reader::Sender), root);
        let all = json!(["id", "lines", "note", "next"]);
        assert_eq!(order.schema(Reader::Model)["required"], all);
        assert_eq!(order.schema(Reader::Model)["$defs"]["Order"]["required"], all);
        let plain = Described::parse(&["Map[List[Bool]]"], &[]).unwrap();
        let schema = json!({ "type": "object", "additionalProperties": { "type": "array", "items": { "type": "boolean" } } });
        assert_eq!(plain.schema(Reader::Sender), schema);
        let none = Described::parse(&["1", ""], &["", ""]).unwrap();
        let schema =
            json!({ "type": "object", "properties": {}, "required": [], "additionalProperties": false });
        assert_eq!(none.schema(Reader::Sender), schema);
    }

    #[test]
    fn lists_that_do_not_belong_together() {
        let long = "x".repeat(ABOUT + 1);
        for (shape, about) in [
            (&["1", "a:Int"][..], &[][..]),
            (&["1", "a:Int"], &["A", ""]),
            (&["1", "a:Int"], &["A", "", "", ""]),
            (&["1", "a:Int"], &["A b", "", ""]),
            (&["1", "a:Int"], &["A", &long, ""]),
            (&["1", "a:Int"], &["A", "", "\u{7}"]),
            (&["1", "a:2", ""], &["A", "", "", "A", ""]),
            (&["1", "a:2", ""], &["A", "", "", "", ""]),
            (&["Int"], &[""]),
            (&["Html"], &[]),
        ] {
            assert_eq!(Described::parse(shape, about), None, "{shape:?} {about:?}");
        }
    }

    #[test]
    fn a_description_has_only_what_a_person_sees() {
        assert!(told("a\nb") && !told("a\rb") && !told("a\u{200b}b") && !told(&"a".repeat(ABOUT + 1)));
    }

    /// Nobody sees that a line ends in two characters.
    #[test]
    fn a_line_of_a_description_ends_in_one_way() {
        assert!(told("a\nb\n") && !told("a\r\nb") && !told("a\r\n"));
    }
}
