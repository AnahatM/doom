# Lexicon

*Doom* is the old word for a judgment, and the language takes it at its word. Seven words, and you are fluent.

| Word | | Means | In use |
| --- | --- | --- | --- |
| **doom** | noun | A judgment. From the Old English dōm: a law, a sentence, a decision. | “Every program meets its doom before it meets your data.” |
| **judge** | noun, verb | The part of Doom that checks a program nobody vouched for. Also what you do with `doom judge`. | “Don’t trust the build. Judge it.” |
| **verdict** | noun | What the compiler found and repaired, line by line, kept inside the program. | “What’s the verdict?” “Three repairs, no secrets out.” |
| **sealed** | adjective | Judged, and closed. Change one byte and it never runs again. | “Ship it sealed.” |
| **doomed** | adjective | Stopped by the machine, in the middle of the forbidden instruction. | “Somebody tried an injection last night. Doomed.” |
| **Doomfile** | noun | The short list of what a program may touch. Everything else is out of reach. | “It’s not in the Doomfile, so it can’t.” |
| **forged** | adjective | Bytecode that no compiler made. It gets the same treatment as everybody else. | “Forged? Doomed anyway.” |

## A few more

| Say | When |
| --- | --- |
| **to doom something** | the machine stopped it: "the runtime doomed the request, and the server went on" |
| **a repair** | the compiler fixed the line for you, and wrote it down: "two repairs, both SQL" |
| **untrusted, secret, personal** | the labels of a value: "that's untrusted, it can't pick the server" |
| **to vouch for something** | `expect` says which form a text may have, and the verdict lists every place that does it |
| **swift judgment** | `doom check`, which looks at everything and writes nothing |

## Files and messages

| You see | It is |
| --- | --- |
| `app.doom` | source |
| `app.doomed` | the sealed program |
| `Doomfile` | what a package may touch |
| `error[B030]` | the compiler refused it |
| `judgment failed[J002]` | the judge refused it |
| `DOOMED[R031]` | the machine stopped it |

[Error codes](errors.md) explains each of them.

## Wear it

For the README of a program that passed:

```
[![Judged by Doom](https://raw.githubusercontent.com/doom-lang/doom/main/docs/assets/judged.svg)](https://github.com/doom-lang/doom)
[![Sealed with Doom](https://raw.githubusercontent.com/doom-lang/doom/main/docs/assets/sealed.svg)](https://github.com/doom-lang/doom)
```

The badge says that you built your program with Doom. It is not a certificate, and nobody checks it.
