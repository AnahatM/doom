//! The pages of the log-in that belong to somebody who has an account (SPEC.md section 14.14). The program puts
//! its own page around each of them and sees nothing of what is typed. Nothing that a visitor typed comes back.

use crate::accounts::Asked;
use crate::doom::{doom, Doom, Res, FAULT};
use crate::guess::{Guess, Purpose};
use crate::login::{known_cookie, COOKIE, LINK, SESSION};
use crate::machine::Machine;
use crate::password::{random, MAX_PASSWORD, MIN_PASSWORD};
use crate::qr;
use crate::request::{Refused, Request};
use crate::serve::{Answer, Next};
use crate::shared::held;
use crate::totp::{self, Typed};
use crate::value::{Data, Label, TextBuf, Value};
use doom_code::accounts::{Factor, Page, FRAMES};
use doom_code::route::{Login, Route};
use doom_code::{calendar, hex, html, sha256_hex};
use serde_json::json;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How long ago the password may have been given for a change of the second factor.
const RECENT: Duration = Duration::from_secs(5 * 60);

/// Why a new password was not taken.
const NOT_A_PASSWORD: &str = "Type the same new password twice, with at least 15 characters.";
const WRONG: &str = "Something you typed is wrong, or there were too many tries.";
const OVER: &str = "This link has expired or was already used.";

const SWAPPED: &str = "Another link was opened in the meantime. Check the name, and type the password again.";
const NOT_WHOLE: Doom =
    doom("R034", "the page around the form of the log-in has it at a place where it does not stay whole");
const NOT_THERE: Doom = doom("R034", "the page around the form of the log-in does not have the form");

/// The names of the fields into which people type what no program may see. All of them count as names of secrets,
/// so that a program that got one of them by some way could still not let it out.
pub(crate) mod field {
    pub const PASSWORD: &str = "password";
    pub const CODE: &str = "passcode";
    pub const NEW: &str = "new_password";
    pub const AGAIN: &str = "again_password";
    /// A digest of the link for which a page was made.
    pub const LINK: &str = "link_token";
}

/// Says for which link a page was made. It is no help to whoever reads it.
fn page_digest(token: &str) -> String {
    sha256_hex(format!("page:{token}").as_bytes())
}

/// Markup of the runtime. Only [`Form::text`] takes what somebody else wrote.
#[derive(Default)]
struct Form {
    markup: String,
    /// Whether it is about the person who sees it.
    about: bool,
    /// Whether it has something that is shown once, such as a new key.
    sealed: bool,
}

impl Form {
    /// A form with something about the person who sees it.
    fn about_somebody() -> Self {
        Form { about: true, ..Form::default() }
    }

    fn html(mut self, markup: &str) -> Self {
        self.markup.push_str(markup);
        self
    }

    /// What nobody but the visitor may ever see. The page then loads nothing, so that no style can send away what
    /// it finds in the picture.
    fn sealed(mut self, markup: &str) -> Self {
        self.sealed = true;
        self.html(markup)
    }

    fn text(mut self, text: &str) -> Res<Self> {
        let mut buf = TextBuf::default();
        buf.escaped(text)?;
        self.markup.push_str(&buf.finish());
        Ok(self)
    }

    /// A sentence about what went wrong, which a screen reader says at once.
    fn alert(self, text: Option<&str>) -> Self {
        match text {
            Some(text) => self.html("<p role=\"alert\">").html(text).html("</p>\n"),
            None => self,
        }
    }

    fn begin(self, path: &str) -> Res<Self> {
        Ok(self.html("<form method=\"post\" action=\"").text(path)?.html("\">\n"))
    }

    /// The password that somebody has now, and the code if there can be one.
    fn proof(self, factor: Factor, label: &str) -> Self {
        let form = self
            .html("<p><label>")
            .html(label)
            .html(" <input name=\"")
            .html(field::PASSWORD)
            .html("\" type=\"password\" autocomplete=\"current-password\" required></label></p>\n");
        if factor == Factor::None {
            return form;
        }
        form.html("<p><label>Code from your app <input name=\"").html(field::CODE).html(
            "\" autocomplete=\"one-time-code\" autocapitalize=\"none\" spellcheck=\"false\"></label><br>\n\
             <small>Or a recovery code. Leave this empty if you have not set up an app.</small></p>\n",
        )
    }

    /// A new password, twice, because nobody sees what they type.
    fn new_password(self) -> Self {
        let field = |form: Form, label: &str, name: &str| {
            form.html(&format!(
                "<p><label>{label} <input name=\"{name}\" type=\"password\" autocomplete=\"new-password\" \
                 minlength=\"{MIN_PASSWORD}\" maxlength=\"{MAX_PASSWORD}\" required></label></p>\n"
            ))
        };
        let form = field(self, "New password (at least 15 characters)", field::NEW);
        field(form, "Repeat the new password", field::AGAIN)
    }

    fn end(self, button: &str) -> Self {
        self.html("<p><button>").html(button).html("</button></p>\n</form>\n")
    }

    /// A button that does one thing.
    fn button(self, path: &str, wanted: &str, button: &str) -> Res<Self> {
        let form = self.begin(path)?;
        let form = if wanted.is_empty() {
            form
        } else {
            form.html("<input type=\"hidden\" name=\"do\" value=\"").html(wanted).html("\">\n")
        };
        Ok(form.end(button))
    }

    fn link(self, path: &str, text: &str) -> Res<Self> {
        Ok(self.html("<p><a href=\"").text(path)?.html("\">").html(text).html("</a></p>\n"))
    }
}

/// A new password from a form, if it was typed twice and is long enough.
fn chosen(request: &Request) -> Option<String> {
    let (new, again) = (request.form.get(field::NEW)?, request.form.get(field::AGAIN)?);
    let length = new.chars().count();
    (new == again && (MIN_PASSWORD..=MAX_PASSWORD).contains(&length)).then(|| new.clone())
}

/// A time that was so long ago, for people.
fn shown(ago: Duration) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let then = i64::try_from(now.saturating_sub(ago).as_millis()).unwrap_or(0);
    let form = calendar::Form::new("YYYY-MM-DD hh:mm");
    form.ok().and_then(|form| form.write(then)).unwrap_or_default()
}

impl Machine<'_> {
    fn factor(&self) -> Factor {
        self.kept_accounts().map_or(Factor::None, |a| a.factor)
    }

    /// The page of the program around a form of the runtime. The program gets a mark in the place of the form, and
    /// the form comes there when the page is made. So the program sees nothing of it, and what it does with the
    /// mark cannot take the form apart.
    pub(crate) fn frame(
        &mut self,
        which: Option<Page>,
        title: &str,
        form: String,
        about: Label,
        status: u16,
    ) -> Res<Answer> {
        let page = self.login()?.page;
        let mut bytes = [0; 16];
        random(&mut bytes)?;
        let mark = format!("<!--{}-->", hex(&bytes));
        let given = Value::new(Data::Html(self.heap.text(mark.clone())?), Label::BEFORE.join(about));
        let args = if self.keeps_accounts() {
            vec![given]
        } else {
            let mut args = vec![self.heap.str(title.into(), Label::NONE)?, given];
            if self.program.functions.get(page).is_some_and(|f| f.params > args.len()) {
                let tag = FRAMES.iter().position(|(_, page)| *page == which).ok_or(FAULT)?;
                let tag = Value::int(i64::try_from(tag).map_err(|_| FAULT)?, Label::NONE);
                args.insert(0, self.heap.list(vec![tag], Label::NONE)?);
            }
            args
        };
        let answer = self.call(page, args)?;
        let is_page = matches!(answer.data, Data::Html(_));
        let mut answer = self.reply(&answer)?;
        if !is_page {
            return Err(doom("R004", "the page around the form must be Html"));
        }
        if let Some((before, after)) = answer.body.split_once(&mark) {
            // The form is there once, however often the page has it.
            let after = after.replace(&mark, "");
            html::holds_form(before, &after).map_err(|_| NOT_WHOLE)?;
            answer.body = format!("{before}{form}{after}");
        } else if !self.keeps_accounts() {
            // Somebody would miss what is shown once.
            return Err(NOT_THERE);
        }
        if status != 200 {
            answer.status = status;
        }
        Ok(answer)
    }

    fn framed(&mut self, which: Option<Page>, title: &str, form: Form, status: u16) -> Res<Answer> {
        let about = if form.about { Label::PERSON } else { Label::NONE };
        let mut answer = self.frame(which, title, form.markup, about, status)?;
        answer.sealed = form.sealed;
        Ok(answer)
    }

    /// What stands between a person who is signed in and a route: a second factor that is still missing, or a
    /// password that was given too long ago.
    pub(crate) fn held_up(
        &mut self,
        request: &Request,
        route: &Route,
        name: &str,
        now: Instant,
    ) -> Res<Option<Answer>> {
        if self.factor() == Factor::Required && self.kept(name)?.is_none_or(|k| k.secret.is_none()) {
            self.refused(Refused(303, "no second factor yet"))?;
            return Answer::redirect(self.own_path(Page::Factor)?).map(Some);
        }
        let Some(fresh) = route.fresh else { return Ok(None) };
        self.stale(request, Duration::from_secs(fresh.into()), now)
    }

    /// Asks for the password again if it was given longer ago than this.
    fn stale(&mut self, request: &Request, most: Duration, now: Instant) -> Res<Option<Answer>> {
        let Some(session) = &request.session else { return Err(FAULT) };
        let since = held(&self.shared.logins)?.since_password(session, now);
        if since.is_some_and(|since| since < most) {
            return Ok(None);
        }
        self.refused(Refused(303, "the password is asked for again"))?;
        let mut to = self.own_path(Page::Again)?;
        // What a form would have changed is sent once more by the visitor, from the page that it stands on.
        let back = if request.only_reads() { Some(request.target.clone()) } else { self.came_from(request) };
        if let Some(back) = back.filter(|back| self.gate.leads_to_page(back)) {
            to.push_str(&format!("?next={}", doom_code::url::percent_encoded(&back)));
        }
        Answer::redirect(to).map(Some)
    }

    /// The path of the page that a form stands on, if it is one of this server.
    fn came_from(&self, request: &Request) -> Option<String> {
        let (from, host) = (request.headers.get("referer")?, request.headers.get("host")?);
        let from = from.strip_prefix("https://").or_else(|| from.strip_prefix("http://"))?;
        from.strip_prefix(host.as_str()).map(String::from)
    }

    /// Answers the requests for the pages of the runtime but the log-in itself.
    pub(crate) fn own_page(&mut self, page: Page, request: &Request, now: Instant) -> Res<Next> {
        let reads = request.only_reads();
        match page {
            // These two are for people who are not signed in.
            Page::Mail if reads => self.mail_page(false).map(Next::Answer),
            Page::Mail => self.ask_for_link(request).map(Next::Answer),
            Page::New if reads => self.new_page(request).map(Next::Answer),
            Page::New => self.choose_password(request),
            Page::Again | Page::Account | Page::Everywhere | Page::Password | Page::Factor => {
                let Some(name) = self.person(request, now)? else {
                    self.refused(Refused(303, "not signed in"))?;
                    return self.to_login(request).map(Next::Answer);
                };
                match page {
                    Page::Again if reads => {
                        let next = self.next(request.query.get("next"))?;
                        self.again_page(&name, &next, false).map(Next::Answer)
                    }
                    Page::Again => self.guess(request, &name, Purpose::Again, now),
                    Page::Password if reads => self.password_page(None).map(Next::Answer),
                    Page::Password => match chosen(request) {
                        Some(new) => self.guess(request, &name, Purpose::change(new), now),
                        None => self.password_page(Some(NOT_A_PASSWORD)).map(Next::Answer),
                    },
                    Page::Factor => self.factor_page(request, &name, now).map(Next::Answer),
                    Page::Everywhere => self.sign_out_everywhere(&name).map(Next::Answer),
                    _ => self.account_page(request, &name, now).map(Next::Answer),
                }
            }
        }
    }

    // ---- the password

    /// The form of the log-in for accounts of the runtime. That for programs with a table of their own stands in
    /// `login.rs`.
    pub(crate) fn sign_in_page(&mut self, next: &str, failed: bool) -> Res<Answer> {
        let mail = self.kept_accounts().and_then(|a| a.mail.clone());
        let (label, kind) = if mail.is_some() { ("E-mail address", " type=\"email\"") } else { ("Name", "") };
        let path = self.login()?.path.to_string();
        let mut form = Form::default()
            .begin(&path)?
            .alert(failed.then_some(WRONG))
            .html("<input type=\"hidden\" name=\"next\" value=\"")
            .text(next)?
            .html("\">\n<p><label>")
            .html(label)
            .html(" <input name=\"name\"")
            .html(kind)
            .html(
                " autocomplete=\"username\" autocapitalize=\"none\" spellcheck=\"false\" required autofocus>\
                 </label></p>\n",
            )
            .proof(self.factor(), "Password")
            .end("Sign in");
        if let Some(mail) = mail {
            let text = if mail.open { "Sign up or reset your password" } else { "Reset your password" };
            form = form.link(&self.own_path(Page::Mail)?, text)?;
        }
        self.framed(None, "Sign in", form, if failed { 403 } else { 200 })
    }

    pub(crate) fn again_page(&mut self, name: &str, next: &str, failed: bool) -> Res<Answer> {
        let form = Form::about_somebody()
            .html("<p>Type your password again, <b>")
            .text(name)?
            .html("</b>.</p>\n")
            .begin(&self.own_path(Page::Again)?)?
            .alert(failed.then_some(WRONG))
            .html("<input type=\"hidden\" name=\"next\" value=\"")
            .text(next)?
            .html("\">\n")
            .proof(self.factor(), "Password")
            .end("Continue");
        self.framed(Some(Page::Again), "Confirm your password", form, if failed { 403 } else { 200 })
    }

    pub(crate) fn password_page(&mut self, problem: Option<&str>) -> Res<Answer> {
        let form = Form::about_somebody()
            .begin(&self.own_path(Page::Password)?)?
            .alert(problem)
            .proof(self.factor(), "Current password")
            .new_password()
            .end("Change password")
            .link(&self.own_path(Page::Account)?, "Back")?;
        self.framed(Some(Page::Password), "New password", form, if problem.is_some() { 403 } else { 200 })
    }

    pub(crate) fn wrong_password(&mut self) -> Res<Answer> {
        self.password_page(Some(WRONG))
    }

    // ---- links

    fn mail_page(&mut self, asked: bool) -> Res<Answer> {
        let mail = self.kept_accounts().and_then(|a| a.mail.clone()).ok_or(FAULT)?;
        let title = if mail.open { "Sign up or reset your password" } else { "Reset your password" };
        let form = if asked {
            let sent = if mail.open {
                "<p role=\"status\">An email with a link is on its way.</p>\n"
            } else {
                "<p role=\"status\">If there is an account for this address, an email with a link is on its way.</p>\n"
            };
            Form::default()
                .html(sent)
                .html("<p>The link works once, within an hour. Check your spam folder too.</p>\n")
        } else {
            Form::default()
                .html("<p>You will get an email with a link to choose a password.</p>\n")
                .begin(&self.own_path(Page::Mail)?)?
                .html(
                    "<p><label>E-mail address <input name=\"name\" type=\"email\" autocomplete=\"username\" \
                     required></label></p>\n",
                )
                .end("Send link")
        };
        let login = self.login()?.path.to_string();
        self.framed(Some(Page::Mail), title, form.link(&login, "Back to sign in")?, 200)
    }

    /// Gives the same answer for every address. What it leads to happens after the answer was sent.
    fn ask_for_link(&mut self, request: &Request) -> Res<Answer> {
        if let Some(name) = request.form.get("name").and_then(|name| self.account_name(name)) {
            let known = held(&self.shared.logins)?.knows(request.known.as_deref(), &name);
            self.asked = Some(Asked { name, network: request.network, known });
        }
        self.mail_page(true)
    }

    /// Makes the link that somebody asked for, once their answer is on its way.
    pub(crate) fn after_answer(&mut self) -> Res<()> {
        let Some(asked) = self.asked.take() else { return Ok(()) };
        self.step(true, |m| m.send_asked(&asked), Self::doomed)?;
        self.report()
    }

    /// Where a link leads. The token moves from the address into a cookie at once, so that neither the next page
    /// nor the history of the browser has it.
    fn new_page(&mut self, request: &Request) -> Res<Answer> {
        if let Some(token) = request.query.get("token") {
            let whole = token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit());
            let mut answer = Answer::redirect(self.own_path(Page::New)?)?;
            let token = if whole { token.as_str() } else { "none" };
            answer.cookies.push(format!("{LINK}={token}{COOKIE}; Max-Age=900"));
            return Ok(answer);
        }
        self.link_page(request, None)
    }

    fn link_page(&mut self, request: &Request, problem: Option<&str>) -> Res<Answer> {
        let name = match request.link.as_deref() {
            Some(token) => self.link_of(token)?,
            None => None,
        };
        let Some(name) = name else {
            let form =
                Form::default().alert(Some(OVER)).link(&self.own_path(Page::Mail)?, "Get a new link")?;
            return self.framed(Some(Page::New), "New password", form, 403);
        };
        let token = request.link.as_deref().unwrap_or_default();
        let form = Form::about_somebody()
            .html("<p>For <b>")
            .text(&name)?
            .html("</b>.</p>\n")
            .begin(&self.own_path(Page::New)?)?
            .alert(problem)
            .html(&format!("<input type=\"hidden\" name=\"{}\" value=\"", field::LINK))
            .html(&page_digest(token))
            .html("\">\n")
            .new_password()
            .end("Save password");
        self.framed(Some(Page::New), "New password", form, if problem.is_some() { 403 } else { 200 })
    }

    fn choose_password(&mut self, request: &Request) -> Res<Next> {
        let token = request.link.clone().unwrap_or_default();
        // The cookie belongs to the link that was opened last, which another site can do too. The page says whose
        // password somebody chooses, so the link has to be that of the page.
        if request.form.get(field::LINK) != Some(&page_digest(&token)) {
            return self.link_page(request, Some(SWAPPED)).map(Next::Answer);
        }
        let Some(new) = chosen(request) else {
            return self.link_page(request, Some(NOT_A_PASSWORD)).map(Next::Answer);
        };
        match self.link_of(&token)? {
            Some(name) => Ok(Next::Check(Guess::for_link(name, new, token))),
            None => self.link_page(request, None).map(Next::Answer),
        }
    }

    /// Stores the password that somebody chose with a link, if the link is still good. The visitor signs in with
    /// it, also with the second factor, which a link does not replace.
    pub(crate) fn linked(&mut self, token: &str, hash: &str, now: Instant) -> Res<Answer> {
        let Some(name) = self.link_of(token)? else {
            let form =
                Form::default().alert(Some(OVER)).link(&self.own_path(Page::Mail)?, "Get a new link")?;
            return self.framed(Some(Page::New), "New password", form, 403);
        };
        self.new_password(&name, hash)?;
        let mut logins = held(&self.shared.logins)?;
        logins.close_all(&name);
        // Whoever reads the mail of an account is its owner, and nobody may lock them out with wrong passwords.
        let known = logins.remember(&name, now)?;
        drop(logins);
        self.shared.save_logins()?;
        let mut answer = Answer::redirect(self.login()?.path.to_string())?;
        answer.cookies.push(format!("{LINK}={COOKIE}; Max-Age=0"));
        answer.cookies.push(known_cookie(&known));
        Ok(answer)
    }

    // ---- the account

    fn account_page(&mut self, request: &Request, name: &str, now: Instant) -> Res<Answer> {
        let limits = (self.config.site.idle, self.config.site.total);
        let sessions = held(&self.shared.logins)?.of(name, request.session.as_deref(), now, limits);
        let mut form =
            Form::about_somebody().html("<p>You are signed in as <b>").text(name)?.html("</b>.</p>\n");
        form = form.html("<h2>Where you are signed in</h2>\n<ul>\n");
        for s in sessions {
            let this = if s.this { " (this browser)" } else { "" };
            let line = format!("<li>Since {}, last used {} UTC{this}</li>\n", shown(s.begun), shown(s.used));
            form = form.html(&line);
        }
        form = form
            .html("</ul>\n")
            .button(&self.own_path(Page::Everywhere)?, "", "Sign out everywhere")?
            .html("<h2>Password</h2>\n")
            .link(&self.own_path(Page::Password)?, "Change password")?;
        if self.factor() != Factor::None {
            let on = self.kept(name)?.is_some_and(|k| k.secret.is_some());
            let state = if on { "It is on." } else { "It is off." };
            form = form
                .html("<h2>Two-factor sign-in</h2>\n<p>")
                .html(state)
                .html(" It asks for a code from an app on your phone, so your password alone is not enough.</p>\n")
                .link(&self.own_path(Page::Factor)?, if on { "Change" } else { "Set up" })?;
        }
        form = form.button(&Login::logout().to_string(), "", "Sign out")?;
        let first = self.next(None)?;
        self.framed(Some(Page::Account), "Your account", form.link(&first, "Back")?, 200)
    }

    fn sign_out_everywhere(&mut self, name: &str) -> Res<Answer> {
        let mut logins = held(&self.shared.logins)?;
        let ended = logins.close_all(name);
        logins.forget_browsers(name);
        drop(logins);
        self.shared.save_logins()?;
        self.note(json!({ "event": "login.everywhere", "name": name, "sessions": ended }))?;
        let mut answer = Answer::redirect(self.login()?.path.to_string())?;
        answer.cookies.push(format!("{SESSION}={COOKIE}; Max-Age=0"));
        Ok(answer)
    }

    // ---- the second factor

    /// Whoever finds an open browser must not be able to lock its owner out, so these need a recent password.
    fn factor_page(&mut self, request: &Request, name: &str, now: Instant) -> Res<Answer> {
        if let Some(answer) = self.stale(request, RECENT, now)? {
            return Ok(answer);
        }
        if request.only_reads() {
            return self.factor_choices(name, None);
        }
        let session = request.session.as_deref().ok_or(FAULT)?;
        let on = self.kept(name)?.is_some_and(|k| k.secret.is_some());
        match request.form.get("do").map(String::as_str) {
            Some("begin") => {
                let secret = totp::secret()?;
                held(&self.shared.logins)?.offer(session, &secret, now);
                self.offered(name, &secret)
            }
            Some("confirm") => self.confirm(request, name, session, now),
            Some("codes") if on => {
                let codes = self.new_codes(name)?;
                self.recovery_page(&codes)
            }
            Some("off") if on && self.factor() == Factor::Allowed => {
                self.end_factor(name)?;
                let mut answer = Answer::redirect(self.own_path(Page::Account)?)?;
                self.renew(name, session, now, &mut answer)?;
                Ok(answer)
            }
            _ => self.factor_choices(name, Some("That is not possible.")),
        }
    }

    fn factor_choices(&mut self, name: &str, problem: Option<&str>) -> Res<Answer> {
        let path = self.own_path(Page::Factor)?;
        let on = self.kept(name)?.is_some_and(|k| k.secret.is_some());
        let mut form = Form::about_somebody().alert(problem);
        if on {
            let left = self.accounts_db()?.codes_left(name)?;
            form = form
                .html(&format!(
                    "<p>You sign in with a code from an app. You have {left} recovery codes left.</p>\n"
                ))
                .button(&path, "codes", "Get new recovery codes")?
                .button(&path, "begin", "Use another app")?;
            if self.factor() == Factor::Allowed {
                form = form.button(&path, "off", "Turn off codes")?;
            }
        } else {
            form = form
                .html(
                    "<p>An app on your phone shows a new code every 30 seconds. You type it when you sign in, so your \
                     password alone is not enough.</p>\n",
                )
                .button(&path, "begin", "Set up")?;
        }
        if on || self.factor() == Factor::Allowed {
            form = form.link(&self.own_path(Page::Account)?, "Back")?;
        }
        self.framed(Some(Page::Factor), "Two-factor sign-in", form, if problem.is_some() { 403 } else { 200 })
    }

    /// Shows a new secret, this once.
    fn offered(&mut self, name: &str, secret: &str) -> Res<Answer> {
        let site = match self.kept_accounts().and_then(|a| a.mail.as_ref()) {
            Some(mail) => mail.site.split_once("://").map_or("", |(_, host)| host).to_string(),
            None => self.program.modules.get(self.program.entry).map(|m| m.name.clone()).ok_or(FAULT)?,
        };
        let address = totp::address(&site, name, secret);
        // A name can be too long for a picture. The key is there in any case.
        let picture = qr::svg(&address).map(|picture| format!("<p>{picture}</p>\n")).unwrap_or_default();
        // There is no link that opens the app with the key, because a style can read what is in a link.
        let form = Form::about_somebody()
            .html("<p>Scan this with an authenticator app, or type in the key.</p>\n")
            .sealed(&format!("{picture}<p>Key: <code>{secret}</code></p>\n"))
            .html("<p>The key is shown only once.</p>\n");
        let form = self.confirming(form)?;
        self.framed(Some(Page::Factor), "Two-factor sign-in", form, 200)
    }

    fn confirming(&self, form: Form) -> Res<Form> {
        Ok(form
            .begin(&self.own_path(Page::Factor)?)?
            .html(
                "<input type=\"hidden\" name=\"do\" value=\"confirm\">\n<p><label>Code from the app \
                 <input name=\"",
            )
            .html(field::CODE)
            .html("\" inputmode=\"numeric\" autocomplete=\"one-time-code\" required></label></p>\n")
            .end("Turn on"))
    }

    fn confirm(&mut self, request: &Request, name: &str, session: &str, now: Instant) -> Res<Answer> {
        let offered = held(&self.shared.logins)?.offered(session, now);
        let Some(secret) = offered else {
            return self.factor_choices(name, Some("That took too long. Please begin again."));
        };
        let wall = crate::builtins::clock()?.as_secs();
        let step = match totp::tidy(request.form.get(field::CODE).map_or("", String::as_str)) {
            Typed::Code(code) => totp::step(&secret, &code, wall, None),
            _ => None,
        };
        let Some(step) = step else {
            let form =
                Form::about_somebody().alert(Some("This code is wrong. Type the next one from the app."));
            let form = self.confirming(form)?;
            return self.framed(Some(Page::Factor), "Two-factor sign-in", form, 403);
        };
        held(&self.shared.logins)?.taken(session);
        let codes = self.begin_factor(name, &secret, step)?;
        let mut answer = self.recovery_page(&codes)?;
        self.renew(name, session, now, &mut answer)?;
        Ok(answer)
    }

    fn recovery_page(&mut self, codes: &[String]) -> Res<Answer> {
        let line = |code: &String| format!("<li><code>{}</code></li>\n", totp::shown(code));
        let form = Form::about_somebody().html(
            "<p>Save these recovery codes somewhere other than your phone. Each one works once instead of the \
             app. They are shown only once.</p>\n<ul>\n",
        );
        let form = form.sealed(&codes.iter().map(line).collect::<String>());
        let form = form.html("</ul>\n").link(&self.own_path(Page::Account)?, "I have saved them")?;
        self.framed(Some(Page::Factor), "Recovery codes", form, 200)
    }

    /// Ends the other sessions of a person after a change of the account, and gives this one a new token.
    fn renew(&mut self, name: &str, session: &str, now: Instant, answer: &mut Answer) -> Res<()> {
        let mark = self.kept(name)?.ok_or(FAULT)?.mark();
        let new = held(&self.shared.logins)?.renew(name, &mark, session, now)?;
        answer.cookies.push(format!("{SESSION}={new}{COOKIE}"));
        self.shared.save_logins()
    }
}

#[cfg(test)]
#[path = "account_tests.rs"]
mod tests;
