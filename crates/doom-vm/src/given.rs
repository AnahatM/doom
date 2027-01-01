//! JSON of a declared type that somebody sends: the body of a route that says `json`, and the arguments of a
//! tool (SPEC.md section 14.16). Whoever sent something else is told where it does not fit and what was
//! expected there, and never what they sent.

use crate::builtins::pay;
use crate::doom::{doom, Doom, Res, LIST_LIMIT};
use crate::machine::Machine;
use crate::request::Refused;
use crate::serve::Answer;
use crate::tolerant::{self, Misfit, Step, Why, TOO_DEEP};
use crate::value::{Data, Label, Value, NESTED};
use doom_code::limits;
use doom_code::route::Body;
use doom_code::shape::{Shape, Type};
use serde_json::json;

/// Where a text does not fit, and what should stand there.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Problem {
    /// Such as `lines[0].cents`. Empty for the whole.
    pub field: String,
    pub expected: String,
}

/// A type in the words of the format.
fn wanted(ty: &Type) -> String {
    match ty {
        Type::Int => "a whole number".into(),
        Type::Bool => "true or false".into(),
        Type::Str => "a string".into(),
        Type::Id => "a string with an id, such as 123e4567-e89b-42d3-a456-426614174000".into(),
        Type::List(_) => "a list".into(),
        Type::Map(_) | Type::Struct(_) => "an object".into(),
        Type::Option(inner) => format!("{} or null", wanted(inner)),
        // Nobody sends one.
        Type::Json => "nothing".into(),
    }
}

impl Problem {
    fn new(misfit: &Misfit) -> Problem {
        let mut field = String::new();
        for step in misfit.path.iter().rev() {
            match step {
                Step::Field(name) if field.is_empty() => field.push_str(name),
                Step::Field(name) => field.push_str(&format!(".{name}")),
                Step::Item(n) => field.push_str(&format!("[{n}]")),
                // Its name is what somebody sent.
                Step::Entry => field.push_str("[...]"),
            }
        }
        let expected = match &misfit.why {
            Why::Broken => "valid JSON".into(),
            Why::Type(ty) => wanted(ty),
            Why::Missing(ty) => format!("{}, and it is missing", wanted(ty)),
            Why::Unknown([]) => "an object without fields".into(),
            Why::Unknown(known) => {
                let known: Vec<&str> = known.iter().map(|(name, _)| name.as_str()).collect();
                format!("no other fields than {}", known.join(", "))
            }
            Why::Twice => "each name once".into(),
            Why::Control => "a string without control characters".into(),
        };
        Problem { field, expected }
    }

    fn whole(expected: String) -> Problem {
        Problem { field: String::new(), expected }
    }

    /// The same as one sentence, for a model.
    pub fn sentence(&self) -> String {
        let place = if self.field.is_empty() { "The arguments" } else { &self.field };
        format!("{place}: expected {}.", self.expected)
    }

    fn answer(&self) -> Answer {
        let body = json!({
            "status": 400, "title": "Bad Request", "field": self.field, "expected": self.expected,
        });
        Answer { status: 400, kind: "application/problem+json", body: body.to_string(), ..Answer::default() }
    }
}

impl Machine<'_> {
    /// The value that a text describes. What is in a field that is named like a password is a secret, as in a
    /// form.
    pub(crate) fn typed(&mut self, text: &str, shape: &Shape, label: Label) -> Res<Result<Value, Problem>> {
        pay(&mut self.fuel, text.len())?;
        match tolerant::given(text, shape, &self.heap, label.join(Label::VISITOR)) {
            Ok(value) => Ok(Ok(value)),
            Err(tolerant::Stop::Misfit(misfit)) => Ok(Err(Problem::new(&misfit))),
            // These are about the text. The others, such as too much memory, are about the program.
            Err(tolerant::Stop::Doom(TOO_DEEP | NESTED)) => {
                Ok(Err(Problem::whole("less nesting of lists and objects".into())))
            }
            Err(tolerant::Stop::Doom(LIST_LIMIT)) => {
                Ok(Err(Problem::whole(format!("at most {} items in one place", limits::LIST))))
            }
            Err(tolerant::Stop::Doom(d)) => Err::<_, Doom>(d),
        }
    }

    /// What is wrong if values from outside do not keep what their types promise. `keeps` is the function for it.
    pub(crate) fn unkept(&mut self, keeps: Option<usize>, args: &[Value]) -> Res<Option<Problem>> {
        let Some(keeps) = keeps else { return Ok(None) };
        match self.call(keeps, args.to_vec())?.data {
            Data::Bool(true) => Ok(None),
            Data::Bool(false) => Ok(Some(Problem::whole("values that keep what their type promises".into()))),
            _ => Err(doom("R004", "whether values keep a promise is true or false")),
        }
    }

    /// The body of a request for a route that takes JSON, or the answer for whoever sent something else.
    pub(crate) fn body(&mut self, text: &str, body: &Body, label: Label) -> Res<Result<Value, Answer>> {
        let given = match self.typed(text, &body.shape, label)? {
            Ok(value) => self.unkept(body.keeps, std::slice::from_ref(&value))?.map_or(Ok(value), Err),
            Err(problem) => Err(problem),
        };
        match given {
            Ok(value) => Ok(Ok(value)),
            Err(problem) => {
                self.refused(Refused(400, "the JSON does not fit the type"))?;
                Ok(Err(problem.answer()))
            }
        }
    }
}
