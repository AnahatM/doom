//! A password that somebody typed, and what it is for (SPEC.md sections 14.3 and 14.14). It is checked on a thread
//! beside the program, because that takes long.

use crate::doom::{Res, FAULT};
use crate::login::Digest;
use crate::password::{hash, verify};
use doom_code::accounts::Page;
use std::sync::OnceLock;

/// What somebody gives their password for.
pub(crate) enum Purpose {
    SignIn,
    /// Somebody who is signed in shows that it is still them.
    Again,
    /// Somebody who is signed in wants another password.
    Change(New),
    /// A new password for whoever has this link, and nothing to check before.
    Link(New, String),
}

/// A new password, and its hash once it was made.
pub(crate) struct New {
    password: String,
    hash: OnceLock<String>,
}

impl New {
    fn of(password: String) -> New {
        New { password, hash: OnceLock::new() }
    }

    pub fn hash(&self) -> Res<&str> {
        self.hash.get().map(String::as_str).ok_or(FAULT)
    }
}

impl Purpose {
    pub fn change(new: String) -> Purpose {
        Purpose::Change(New::of(new))
    }

    fn wanted(&self) -> Option<&New> {
        match self {
            Purpose::SignIn | Purpose::Again => None,
            Purpose::Change(new) | Purpose::Link(new, _) => Some(new),
        }
    }
}

/// A password that has to be checked. That takes long enough to be done beside the program.
pub(crate) struct Guess {
    pub purpose: Purpose,
    pub name: String,
    pub password: String,
    /// What was typed as the code of the second factor.
    pub code: String,
    /// Whether too many tries came before this one. It is checked like any other, and wrong in any case.
    pub slowed: bool,
    pub stored: Option<String>,
    /// What the session holds on to: the stored hash, or a digest of it with the second factor.
    pub mark: Option<String>,
    pub keys: Vec<Digest>,
    /// Whether the browser is known.
    pub known: bool,
    /// The session that the browser has now.
    pub session: Option<Digest>,
    pub next: String,
}

impl Guess {
    /// The page of the runtime that it was typed into, or `None` for the log-in.
    pub fn page(&self) -> Option<Page> {
        match self.purpose {
            Purpose::SignIn => None,
            Purpose::Again => Some(Page::Again),
            Purpose::Change(_) => Some(Page::Password),
            Purpose::Link(..) => Some(Page::New),
        }
    }

    /// Choosing a password with a link.
    pub fn for_link(name: String, new: String, token: String) -> Guess {
        Guess {
            purpose: Purpose::Link(New::of(new), token),
            name,
            password: String::new(),
            code: String::new(),
            slowed: false,
            stored: None,
            mark: None,
            keys: Vec::new(),
            known: false,
            session: None,
            next: String::new(),
        }
    }

    /// Does the same work whether or not there is such an account, and whether or not the password is right: with
    /// a wrong code of the second factor, the time would tell that it is.
    pub fn check(&self) -> Res<bool> {
        let right = match self.purpose {
            Purpose::Link(..) => Ok(true),
            _ => self.verified(),
        };
        if let Some(new) = self.purpose.wanted() {
            // Nobody else has set it: each guess is checked once.
            let _ = new.hash.set(hash(&new.password)?);
        }
        right
    }

    fn verified(&self) -> Res<bool> {
        let right = verify(&self.password, self.stored.as_deref());
        if right.is_err() {
            verify(&self.password, None)?;
        }
        right
    }
}
