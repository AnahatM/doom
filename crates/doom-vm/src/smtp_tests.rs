#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use super::*;
use crate::letter::Kind;
use std::io;
use std::net::TcpListener;

/// A server that has its answers ready, whatever it is asked, and what it was asked.
struct Script<'a> {
    answers: &'a [u8],
    asked: Vec<u8>,
}

impl Read for Script<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.answers.read(buf)
    }
}

impl Write for Script<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.asked.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn hear(answers: &str) -> Res<(u16, Vec<String>)> {
    Talk::on(&mut Script { answers: answers.as_bytes(), asked: Vec::new() }).hear()
}

#[test]
fn answers() {
    let one = |code, texts: &[&str]| Ok((code, texts.iter().map(|t| t.to_string()).collect()));
    assert_eq!(hear("250 ok\r\n"), one(250, &["ok"]));
    assert_eq!(hear("250\r\n"), one(250, &[""]));
    assert_eq!(hear("250-a\r\n250-b\r\n250 c\r\n550 no\r\n"), one(250, &["a", "b", "c"]));
    for bad in [
        "",
        "\r\n",
        "25\r\n",
        "250",
        "250 ok\n",
        "250_ok\r\n",
        "+25 ok\r\n",
        "100 ok\r\n",
        "600 ok\r\n",
        "250-a\r\n251 b\r\n",
        "250-a\r\n",
        "250 a\0b\r\n",
        "HTTP/1.1 200 OK\r\n",
        &"250-x\r\n".repeat(LINES + 1),
        &format!("250 {}\r\n", "x".repeat(ANSWER)),
        &format!("250-{}\r\n", "x".repeat(200)).repeat(90),
    ] {
        assert_eq!(hear(bad), Err(UNREADABLE), "{:?}", bad.get(..40));
    }
}

/// Whatever is in a mail, only its last line ends it.
#[test]
fn a_dot_alone_ends_nothing() {
    for (text, sent) in [
        ("a\r\n", "a\r\n.\r\n"),
        ("a", "a\r\n.\r\n"),
        (".\r\n", "..\r\n.\r\n"),
        ("a\r\n.\r\nQUIT\r\n", "a\r\n..\r\nQUIT\r\n.\r\n"),
        ("..a\r\n.b", "...a\r\n..b\r\n.\r\n"),
        ("", "\r\n.\r\n"),
    ] {
        assert_eq!(stuffed(text), sent, "{text:?}");
    }
}

fn account() -> Account {
    Account { user: "ann".into(), password: "secret word".into() }
}

fn hand_in(answers: &str) -> (Res<()>, String) {
    let mut script = Script { answers: answers.as_bytes(), asked: Vec::new() };
    let from = Sender::new("notes@example.com").unwrap();
    let done = Talk::on(&mut script).hand_in(&account(), &from, "ann@example.com", "Subject: a\r\n\r\nb\r\n");
    (done, String::from_utf8(script.asked).unwrap())
}

#[test]
fn a_whole_talk() {
    let good = "250-m\r\n250 AUTH LOGIN PLAIN\r\n235 in\r\n250 a\r\n250 b\r\n354 go\r\n250 taken\r\n";
    let (done, asked) = hand_in(good);
    assert_eq!(done, Ok(()));
    let first =
        "EHLO example.com\r\nAUTH PLAIN AGFubgBzZWNyZXQgd29yZA==\r\nMAIL FROM:<notes@example.com>\r\n";
    assert!(asked.starts_with(first), "{asked}");
    assert!(asked.ends_with("DATA\r\nSubject: a\r\n\r\nb\r\n.\r\nQUIT\r\n"), "{asked}");
    // Each answer can be the last one, and the password goes nowhere if nobody asked for it.
    let answers: Vec<&str> = good.split_inclusive("\r\n").collect();
    for n in 0..answers.len() {
        assert_eq!(hand_in(&answers[..n].concat()).0, Err(UNREADABLE), "{n}");
    }
    for (offer, why) in [("250 m\r\n", NO_LOGIN), ("250-m\r\n250 AUTH CRAM-MD5\r\n", NO_LOGIN)] {
        let (done, asked) = hand_in(offer);
        assert_eq!((done, asked.contains("AUTH")), (Err(why), false));
    }
    assert_eq!(hand_in("250-m\r\n250 AUTH PLAIN\r\n535 no\r\n").0, Err(UNKNOWN));
    // One that is busy may let the program in later.
    assert!(matches!(hand_in("250-m\r\n250 AUTH PLAIN\r\n454 later\r\n").0, Err(Refused::Now(_))));
}

#[test]
fn a_silent_server_is_given_up() {
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = silent.local_addr().unwrap().port();
    for form in ["", " starttls"] {
        let relay = Relay::parse(&format!("127.0.0.1:{port}{form}")).unwrap();
        let (to, text) = ("ann@example.com".to_string(), "a".to_string());
        let letter =
            Letter { relay, to, subject: text.clone(), body: text, html: false, kind: Kind::Program };
        let started = Instant::now();
        let done = send(&Client::new().unwrap(), &account(), &Sender::new("a@example.com").unwrap(), &letter);
        assert_eq!(done, Err(Refused::Now("the mail server took too long")));
        assert!(started.elapsed() < WHOLE * 30);
    }
}
