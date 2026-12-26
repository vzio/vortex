# Validation: what holds

26 December 2026. The branch to try is `design/next`; nothing is
in `main`. What had to be true was written first and hasn't been
changed: [`report/bars.md`](report/bars.md). Ten functions told by
their steps: [`STORIES.md`](STORIES.md).

**In short:** the steps, the life of a field and the life of a
type hold, and all three belong in the Bibliography. The list with
the code beside it holds too, but it isn't quicker than design D
was. The short story, the Skyline and the counts along the lines
of code don't hold.

## 1. Each idea in one line

| Idea | | The one reason |
|---|---|---|
| **The life of a type** | **build** | your whole example comes out of the program, and more |
| **The life of a field** | **build** | "who sets this?" is answered without reading the uses |
| **The steps**, folded | **build** | readers got 83 of 100 points from them, 68 from the name; but 3 pages in 20 still mislead |
| Do they belong in the Bibliography? | **yes** | callers stay one line above them, one key away, also when there are 42 |
| The short story | **drop** | 20 of 30 misled |
| Code beside the list, `u` and `d` | **build** | 12 of 12 answers right, no `u` or `d` surprised in the last round |
| Search over names, comments and code | **build** | it replaced walking; in TypeScript its order must get better |
| Words beside files | **change** | only 17 % of the files say anything: an extra, not a column |
| The minimap | **drop** | none of 24 players asked for it |
| The Skyline | **drop** | the number of branches does it better |
| The lights | **change** | which lines ran: yes. How often: no |

## 2. What came out

### The life of a type

This is your example, made by the program at 58 columns:

```
 TransportConnector  pingora-core/src/connectors/mod.rs:…
 ▸ Has  tls_ctx, connection_pool, offload, bind_t…     8
 ▾ Made in                                             3
   › v1::Connector.new       by new
   › v2::Connector.new       by new
   › TcpHealthCheck.default  by new
 ▾ Kept in                                             3
   › v1::Connector.transport   ← http::Connector ← H…
   › v2::Connector.transport   ← http::Connector ← H…
   › TcpHealthCheck.connector
 ▾ Used                                                8
   › new_stream                by v2::Connector
   › reused_stream             by v1::Connector
   › release_stream            by v1::Connector
   › get_stream                by v1::Connector, Tcp…
   › prefer_h1                 by v2::Connector
   › unexpected_data_connect…  by v1::Connector
   ▾ 2 more: unexpected_data_connection_counter,…
 ▾ Seen to change it                                   3
   › release_stream  admission.release(…)
   › prefer_h1       preferred_http_version.add(…)
   › maybe also      new_stream, reused_stream, get_…
 ▾ Put there, replaced, let go
   › TcpHealthCheck.set_conn…  self.connector = conn…
 ▾ Its end
   › no clean-up of its own  with what keeps it
 ▸ Named elsewhere  v2::Connector.transport, Tran…     2
 ▸ In tests  ProxyApp, ProxyApp.new, connector, c…    31

 pingora-core/src/connectors/mod.rs:279
```

`l` on a keeper goes to its life, and `u` goes to "Kept in", so
one climbs: `v1::Connector`, `http::Connector`, `HttpProxy`,
`Service`.

**What differs from your planner's drawing.** Everything in it is
there. Missing in it were:

- `release_stream` under "used", and the two
  `unexpected_data_connection_…` methods, all used by v1.
- `new_stream`, `reused_stream` and `get_stream` also use the pool
  or the admission, and so may change them.
- `TcpHealthCheck` makes its own in `default`.
- An example program keeps one too. It is counted apart.

| Had to be true | Came out |
|---|---|
| 92 of 100 rows right, two languages | last round: Go 81 of 81, Rust all but 1 of about 268; rounds before were worse, and I fixed the rules after each |
| at most 1 keeper in 20 missed | **just missed:** 2 in 36, both in code left out of this build; now found by name, and marked so |
| never "never changed" | 20 types with something shared inside: none claimed it. Two said nothing at all; they now say "none seen: what it holds may still change" |
| no clone among the births | none |
| from type to type | half of the way, see below |
| nothing lost | Members are "Has", callers "Made in" and "Used by", references the rest |
| which types matter | about 20 of the first 30 by "who keeps whom" are ones I'd name; not built into the Index |

**The end of a thing** is shown when its own clean-up is written,
or when a call uses it up. Otherwise: "with what keeps it". Go gets
no such line, but `delete(…)` and `= nil` stand under "Put there,
replaced, let go". rust-analyzer can also tell which values end
silently at the end of a block; I haven't used that.

**One real question, on frp, which I didn't know:** a client logs
in again with its old id; what becomes of the old connection? I
went `Control`, `controlEntry`, `ControlManager`, from life to
life, then into the steps of `Add`. The last piece needed the
search. So types lead to the right function, and the steps answer.

Four new players got questions about types. The answers that were
graded were right, but they took 80 to 121 keys, and three of the
four were only partly sure. One missed a keeper that the page left
out then; it's shown now.

**Not followed:** a value given to a general function, such as
`background_service(balancer)`, has no keeper on the screen.

### The life of a field

```
 ParsingErrorCount  internal/model/feed.go:37
 ▾ Set  2
   › ResetErrorCounter  = 0
   › Merge  = 0
 ▾ Changed  1
   › WithTranslatedError…  f.ParsingErrorCount++
 ▾ Called on it, or handed out (may change it)  1
   › GetFeeds  &feed.ParsingErrorCount,  in for rows.N…
 ▾ Decides  4                                 2 in tests
 ▾ Read  4
 ▾ Its outside name, in text  9
   › WithErrorLimit  b.conditions = append(…  if limit…
   › ResetFeedErrors  _, err := s.db.Exec(`UPDATE feed…
```

(miniflux; some rows left out here.) The last group is new. The
limit that stops a failing feed stands only in SQL text, and no
language server knows it. The field's tag gives the name to look
for.

| Had to be true | Came out |
|---|---|
| 92 of 100 in the right group | about 99 |
| "set" hidden at most 1 in 100 | 1 in about 2,300 |
| better than a list for a quarter of the fields | from about 5 places on: 26 % of them |
| 7 of 10 values followed to where they're saved | 9 of 9 in Go; the tenth, a setting, is never saved |
| quicker than today in 2 of 3 questions | **not measured fairly** |

On the values: I pressed my way through one. For the others the
page names the next step, and I checked in the source that it does
save the value. "Copied into …", with a key that goes on, is enough.

On the last row: a plain text search gave 27 unsorted lines for
this field. I didn't count keys against today's Codex.

### The steps, and their place

```
 SetPrivate  pkg/backend/repo.go:759  50 lines
 ▸ Called at 1 place: privateCommand         +5 in tests
 What it does
   name = utils.SanitizeRepo(name)
 ▸ rp = d.repoPath(name)
 ▸ d.db.TransactionContext(ctx, …)
   › → later: changed = m.Private != private  +15
 ▸ wrapRepoError(…) · if err != nil → return err
 ▸ if !changed → return nil
 ▸ repo = d.Repository(…) · if err != nil → return err
 ▸ wh = NewRepositoryEvent(…) · if err != nil → return …
   → return webhook.SendEvent(ctx, wh)
```

"What it does" is the better word than "Steps". `l` unfolds a row
in place, a call too; `d` goes to the page of what is called.

**The short story is dead.** 10 of 30 were true, 2 of the 10 ugly
ones. After one change of the rules, 5 of 13 new ones still misled.
What survives chooses nothing: each step has its row, and a closed
row says some of what is in it and counts the rest.

| | Points of 100 |
|---|---|
| name and signature | 68 |
| short story | 82 |
| **steps, folded** | **83** |
| the code (first thirty functions) | 98 |

**They aren't as true as I wanted.** Pages without anything that
misleads, new functions each time: 6 of 13, 13 of 20, 15 of 20, 14
of 20, 17 of 20. My bar was 9 of 10. In the last round 9 of 590
rows were wrong. Names born in a function are explained in 91 %
of cases by my count, about 95 % by hand, for hardly any more rows.

| In the Bibliography | Came out |
|---|---|
| callers at most one key more than today | one: `u` |
| forty callers | 42 read well at 80x24, each with its condition |
| 9 of 10 rows uncut | 87 % at 120 columns, 89 % at 80: just missed |
| players know what `l` will do, 9 of 10 | 27 of 30 |
| `h` goes back everywhere | at once if you only looked; else it first folds what you're in. `Esc` always goes back |

### The Index

| Had to be true | Came out |
|---|---|
| 12 of 12 right | 11, then **12 of 12** with new players |
| six normal questions in 61 keys | **missed: 78**; at 80 I'd have dropped it |
| three hard ones in 75 keys | **missed: 88** (D 98, B 64) |
| found among the first five | 78 %, wanted 80; TypeScript is the weak one |
| `u` and `d` used by half | 7 of 12; 10 presses, no surprise |
| words: none wrong in 100 | 1 wrong, 7 useless; rules fixed after |
| half of the files have words | **missed: 17 %** |
| the search costs nothing | 28 to 121 ms a key on 2,895 files in a slow build; 12 MB measured |
| players see the marked line | **not asked**, so I don't know |

Half of all keys are letters typed into the search. Without them
it is about 40. So it isn't slow to walk; one types instead. I'd
still build it: the wrong answers are gone.

**200 columns:** the code beside the list takes the space, and
that is enough. I wouldn't put a third column there.

### The Skyline and the lights

Three readers' choices of "where the logic is": the Skyline agreed
in 67 %, the plain number of branches in 87 %. It's decoration.
If you want a number beside names, take the branches. I didn't take
the screen "with and without" at 80, since it's dropped.

The lights work in C too, with gdb: 151 lines watched, about 2 s,
three times of three, and each line that didn't run is marked `·`
without colour. The counts aren't of this path alone, and asking
for exact ones takes 10 s. So: "ran" and "didn't run", no numbers.
It isn't in `design/next`.

### All together

**In ten seconds** three new readers said right what miniflux,
bottom and umami are, and where to begin. All three stumbled over
"imports 293/507" and over the numbers before the names.

**Three real tasks:**

1. *miniflux: when does a failing feed stop being polled?* I had
   to leave: the limit was in SQL text. Now it's on the page.
2. *bottom: how long is old data kept?* Answered without leaving.
3. *umami: are bots thrown away, and where is a view saved?* The
   first half at once. For the second the steps ended at functions
   inside an object. Now they go on to `insert('website_event')`.

Never "to read code". But the repairs came out of the tasks, so
the next repository will have a hole of its own.

**The keys:**

| Key | Now | Today |
|---|---|---|
| `j k gg ge 0-9` | move | the same |
| `l` | into it; `▸` unfolds here | into it |
| `h` | back | the same |
| `Esc` | back, out at the top | the same |
| `Enter` | in the editor, at the line | the same |
| `u` | who calls it, who keeps it | — |
| `d` | what it does, what it calls | — |
| `s` | search | `s`, `/` |
| `z` | unfold all, fold all | — |
| `Tab` | next section | the same |
| `C-d C-u` | the code beside | the list |
| `C-f C-b` | a page of the list | PageDown, PageUp |
| `ga` `V` `?` `a` | back, out, help, Archive | the same |
| `f b F U C O I` | the Folio | the same |
| `e` | the Atlas | the same |
| `m`, `Space e`, `Space l` | gone | minimap, layout |
| `H J K L + - t c` | gone with the Atlas | the Atlas |

That's 29 keys, against 39 today, but only once the Atlas is gone.
With it, it is 38.

## 3. Where you should be careful

- **A page that's a little wrong looks like one that's right.**
  Take five functions of your own that you know by heart and read
  only the steps. Two that surprise you: wait with step 5.
- **All players were language models.** They don't get tired and
  don't mind long rows. If you find yourself skipping rows, that's
  the thing that my numbers can't show.
- **The first half minute in Rust.** The page is there at once,
  by name, and says so. The server's answer came later, for
  pingora after more than 20 s. If you often read before it's
  there, "by its name" must be more visible.
- **"Seen to change it" isn't "all that changes it".** You'd notice
  when a bug sits in a place that the page doesn't name.
- **I wrote the rules and judged most rows of the lives myself.**
  Only the stories, the steps and the players had other judges.

## 4. What becomes of today's Codex

| Today | Afterwards |
|---|---|
| Members, Callers, Callees, References | one page each for a function, a field, a type |
| Minimap: who imports whom | "used by" and "uses", beside a file or folder |
| Minimap: where am I | the path on the left, and the line at the bottom |
| Cards | the code itself |
| **Atlas** | goes, last. Two players opened it by themselves; both were confused |
| Folio, with its first diagram | stays; I sent a function there and it was drawn |
| Archive | stays, untouched |

## 5. The way to `main`

One PR each. Codex stays whole after every one.

1. **The code beside the list**, with `C-d C-u`; minimap and cards
   go. **This is the first you'd feel at work.**
2. **`s` over names, comments and code**, exact names first.
3. **`u` and `d`**, opened at the call, with its condition.
4. **The life of a field**, with its outside name in text.
5. **What it does.** In its tests: every `if`, `for` and `return`
   of the source must have become a row. In 41,428 functions 5
   failed that.
6. **The life of a type**, on top of 4.
7. **The Atlas goes**, if you haven't opened it by then.

The words come along with 1 where they exist. The lights would be a
round of their own.

`design/next` is a rough version. I wouldn't merge it: each PR
should be written anew from it, with tests, docs and `:practice`.

## 6. Try it, five minutes

    git fetch origin && git switch design/next
    cargo run --release -- -C ~/a/repo

Then `:codex`, and:

1. Look for ten seconds. What is it, where does it start?
2. `s`, a type you know, `Enter`. Is "Kept in" whole? Press `l` on
   a keeper, and once more.
3. `s`, a field that once gave you a bug. Is the place there?
4. `s`, a long function. Read "What it does", unfold with `l`, then
   look at the code. Were you misled?
5. `u` on it, `j` through its callers, `h` back.

No formatter, clippy or tests were run on this branch. Known: a
short name finds too much (`bot` also finds "bottom"), and "maybe
also" rows are long.
