//! Attacks with attributes that a value leaves out, with values in a `<meta>`, and with addresses as text.

use super::{c, code_of, config, forge, list, pop, secret, seq};
use crate::Outcome;
use serde_json::{json, Value};

/// The constants after `"K"` and the parts of a template: 3 is "q", 4 is true, 5 is 7.
fn fill(html: &str, parts: &Value, values: &[Value], n: usize) -> (Outcome, String) {
    let end = [list(n), json!(["CALLB", html, 2]), json!(["CALLB", "respond", 1]), pop()];
    forge(json!(["K", parts, "q", true, 7]), seq(&[&[c(2)], values, &end]), config())
}

/// What a page is, or the code with which it stops.
fn page(html: &str, parts: Value, values: &[Value], n: usize) -> String {
    let (outcome, out) = fill(html, &parts, values, n);
    outcome.doom.map_or_else(|| out.trim_end().to_string(), |d| d.code.to_string())
}

fn input() -> [Value; 2] {
    [c(3), json!(["CALLB", "input", 1])]
}

#[test]
fn an_attribute_is_left_out_only_where_the_template_says_so() {
    let choice = |parts, values: &[Value]| page("html.choice", parts, values, 1);
    let (yes, no) = ([c(4)], [c(4), json!(["NOT", 0, 0])]);
    let some = [&input()[..], &[list(1)]].concat();
    let shown = "x&#x27; OR &#x27;1&#x27;=&#x27;1";
    let flag = || json!(["<input required='", "'>"]);
    assert_eq!(choice(flag(), &yes), "<input required>");
    assert_eq!(choice(flag(), &no), "<input>");
    let title = || json!(["<p title='", "'>"]);
    assert_eq!(choice(title(), &some), format!("<p title='{shown}'>"));
    assert_eq!(choice(title(), &input()), format!("<p title='{shown}'>"));
    assert_eq!(choice(title(), &[list(0)]), "<p>");
    // A text, a number or a list says neither that it is there nor that it is not.
    for wrong in [&input()[..], &[c(5)], &some, &[list(0)]] {
        assert_eq!(choice(flag(), wrong), "R004");
    }
    // An Option holds one value, and no list and no markup.
    let two = [&input()[..], &input(), &[list(2)]].concat();
    let inside = [&some[..], &[list(1)]].concat();
    let empty = [list(0), list(1)];
    let markup = [&[c(2)][..], &yes, &[list(1), json!(["CALLB", "html.choice", 2]), list(1)]].concat();
    for wrong in [&two, &inside, &empty.to_vec(), &markup] {
        assert_eq!(choice(json!(["<p title='", "'></p>"]), wrong), "R004");
    }
    // A flag has nothing beside its value.
    assert_eq!(choice(json!(["<input required='not ", "'>"]), &yes), "R034");
    // Everywhere else a list is what it was: a text with brackets.
    assert_eq!(choice(json!(["<p title='a ", "'>"]), &[list(0)]), "<p title='a []'>");
    assert_eq!(choice(json!(["<p>", "</p>"]), &[list(0)]), "<p>[]</p>");
}

#[test]
fn older_pages_keep_their_attributes() {
    let html = |parts, values: &[Value]| page("html", parts, values, 1);
    assert_eq!(html(json!(["<input required='", "'>"]), &[c(4)]), "<input required='true'>");
    assert_eq!(html(json!(["<input required='", "'>"]), &[c(5)]), "<input required='7'>");
    assert_eq!(html(json!(["<p title='", "'>"]), &[list(0)]), "<p title='[]'>");
    assert_eq!(html(json!(["<meta name='description' content='", "'>"]), &input()), "R034");
}

#[test]
fn a_value_that_is_left_out_is_still_checked() {
    let hidden = [&secret()[..], &[list(1)]].concat();
    let asked = [&secret()[..], &[c(3), json!(["EQ", 0, 0])]].concat();
    for (attribute, values) in [("title", &hidden), ("href", &hidden), ("hidden", &asked)] {
        let parts = json!([format!("<p {attribute}='"), "'>"]);
        assert_eq!(page("html.choice", parts, values, 1), "R030", "{attribute}");
    }
    for start in
        ["<p onclick='", "<p style='", "<script async='", "<p title=", "<svg a='", "<a href='https://"]
    {
        for values in [&[list(0)][..], &[c(4)]] {
            assert_eq!(page("html.choice", json!([start, "'></p>"]), values, 1), "R034", "{start}");
        }
    }
    // A template that is made while the program runs is no template.
    let made = [&input()[..], &[c(3), list(2), list(0), list(1), json!(["CALLB", "html.choice", 2]), pop()]]
        .concat();
    assert_eq!(code_of(json!(["K", 0, "q"]), json!(made)), "R031");
    // And an address keeps its rules.
    let link = |url: &str| {
        let code = [
            c(1),
            c(2),
            list(1),
            list(1),
            json!(["CALLB", "html.choice", 2]),
            json!(["CALLB", "respond", 1]),
        ];
        let (outcome, out) = forge(json!([["<a href='", "'>"], url]), seq(&[&code, &[pop()]]), config());
        (out, outcome.audit.iter().any(|e| e.contains("link.replaced")))
    };
    assert_eq!(link("javascript:alert(1)"), ("<a href='about:invalid'>\n".into(), true));
    assert_eq!(link("/a"), ("<a href='/a'>\n".into(), false));
}

#[test]
fn a_meta_never_sends_a_visitor_away() {
    let meta = |tag: &str| {
        let parts: Vec<&str> = tag.split('~').collect();
        let n = parts.len() - 1;
        let values: Vec<Value> = (0..n).flat_map(|_| input()).collect();
        page("html.choice", json!(parts), &values, n)
    };
    let shown = "x&#x27; OR &#x27;1&#x27;=&#x27;1";
    assert_eq!(
        meta("<meta name=description content='~'>"),
        format!("<meta name=description content='{shown}'>")
    );
    for bad in [
        "<meta http-equiv='refresh' content='~'>",
        "<meta http-equiv=refresh content='0;url=~'>",
        "<META HTTP-EQUIV='Refresh' CONTENT='~'>",
        "<meta name='description' content='~' http-equiv='refresh'>",
        "<meta http-equiv name='description' content='~'>",
        "<meta name='description' content='~' charset='utf-7'>",
        "<meta name='~' content='0;url=//evil.example'>",
        "<meta http-equiv='~' content='0;url=//evil.example'>",
        "<meta name='referrer' content='~'>",
        "<meta name='description' name='referrer' content='~'>",
        "<meta name='description' content='x' content='~'>",
        "<meta content='~'>",
        "<svg><meta name='description' content='~'></svg>",
        "<meta name='description' content='~'",
    ] {
        assert_eq!(meta(bad), "R034", "{bad}");
    }
}

#[test]
fn an_address_stays_on_this_server() {
    let url = |parts: Value, value: &str| {
        let code =
            [c(1), c(2), list(1), json!(["CALLB", "text.url", 2]), json!(["CALLB", "print", 1]), pop()];
        let (outcome, out) = forge(json!([parts, value]), json!(code), config());
        outcome.doom.map_or_else(|| out.trim_end().to_string(), |d| d.code.to_string())
    };
    assert_eq!(url(json!(["/a/", ""]), "../b?c"), "/a/..%2Fb%3Fc");
    assert_eq!(url(json!(["/a/", ""]), ".."), "about:invalid");
    assert_eq!(url(json!(["/", "/evil.example"]), ""), "about:invalid");
    for bad in
        ["", "a/", "//", "/\\", "https://a.example/", "/../", "/%2e%2e/", "/a b/", "/a#", "javascript:"]
    {
        assert_eq!(url(json!([bad, ""]), "x"), "R020", "{bad}");
    }
    assert_eq!(url(json!(["/a"]), "x"), "R004");
    let hidden = [&[c(2)][..], &secret(), &[list(1), json!(["CALLB", "text.url", 2]), pop()]].concat();
    assert_eq!(code_of(json!(["K", ["/", ""]]), json!(hidden)), "R030");
    let made = [&input()[..], &[list(1), list(0), json!(["CALLB", "text.url", 2]), pop()]].concat();
    assert_eq!(code_of(json!(["K", 0, "q"]), json!(made)), "R031");
}
