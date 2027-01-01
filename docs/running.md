# Running a program for others

After this page you can keep a server in Doom running: ask whether it is well, read its log, stop it, and put it behind a proxy. Nothing here is in
the program. The operator sets it with options of `doom run` or in the `Deployfile`, and a program can neither see nor change it.

> Doom is an early preview that has not been audited. Do not trust it with data that you cannot afford to lose or
> to show. [What Doom does not do for you](#what-doom-does-not-do-for-you) says what stays your work.

The files of this page are in [`examples/running/`](../examples/running): a `Deployfile`, a unit for systemd, a container, and a
proxy with Caddy or nginx. How to sign and deploy a program is in [Packages](packages.md#deploying-on-a-server).

| In the `Deployfile` | With `doom run app.doomed` | Does |
| --- | --- | --- |
| `[operations]` `private = "9100"` | `--private 9100` | answers the operator at a second address |
| `control = "data/control"` | `--control control` | lets `doom stop` end the server. It needs `private` as well |
| `stop_within = 20` | `--stop-within 20` | seconds that a stop waits, 30 if you say nothing, at most 3600 |
| `slow = 1000` | `--slow 1000` | writes a line for each request and job that takes so many milliseconds |
| `log_format = "json"` | `--log-format json` | one JSON object on each line, and a name for each request |
| `[site]` `proxies = ["127.0.0.1"]` | | whose word counts about the address of a visitor |
| `address_header = "CF-Connecting-IP"` | | the header with that address, if it is not `X-Forwarded-For` |

A `Deployfile` that changes needs a new `doom deploy`, because the deployed file carries the rules.

## Is it well?

`private` opens a second address. A port alone is one that only this computer reaches. The runtime answers there on a thread of
its own, so it answers also when the program is busy or all places for visitors are taken.

| Address | Answer |
| --- | --- |
| `/alive` | 200 as long as the process runs. If this fails, start it again |
| `/ready` | 200 if visitors get answers, or 503 with the part that is not: `starting`, `stopping`, `database`, `changes` or `pages`. If this fails, send visitors elsewhere, and do not start it again |
| `/metrics` | numbers in the text form of Prometheus |

```
doom status 9100            # for a person: requests, errors, jobs, what waits
doom status 9100 --ready    # one line, and exit code 1 if it is not ready
```

`changes` means that one change or job has not ended for a minute, and `pages` that all workers are stuck like this. A long row of requests is no
reason, nor are errors of the program, nor a slow AI model that something [`aside`](ai.md#in-a-server) asks: otherwise a visitor could have your
server taken away. It is a number instead.

Do not give this address to others. If something on another computer has to ask, write `private = "10.0.0.5:9100"` with an address
that only your own network reaches. Whoever asks has to use the address and not a name, because a web page could give its own name
the address of your computer.

## Numbers

| Name | Counts |
| --- | --- |
| `doom_requests_total{route,status}` | answers |
| `doom_request_seconds{route}` | time in steps from 5 ms to 10 s, with the wait for a turn |
| `doom_fuel_total{route}` | instructions of the program |
| `doom_refused_total{status,reason}` | requests that never reached the program |
| `doom_doomed_total{code}` | requests and jobs that were stopped; `doom explain` knows the code |
| `doom_job_runs_total{job,result}`, `doom_job_last_ok{job}`, `doom_job_last_run_seconds{job}` | jobs |
| `doom_mail_waiting`, `doom_mail_total{result}`, `doom_mail_last_ok` | mails that wait, were sent or were given up, and never to whom |
| `doom_waiting{for}`, `doom_changing`, `doom_workers`, `doom_workers_busy` | the row of changes, the row of pages, the row of what runs `aside`, the workers |
| `doom_asking` | how many requests that run `aside` are at work. If the row is full, `doom_refused_total` counts `too many requests aside` |
| `doom_connections`, `doom_sessions`, `doom_memory_bytes`, `doom_memory_limit_bytes`, `doom_up_seconds`, `doom_ready` | the state now |

A route is its pattern, such as `GET /orders/{id}`, never the address that somebody asked for. Nothing a visitor sends becomes a
name or a value here, so there is no personal data and an end to the number of lines: a program with more than 100 routes has
the rest under `other`, and all numbers together are never more than 4,000 lines.

```
# prometheus.yml
scrape_configs:
  - job_name: shop
    static_configs: [{ targets: ["127.0.0.1:9100"] }]
```

A mail server that does not answer never makes `/ready` fail, because the pages still work. It is a number to watch.

Five alarms are enough to begin with: `doom_mail_last_ok` is 0 for an hour, `doom_ready` is 0 or missing, `doom_requests_total{status="500"}` grows,
`doom_waiting{for="changes"}` stays above 20, and `doom_job_last_ok` is 0.

## The log

What a deployed program does goes to the file `log` of the `Deployfile`. `doom run app.deployed --audit` shows it on stderr as well,
which is what a container or systemd reads. A line in JSON has these fields:

| Field | |
| --- | --- |
| `time` | milliseconds since 1970 |
| `level` | `info`, `warn` or `error` |
| `kind` | `log` from `log()` in the program, `audit` for an effect, `server` for the server itself, `doomed` for a stop, `slow` |
| `request` | the name of the request or the run of a job |
| `message`, `module`, `cut` | of `log`; `cut` is how many characters are missing after 8,192 |
| `event` and what belongs to it | of `audit` |
| `code`, `what`, `calls` | of `doomed`; `calls` has the place in the source where it was stopped (`file`, `line`, `function`), and then the calls that led there |
| `route` or `job`, `ms`, `fuel`, `status` | of `slow` |

```
{"calls":[{"file":"shop.doom","function":"order","line":13}],"code":"R003","kind":"doomed","level":"error","message":"division by zero","request":"gnvz9vsr","time":1798676012141,"what":"request"}
```

With JSON, each request gets eight random characters. They stand in every line about it, and on the page if the runtime answers with an
error:

```
500 Internal Server Error
Request gnvz9vsr
```

A visitor can tell you this, and it says nothing else. `grep gnvz9vsr effects.log` finds the reason. A name that a visitor sends in a
header is never taken, because it could hide one request behind another. Secrets are redacted before a line is written, and
whatever is in a text, it stays on its line.

**The file grows until you rotate it.** That belongs to the system. Doom opens the log to append, so `copytruncate` is right, and the server
goes on:

```
# /etc/logrotate.d/shop
/srv/shop/data/effects.log {
    daily
    rotate 30
    compress
    copytruncate
    missingok
    su shop root
}
```

A few lines that are written during the copy can be lost. If that must not happen, stop the server, move the file and start again. On
a full disk the log cannot be written, and then the server stops: nothing happens without a record.

## Stopping and starting

```
doom stop data/control      # stopped, 0 cut off
```

The server answers new requests with 503, finishes those that run, begins no more jobs and ends with code 0. `doom stop` returns when
the port and the database are free. What runs `aside` does not hold up a stop: whoever waits in that row gets 503,
and whoever waits for a model goes on without its answer. After `stop_within` seconds the server ends anyway, says how many requests got no answer, and
ends with code 5. Their changes are undone.

Mail that waits is handed in before the end. What had to wait for another try is tried once more at once, and then given up: the log says so. A
mail server that does not answer in time is cut off too, and `doom stop` says how many mails were not sent.

`control` is a file that the server writes at each start, with a new key that only its user can read. Without it nobody can stop the server
in this way, and the key works only from the same computer. The server does not start if the program could read this file or
reach the private address.

**A signal is not an orderly stop.** `kill`, Ctrl+C and the end of the system stop Doom at once. That is safe for the database: a change is stored as
a whole or not at all, and sessions are kept. But whoever waits for an answer gets none, mail that waits is lost, and a file that the request
wrote stays. The log shows what was going on: requests to other servers, programs and mail are on record before they happen, and a request
whose lines have no `http.request` did not end. Its other lines may be missing.

| Exit code | Meaning | A supervisor should |
| --- | --- | --- |
| 0 | stopped by `doom stop` | nothing |
| 2 | not started: a signature, a rule, a secret, an option | not try again |
| 3 | stopped by an error, for instance the port is taken or the log cannot be written | start it again |
| 5 | stopped, but somebody got no answer | nothing |

A second server on the same port ends with code 3 before `main` runs, and so does one with the same database. For the second, the
server holds the empty file `app.db-server` beside the database; leave it there. A command, such as a report, may use the database at
the same time. The port is opened last, so a server that is refused for its permissions, its settings or its mail never opens it.

### systemd

[`doom.service`](../examples/running/doom.service) is a unit with an orderly stop, exit codes, and limits for the process itself. In short:

```
useradd --system shop
mkdir -p /srv/shop/data /srv/shop/files            # with Deployfile, *.doomkey.pub and shop.deployed in /srv/shop
chown shop /srv/shop/data /srv/shop/files
cp doom.service /etc/systemd/system/shop.service
systemctl daemon-reload
systemctl enable --now shop
```

### A container

[`Containerfile`](../examples/running/Containerfile) needs `doom` for Linux beside it, the program and the rules, and no compiler:

```
docker build -t shop -f Containerfile .
docker run -d --name shop --read-only --cap-drop ALL --security-opt no-new-privileges \
    -v shop-data:/srv/shop/data -v shop-files:/srv/shop/files shop
docker stop -t 30 shop
```

- [`entrypoint.sh`](../examples/running/entrypoint.sh) turns SIGTERM into `doom stop`. The time after `-t` has to be longer than `stop_within`.
- The proxy is in another container, so the program listens on all addresses of its own: `listen = "0.0.0.0"` in `[site]`, and in
  `proxies` the address of the proxy. Give the proxy a fixed one, and do not publish the port of the program.
- Docker asks `doom status 9100 --ready` every ten seconds. Kubernetes can ask `/alive` and `/ready` if `private` is `"0.0.0.0:9100"`.
- Do not scale it: one database belongs to one server.

### Windows

Doom is no Windows service itself: take a service wrapper of your choice, and let it call `doom stop data/control` to end the server.

## Behind a proxy

A server in Doom speaks plain HTTP and listens on this computer only. A proxy adds HTTPS: [Caddy](../examples/running/Caddyfile) gets the
certificate by itself, and [nginx](../examples/running/nginx.conf) takes one that you have.

```
[site]
hosts = ["www.example.com"]
https = true
proxies = ["127.0.0.1"]
```

`https = true` refuses requests that did not come through HTTPS, which the proxy says in `X-Forwarded-Proto`. Anybody can write such a
header, so name your proxies: **with `proxies`, a request from any other address gets 403**, and the address of a visitor is the
last one in `X-Forwarded-For` that is not a proxy of yours. What a visitor writes in front of it does not count.

`requests_per_minute` then counts each visitor and not the proxy. If the header is missing it counts the proxy, and if the address
cannot be read, all of these visitors together. Wrong passwords are counted for each name and not for an address, so a proxy never
changed that.

`proxies` takes addresses and networks such as `10.0.0.0/8`, but not all addresses at once. Behind a service in front of your proxy, such as
Cloudflare, name the networks of both, or let the proxy write the header of the service into one, and name that in `address_header`.

Without `proxies`, a server with `https = true` believes the last address from whoever reaches it. That is right only if nobody but the proxy
can, so `doom deploy` and `doom judge` warn about it.

## Before you go live

- **Backup.** A copy is made each day, to another computer. While the server runs, copying `app.db` alone is not enough, because the
  newest changes are in `app.db-wal`: `doom db backup copy.sqlite` in the folder of the `Deployfile` works while the server goes on.
- **Restore.** You did it once, on another computer, and the program ran with the copy.
- **Limits.** `requests_per_minute`, `fuel` and `body` are set, and the proxy has a limit for the size of a body too.
- **Grants.** The `Deployfile` allows what this program needs and nothing else. `doom review` shows what that is.
- **Mail.** `DOOM_SECRET_MAIL_USER` and `DOOM_SECRET_MAIL_PASSWORD` are set for this server alone, a mail to yourself arrived, and `doom_mail_last_ok`
  is 1.
- **Sessions.** With `sessions` in the `Deployfile` nobody is signed out by a restart. The file belongs to the server: do not copy it with the
  database, and delete it if somebody else has seen it.
- **Keys.** The private keys of the developer and of the server are not on the server. Secrets are in a file that only
  root reads, and you know how to change each of them.
- **Files.** The user of the service can write to its data and to nothing else.
- **Only the proxy reaches the program.** From another computer, neither the port of the program nor the private one answers.
- **Watching.** Something asks `/ready` and tells you. The log is rotated, and the disk has room.
- **Stopping.** `systemctl restart` or `docker stop` ended with `0 cut off` while somebody used the program.
- **Updates.** You know how you hear of a new version of Doom, of the system and of the proxy. After one,
  `doom deploy app.doompack --key server.doomkey --check` says whether the program still passes.
- **An error.** You asked for a page that fails, and found its reason in the log with the name on the page.

## What Doom does not do for you

- It does not speak HTTPS to visitors, and does not hold off a flood that fills your network. That is the work of the proxy or of what
  stands in front of it.
- It makes no backups by itself and does not encrypt the disk.
- It is one process on one computer. While it is restarted, visitors get an error from the proxy.
- It tells you what happened if you ask, and nobody if you do not. Alarms are yours.
- It cannot know whether a rule of your program is right, only that the program keeps to it. See the
  [security model](security.md).
