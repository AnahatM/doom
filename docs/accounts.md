# Accounts and e-mail

After this page people can join your site, sign in with a second factor and choose a new password when they lost the old one, and your program can send
mail. One line gives a program accounts, with everything that people expect of them:

```
module diary
needs db, http.serve("8080"), mail("smtp.example.com")

login "/login" accounts second_factor mail "https://diary.example.com" open => frame

route GET "/" login => home
route POST "/leave" login fresh "5m" => leave

fn main() {}

fn frame(title: Str, form: Html) -> Html {
    return html("<title>{title}</title><h1>{title}</h1>{form}")
}

fn home(req: Request, user: Str) -> Html {
    return frame("Hello", html("<p>You are {user}.</p><p><a href=\"/login/account\">Your account</a></p>"))
}

fn leave(req: Request, user: Str) -> Answer {
    account.remove(user)
    return redirect("/")
}
```

People can join with a link by e-mail, sign in, use codes from an app, choose a new password, and see and end their sessions. Doom makes
these pages, and `frame` puts them into the look of the program. The program never sees a password, a code, a link or a hash, so it cannot
leak one. `doom new notes --login` makes a whole package of this kind.

## The words

| After `login "/login" accounts` | Means |
| --- | --- |
| nothing | Doom keeps names and passwords in the database. The program makes accounts with `account.create` |
| `second_factor` | people may set up codes from an app such as Aegis, Google Authenticator or 1Password |
| `second_factor required` | they have to. After the first log-in they get to no other page before |
| `mail "https://diary.example.com"` | names are e-mail addresses, and a link by e-mail sets a new password. The text is the address of the site, to which links lead |
| `open` | whoever asks for a link gets an account. Without it, only people who were invited or whose account the program made |

They stand in this order. The function after `=>` takes a title and a form, `fn(title: Str, form: Html) -> Html`.
If a page needs something of its own, take `page: account.Page` as the first parameter: `if page == account.Page.SignIn { ... }`. The variants are
`SignIn`, `Again`, `Account`, `Password`, `Factor`, `Mail` and `New`, for the pages below. Do not compare the title, which is a text for people.
With [`ui`](ui.md) it is one line, and every page of the accounts has the look of the others: `return ui.door(site, title, form)`.

A route that says `login fresh "5m"` asks for the password again if it was given longer than five minutes ago. Use it for what cannot be
undone. The visitor comes back to the page with the form and sends it again.

## The pages

| Page | For |
| --- | --- |
| `/login`, `/logout` | signing in and out |
| `/login/account` | the own sessions, *Sign out everywhere*, and the ways to the next two. Put a link to it on your pages |
| `/login/password` | a new password for whoever knows the old one. All other sessions end |
| `/login/factor` | codes from an app: a picture to scan, the key as text, and ten recovery codes |
| `/login/mail`, `/login/new` | asking for a link, and choosing a password with it |
| `/login/again` | the question for the password before a `fresh` route |

A route of the program cannot have one of these paths (B005).

## Functions

| Function | Does |
| --- | --- |
| `account.create(name, password)` | makes an account. Gives `some(name)`, as Doom writes the name, or `none` if it is taken or cannot be one. A password of less than 15 characters stops the request (R040) |
| `account.invite(address)` | sends a link with which somebody gets an account. It is good for three days. Gives `false` if there were too many, or if this is no address. It says to nobody whether there is an account already |
| `account.remove(name)` | ends an account and its sessions. Remove the records of the person yourself |

`account.create` hashes the password, which takes 30 ms, and other changes wait for it. On a page for everyone, count how many strangers may join in
one minute. Links by e-mail need no such limit: a password is only hashed for whoever has a link, and beside the program.

A name is kept without spaces around it and in small letters, so `Ann` cannot look like `ann`. It can be in any script, with its vowel signs, tones
and points, such as `मुद्गल` or `ลิ้ม`. It does not mix letters that look alike, such as a Cyrillic `а` in `ann`, and marks stand in one order, so two
names that look the same are one. This is also the `user` that the handlers get:
use it as `owner` in your tables. An address cannot be changed later.

## Mail

```
module shop
needs mail("smtp.example.com"), log

fn main() {
    let order = input("order")
    if !mail.send("office@example.com", "An order", "Somebody ordered {order}.") { log("too many mails") }
}
```

`mail.send(to, subject, body)` hands a mail over and goes on. It answers `false` if there was too much mail. The body is a text, or
`html("...")` for a page. `needs mail("smtp.example.com")` names the one server that takes the mail of this module, and these variables say
who the program is there:

| Variable | Holds |
| --- | --- |
| `DOOM_SECRET_MAIL_USER`, `DOOM_SECRET_MAIL_PASSWORD` | the user and password at the mail server |
| `DOOM_SECRET_MAIL_FROM` | who mail comes from, such as `Diary <hello@example.com>`. Without it, it is the user |

`"smtp.example.com"` is port 465, encrypted from the start. `"smtp.example.com:587"` begins in the clear and is encrypted before anything
else is said; if the server does not offer that, nothing is sent. For other ports, write `"mail.example.com:2525 starttls"` or leave the
word out. There is no way to send without encryption or to a server with a wrong certificate. For a server with a certificate of your own
company there is `doom run --mail-roots company.pem`; if its address is a private one, write the address itself, such as `mail("10.0.0.5")`.

To try things out on your own computer, add `--mail-folder mail`: each mail becomes a file in this folder, and nothing is sent. Links lead to
`localhost` then.

**Who gets what.** A visitor never chooses who gets a mail (B031): otherwise your server would send whatever they want to anybody. On a page behind
the log-in, `mail.send(user, ...)` writes to the person who is signed in, and what belongs to them goes to nobody else (B035). If somebody else may
see a text, say so: `mail.send("office@example.com", "A question", personal.share(text))`. An address from the database or from `input` needs
`expect(address, "[a-zA-Z0-9.@_+-]+")` first.

People who got their account with a link have shown that the address is theirs. If the program makes accounts itself, or keeps them in a table of its
own, somebody could join with the address of somebody else.

**How much.** Five mails in an hour and 20 in a day to one person, 1,000 in an hour and 140 waiting for all. Links that visitors ask for
have limits of their own: 3 in an hour and 10 in a day for one address. Only what is really sent counts, so nobody can use up the links of
somebody else with invented addresses, and a browser on which somebody signed in before can always ask. If a proxy stands in front of the server, say so with
`https = true` and `proxies` in the Deployfile, or else all visitors look like one and there is no limit for each of them.

**When it goes wrong.** A request that stops sends nothing. If the mail server cannot be reached, Doom tries again after 2 seconds, 1 minute and 10
minutes, and then gives up and writes a line into the log. Mail waits in memory only, because a link in it must not lie on a disk: what waits is lost
when the server is killed, and people ask for a new link. [`doom stop`](running.md#stopping-and-starting) hands it in first. A program without routes
waits until its mail is sent, and ends with R050 if that fails.

## What Doom does for you

| Danger | What Doom does |
| --- | --- |
| A password is found out | A second factor stops whoever has only the password. Tries count together for the password and the code |
| Somebody finds out which of the two was wrong | Name, password and code are one form with one answer, and the same work |
| A code is seen and used again | Each code counts once, also in two requests at the same time and if the clock goes back |
| The phone is lost | Ten recovery codes, shown once and stored as digests, each good for one log-in |
| Somebody finds out who has an account | Asking for a link gives the same page for every address, at once. What follows happens after the answer |
| A link is read by somebody else | 256 random bits, stored as a digest, good for one hour and once. It ends with each change of the account. The next page does not have it in its address |
| A link leads to another server | Its address comes from the program and never from the request |
| A stolen link opens an account with a second factor | It sets the password. Signing in still needs the code |
| Somebody finds an open browser | A new password needs the old one, and a change of the second factor a password of the last five minutes |
| Somebody locks the owner out with wrong passwords | A browser that is known has its own count, and so has the one on which a link was used |
| Another site opens its own link while somebody types | The password counts only for the link of the page |
| Somebody changes an account and hopes that nobody sees it | The owner gets a mail. Many changes are joined into one mail, and none is left out |
| The page of the program takes the form apart | The form must stand whole in the page. Doom refuses `{form}` inside of another `<form>`, a `<select>`, a `<button>` and the like |
| The program reads the accounts by mistake | They are in tables that begin with `_doom_`. No statement of a program reaches these (R050) |
| Line breaks in a name or subject add a header | They stop the request (R040), and text goes out encoded |

Three things Doom cannot do. Somebody who reads the database file finds the secrets of the second factor, though no password: a server has to know
them to check a code. A proxy in front of the server may write the address of a page, with the link, into its own log; the link counts only once
and for a short time. And somebody who has your mailbox can choose a new password, so protect it well, and use a second factor.

If somebody lost both the phone and the recovery codes, make sure that it is them, stop the server, and end their second factor:

```sql
UPDATE _doom_accounts SET secret = NULL, step = NULL WHERE name = 'ann@example.com';
```

## Programs of version 0.1

`login "/login" => account, sign_in` goes on working, with a table of the program itself; [Web programs](web.md) shows it. `fresh` works there
too. The new pages need `accounts`. Doom does not read the hashes of an old table, so after such a change people need a link by e-mail for a new
password.
