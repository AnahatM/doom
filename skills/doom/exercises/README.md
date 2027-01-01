# Five exercises

Small programs of five kinds, to learn Doom or to see how well an agent or a guide does. Use only `doom guide --short`, the messages of
`doom check` and `doom explain`, and count how often you had to check before it was right.

Write each program as `main.doom` in a folder with the name of the exercise. Then

```
python3 check.py FOLDER          # a folder with some or all of files, page, accounts, api, contracts
python3 check.py solutions       # the solutions that are here
```

compiles it, runs the tests of the exercise against its public functions, and says what is wrong. The tests also attack.

## files

A command that counts requests. `main` calls `pub fn report(name: Str)` with the input `name`. It reads `data/{name}.log`, where each line is
`ADDRESS METHOD PATH STATUS` with one space between, such as `10.0.0.1 GET /tea 200`, and writes `out/{name}.txt`:

```
3 requests, 1 skipped
200 2
404 1
```

The first line counts lines of this form and all other lines that are not empty. Then each status follows with its number, in order.

## page

A page where people say that they come to a party, on port 18090. `GET /` is `pub fn home(req: Request) -> Html` and shows a form with the
fields `name` and `guests`, every name that is on the list, and the text `N of 20 places taken`. `POST /` is `pub fn join(req: Request) ->
Answer`. A name has 1 to 40 characters and comes with 1 to 5 people, and no more than 20 people fit in. What is wrong is not stored, and never
stops the program. `pub fn main()` makes the table.

## accounts

Expenses behind a log-in, on port 18090. People join at `/join`. `GET /` is `pub fn home(req: Request, user: Str) -> Html`. It shows the
expenses of this person, the text `Total: 12.50`, and for each expense a form that posts to `/remove/{id}`. `POST /` is `pub fn add(req:
Request, user: Str) -> Answer` with the fields `label` and `amount`, such as `12.50`; what is no amount above 0 is not stored. `POST
/remove/{id}` is `pub fn remove(req: Request, user: Str) -> Answer`. `pub fn main()` makes the tables.

## api

A forecast from `https://api.example.com/v1/forecast/{city}`, which needs the header `X-Api-Key` with the secret `FORECAST_KEY`. The answer
is `{"city": "Oslo", "days": [{"date": "2030-01-01", "high": 3.5, "wind": 12}]}`, and other fields may come. `main` asks for the input
`city` and prints what `pub fn summary(body: Str) -> Str` makes of the answer: `Oslo: warmest on 2030-01-01 with 3.5 degrees`, with one
digit after the point. If the server is down, the answer is something else, or there is no day, it is `no forecast`.

## contracts

A module for the seats of a theatre, without any `needs`. `pub fn book(taken: Int, wanted: Int, all: Int) -> Int` gives how many seats are
taken afterwards. Only 1 to 10 seats can be booked at once, and never more than are free. `pub fn free(taken: Int, all: Int) -> Int` gives
the free ones. `pub fn ask(taken: Int, text: Str, all: Int) -> Int` books as many seats as a visitor typed if that is possible, and gives
`taken` if not. `taken` is never below 0 or above `all`, and a theatre has at most 100000 seats. Say all of that with `requires` and
`ensures`, so that `doom prove` proves everything, except what only depends on who calls from outside. `main` prints `ask(0, input("seats"), 50)`.
