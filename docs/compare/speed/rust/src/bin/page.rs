use std::fmt::Write;
fn escape(s: &str) -> String {
    let mut r = String::new();
    for c in s.chars() {
        match c {
            '<' => r.push_str("&lt;"),
            '>' => r.push_str("&gt;"),
            '&' => r.push_str("&amp;"),
            '"' => r.push_str("&quot;"),
            '\'' => r.push_str("&#x27;"),
            c => r.push(c),
        }
    }
    r
}
fn build(rows: usize) -> String {
    let mut page = String::from("<ul>");
    for n in 0..rows {
        let name = escape(&format!("Person {n} <b>"));
        write!(page, "<li title=\"{name}\">{name}: {n}</li>").unwrap();
    }
    page.push_str("</ul>");
    page
}
fn main() {
    for _ in 0..199 { std::hint::black_box(build(1000)); }
    println!("{}", build(1000));
}
