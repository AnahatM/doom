//! The statuses that a program can give an answer with JSON (SPEC.md section 14.3).

/// Each with what it says. A status that needs a header, such as 401, is not among them, because programs set
/// none.
pub const GIVEN: [(u16, &str); 9] = [
    (200, "OK"),
    (201, "Created"),
    (202, "Accepted"),
    (400, "Bad Request"),
    (403, "Forbidden"),
    (404, "Not Found"),
    (409, "Conflict"),
    (410, "Gone"),
    (422, "Unprocessable Content"),
];

/// The status with this number, if a program can give it.
pub fn given(n: i64) -> Option<u16> {
    GIVEN.iter().map(|(status, _)| *status).find(|status| i64::from(*status) == n)
}

/// All of them, for a message.
pub fn list() -> String {
    GIVEN.map(|(status, _)| status.to_string()).join(", ")
}

/// What one of them says.
pub fn meaning(status: u16) -> Option<&'static str> {
    GIVEN.iter().find(|(s, _)| *s == status).map(|(_, text)| *text)
}
