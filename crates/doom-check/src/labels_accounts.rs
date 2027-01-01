//! The labels of e-mail and of accounts that the runtime keeps (SPEC.md sections 14.13 and 14.14).

use super::who::says_who;
use super::{Analysis, Label, OWN, PERSONAL, REQUEST, U, UNSURE};
use doom_code::{mail, Builtin};
use doom_syntax::{Expr, Keeper};

impl<'a> Analysis<'a, '_> {
    /// Who gets a mail is nobody that a visitor picks, and what a person may see goes to this person.
    pub(super) fn mail(&mut self, args: &'a [Expr], labels: &[Label], line: u32) -> Label {
        let [to, subject, body] = labels else { return 0 };
        let b = Builtin::MailSend;
        self.no_secret(to | subject | body, b, line);
        // The name itself, because something that is joined to it can make another address of it.
        if !says_who(*to) || to & (PERSONAL | UNSURE) != 0 {
            if to & REQUEST != 0 {
                let msg = format!(
                    "a visitor chooses who gets this mail, so anyone could have it sent to anybody; {}() writes to \
                     the person who is signed in, to an address in the source, or to one from the database that \
                     passed expect(); account.invite(address) invites somebody",
                    b.name()
                );
                self.report.error(line, "B031", msg);
            } else if to & U != 0 {
                let msg = format!(
                    "untrusted value chooses who gets this mail in {}(); say what an address looks like: \
                     expect(address, \"[a-zA-Z0-9.@_+-]+\")",
                    b.name()
                );
                self.report.error(line, "B031", msg);
            } else if (to | subject | body) & OWN != 0 {
                let msg = "this mail has data of the person who is signed in and goes to somebody else; send it to \
                           the second parameter of the handler, or write personal.share(text) if the other one may see it";
                self.report.error(line, "B035", msg);
            }
        }
        if let Some(to) = args.first().and_then(Expr::plain).filter(|to| mail::address(to).is_none()) {
            let msg = format!("{}(): {to:?} is no address, such as \"office@example.com\"", b.name());
            self.report.error(line, "B021", msg);
        }
        if let Some(Err(why)) = args.get(1).and_then(Expr::plain).map(mail::subject) {
            self.report.error(line, "B021", format!("{}(): {why}", b.name()));
        }
        0
    }

    pub(super) fn account(&mut self, b: Builtin, labels: &[Label], line: u32) -> Label {
        let name = labels.first().copied().unwrap_or(0);
        self.no_secret(name, b, line);
        let mut kept = self.scope.modules.iter().flat_map(|m| &m.logins).filter_map(|l| match &l.keeper {
            Keeper::Runtime(accounts) => Some(accounts),
            Keeper::Program(_) => None,
        });
        // The tests of a package have no log-in of their own, and call what a program calls.
        let tested = self.scope.modules.first().is_some_and(|m| m.name.ends_with("_test"));
        let accounts = kept.next();
        if accounts.is_none() && !tested {
            let msg = format!(
                "{}() is about accounts that Doom keeps, and this program has none; write login \"/login\" accounts => \
                 page in the module with the routes",
                b.name()
            );
            self.report.error(line, "B003", msg);
        } else if b == Builtin::AccountInvite && !tested && accounts.is_some_and(|a| a.mail.is_none()) {
            let msg = "an invitation is a link by e-mail, so the log-in has to say where links lead: login \"/login\" \
                       accounts mail \"https://notes.example.com\" => page";
            self.report.error(line, "B003", msg);
        }
        match b {
            Builtin::AccountCreate => name,
            // Not even beside the name of the person, which together can be the name of another one.
            Builtin::AccountRemove if name & (PERSONAL | UNSURE) != 0 => {
                let msg = "this ends an account that the request names, and not that of the person who is signed in; \
                           use the second parameter of the handler, or write 'shared' in the route if everyone who \
                           is signed in may do this";
                self.report.error(line, "B035", msg);
                0
            }
            _ => 0,
        }
    }
}
