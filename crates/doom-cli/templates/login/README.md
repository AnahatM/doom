# NAME

Private notes: people join with their e-mail address, sign in, and see only what they wrote.

```
doom dev --db notes.sqlite --sessions notes.sessions --mail-folder mail
```

Then open <http://localhost:8080/> and choose *Join*. The mail with the link stands in the folder `mail`, because `--mail-folder`
writes mail into files instead of sending it.

Doom keeps the accounts. It has pages to join, to choose a new password, to set up codes from an app, and to see and end the
sessions, all below `/login`. The program never sees a password, a code or a link.

| File | Holds |
| --- | --- |
| `src/main.doom` | the routes and the pages |
| `src/notes.doom` | the notes, each with its owner |
| `src/main_test.doom` | the tests, also of what must not work |
| `vendor/ui/` | the [library for pages](https://github.com/doom-lang/doom/blob/main/docs/ui.md): `doom guide ui` |
| `Doomfile` | what the program may do |

## On a server

1. In `src/main.doom` write the address of your site after `mail`, and in `needs` and in the `Doomfile` the server that sends your mail.
2. Give the program its secrets: `DOOM_SECRET_MAIL_USER` and `DOOM_SECRET_MAIL_PASSWORD`. If the user is no address, `DOOM_SECRET_MAIL_FROM`
   says who the mail comes from.
3. Start it with `--host notes.example.com` instead of `--mail-folder`, behind a proxy that adds HTTPS, which the log-in needs.

`doom guide accounts` has the rest. Coding agents begin with [AGENTS.md](AGENTS.md).
