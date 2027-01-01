#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::*;
use doom_code::route::{Access, Path};

#[test]
fn the_script_is_small_and_ends_where_it_should() {
    let (text, digest) = script();
    assert!(text.len() < 10 * 1024, "{}", text.len());
    // A browser would end the element here, or look for its end in another way.
    let lower = text.to_lowercase();
    assert!(!lower.contains("</script") && !lower.contains("<!--") && !lower.contains("<script"));
    assert!(text.is_ascii() && !text.contains(['\r', '\0']));
    assert_eq!((digest.len(), digest.ends_with('=')), (44, true));
    // None of these may ever be in it: they make code or markup out of a text.
    for bad in [
        "eval",
        "Function(",
        "innerHTML",
        "outerHTML",
        "insertAdjacent",
        "document.write",
        "DOMParser",
        "createContextualFragment",
        "import(",
        "srcdoc=",
    ] {
        assert!(!text.contains(bad), "{bad}");
    }
}

#[test]
fn only_the_script_of_this_site_asks_for_a_live_page() {
    use Method::{Get, Post};
    let status = |header, site, method, live| match asked(Some(header), site, method, live) {
        Ok(asked) => asked.map_or("none", Asked::name).to_string(),
        Err(Refused(status, _)) => status.to_string(),
    };
    for (header, site, method, live, wanted) in [
        ("page", None, Get, true, "page"),
        ("page", Some("same-origin"), Post, true, "page"),
        ("refresh", Some("same-origin"), Get, true, "refresh"),
        ("refresh", None, Post, true, "400"),
        ("Page", None, Get, true, "400"),
        ("", None, Get, true, "400"),
        ("page, page", None, Get, true, "400"),
        ("page", Some("none"), Get, true, "403"),
        ("page", Some("same-site"), Get, true, "403"),
        ("page", Some("cross-site"), Get, false, "403"),
        ("page", None, Get, false, "406"),
        ("page", None, Post, false, "412"),
    ] {
        assert_eq!(status(header, site, method, live), wanted, "{header} {site:?} {method:?} {live}");
    }
    assert_eq!(asked(None, Some("cross-site"), Get, true), Ok(None));
}

#[test]
fn only_a_page_gets_the_script() {
    let route = |method, live| Route {
        method,
        path: Path::parse("/").unwrap(),
        access: Access::Public,
        shared: false,
        upload: false,
        live,
        json: None,
        aside: false,
        fresh: None,
        handler: 0,
    };
    let page = || Answer { status: 200, kind: PAGE, body: "<p>hi</p>".into(), ..Answer::default() };
    let done = |answer: Answer, route: Route, asked| {
        let done = finish(answer, &route, asked, None).unwrap();
        (done.body.contains("<script"), done.live)
    };
    let (get, post) = (route(Method::Get, Live::Asked), route(Method::Post, Live::Asked));
    assert_eq!(done(page(), route(Method::Get, Live::No), None), (false, Part::None));
    assert_eq!(done(page(), get.clone(), None), (true, Part::Has));
    assert_eq!(done(page(), get.clone(), Some(Asked::Page)), (false, Part::Gets(Method::Get, None, None)));
    let clock = route(Method::Get, Live::Every(90));
    assert_eq!(
        done(page(), clock.clone(), Some(Asked::Refresh)),
        (false, Part::Gets(Method::Get, NonZero::new(90), None))
    );
    assert!(finish(page(), &clock, None, None).unwrap().body.contains("<p>hi</p><script data-every=\"90\">"));
    // Without the script a form is answered as ever.
    assert_eq!(done(page(), post.clone(), None), (false, Part::None));
    assert_eq!(done(page(), post.clone(), Some(Asked::Page)), (false, Part::Gets(Method::Post, None, None)));
    for other in ["application/json", "image/png", "text/plain; charset=utf-8", "text/csv; charset=utf-8"] {
        let answer = || Answer { status: 200, kind: other, body: "x".into(), ..Answer::default() };
        assert_eq!(done(answer(), get.clone(), None), (false, Part::None), "{other}");
        assert_eq!(done(answer(), get.clone(), Some(Asked::Page)), (false, Part::None), "{other}");
    }
}
