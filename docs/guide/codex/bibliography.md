# The Bibliography

The Bibliography is what a file or a symbol uses and is used by, as sections of numbered entries in
the list of the [Index](the-index.md). Every entry is one `ret` away from being the item you look at.
In [most languages](#languages), the sections of a type and of a field tell its
[life](#the-life-of-a-type): where one is made, what keeps it and what changes it. In
[most languages](#languages-with-steps), the page of a function tells [what it
does](#what-a-function-does), and who calls it and when.

With the cursor on `write`, the only function of `plain.rs`, the list has these sections, and the
function is beside it:

```text
src/render/plain.rs
 greeter         Symbols  1                    3  /// Writes `text` on a line of its own, between `
  src/           write                5 loc 1       codes`.
   render/                                     4  pub fn write(text: &str, codes: (&str, &str)) {
    plain.rs     Imported by  2                5      let mut out = std::io::stdout().lock();
                 session.rs        .../src/ 1  6      let _ = writeln!(out, "{}{text}{}", codes.0,
                 mod.rs     .../src/render/ 2           codes.1);
                                               7  }
                 Dependencies  1
                 core                1 site 1

write  src/render/plain.rs > write  5 loc  fn(text: &str, codes: (&str, &str))
 NOR  codex greeter                                                                     index, file
```

## Sections

| Item | Its sections, in order |
| --- | --- |
| Code file | Symbols, Imports, Imported by, Dependencies, Changes with |
| Other file, such as Markdown or JSON | Changes with |
| Type | [Its life](#the-life-of-a-type), Implementations (of an interface), Definition, Type definition |
| Field, or variable or constant of a module | [Its life](#the-life-of-a-field), Definition, Type definition |
| Function or method, in a language [with steps](#languages-with-steps) | [Callers](#its-callers), [What it does](#its-steps), Implementations (of a method of an interface), Definition, Type definition, References |
| Function or method, in another language | Callers, Callees, Implementations (of a method of an interface), Definition, Type definition, References |
| Type, in a language [without lives](#languages) | Members, Callers, Callees, Implementations (of an interface), Definition, Type definition, References |
| Field or constant, in a language without lives | Definition, Type definition, References |
| Package outside the repository | Imported by, Used, Available |
| Module of a package | Available |
| Type of a package | Members |

A trait counts as an interface. Folders have no sections: they show their folders and files. When a
[Folio document](folio-documents.md) mentions the item, a section `Folios` lists it. A heading has the
number of its entries, such as `Imports  3`. `tab` goes to the next section, and [`u` and
`d`](the-index.md#going-in-and-back) go from an item to one of its sections.

| Section | What it lists |
| --- | --- |
| Symbols, Members | The types and functions of the file; the methods and fields of the type |
| Imports, Imported by | Files of the repository |
| Dependencies | [Packages outside the repository](#dependencies) that the file imports, with the number of places in the file |
| Changes with | [Files that change in the same commits](#files-that-change-together) |
| Callers | The functions that call it, and in a function [with steps](#its-callers) when each does |
| Callees | The functions that it calls |
| What it does | [Its steps](#its-steps), in the order of the code |
| Implementations | What implements the interface or the method |
| Definition, Type definition | Where it is defined, only when that is elsewhere, as with a type alias |
| References | The functions, types or files that refer to it |
| Used, Available | [The parts of a package](#dependencies) that the repository uses, and all that it offers |

Entries are ordered by weight, as in the rest of the Index, except for Dependencies, Used and the
files that import a package (most places first), Available (modules, then types, then the rest, each
by name), Changes with (most shared commits first) and References (the files with the most references
first, and by line within a file).

Imports and Imported by mark an entry `(cycle dependency)` when that file and this one import each
other, directly or through others.

An entry of References is the innermost function or type around the reference, listed once:
`line 42`, or `3 times, from line 42`. The heading counts the references, and says `loading...`
while more arrive.

## What a function does

In a [language with steps](#languages-with-steps), the page of a function or a method says who calls
it, and then what it does, step by step, in the order of the code. A step is quoted from the code
and never put into other words: what the function calls, what it changes, where it decides and where
it leaves. With the cursor on `main`:

```text
src/main.rs > main
 Callers  none found                                         1  //! Reads who to greet and greets them.
                                                             2
 What it does                                                3  mod args;
▸ let args = args::parse()                               1   4  mod render;
▸ let mut session = session::Session::new(args.name)     2   5  mod session;
▸ for _ in 0..args.times → session.greet()               3   6
▹ #[cfg(feature = "loud")] → session.greet()             4   7  fn main() {
                                                             8▌     let args = args::parse();
 References  none found                                      9      let mut session = session::Session:
                                                                      :new(args.name);
                                                            10      for _ in 0..args.times {
                                                            11          session.greet();
                                                            12      }
                                                            13      #[cfg(feature = "loud" 2 more: C-d
src/main.rs:8
 NOR  codex greeter                                                                    index, function
```

Beside the list is the code, at the line of the row. Without a language server, a line over the rows
says `by name only: ` and why.

### Its callers

The callers are one closed row on top, such as
`▸ Called at 2 places  +22 in tests  by pool_stream, pool_unwatched`. `l` on it, or `u` on a row
that calls nothing of the repository, lists them under the heading `Called at 2 places`. While the
server is still loading, the row says `so far`. Calls found only [by name](#calls-by-name) stay a
row of their own under it, and a function without callers says `Callers  none found`.

A caller says when it calls, with the nearest condition first, such as
`if peer.is_ready(), for peer in pool.peers()`. Beside the list is the code at the call.

| A caller says | The call runs |
| --- | --- |
| `if peer.is_ready(), for peer in pool.peers()` | When these hold, the nearest first |
| `unless limit == 0` | Unless this holds, when something before the call would have left the function |
| `unless left at line 13` | Unless something before the call has left, as it may at that line |
| `maybe` | Only under a further condition, such as on the right side of `&&` |
| `later: …` | In a function that is handed on: when it runs is not known. `later: go` and `later: defer` are of those statements |
| Where the caller lives | Always: nothing decides it |
| `2 ways: if async; …` | From two places of the same caller, each under other conditions. The first is said, and the code beside marks both |

### Its steps

A row that begins with a sign can be opened.

| Sign | Meaning |
| --- | --- |
| `▸` | Closed: there is more in it |
| `▾` | Open: its steps are the rows under it, further in |
| `▹` | Closed, and what it leads to is known by name only: there is no server, or it says nothing of the call |
| `→` | What a closed row leads to, or the value that a function or a branch is worth. Calls into the repository come first, then ways out and what can fail, then changes, then the rest |
| `+7` | Seven more steps are in the row than it names |
| `maybe`, `later:` | As for [a caller](#its-callers) |
| `can fail` | Something in the row can end the function by failing: `?` in Rust, `try` in Swift and Zig |
| `…` | Text is left out |

Every `if`, `for`, `while`, `match`, `return`, `break`, assignment and call of the source has a row
or is counted in one. Words that no step stands for, as in code that a macro takes apart, are said,
such as ``not read: `if` in line 12``. When nearly all of a function is in one closed row, such as a
loop, the page begins with that row open.

`l` opens a row in place. A branch or a loop shows its steps. A row that calls something of the
repository shows the steps of what is called, and a row with several calls lists them, each to be
opened. Where several functions of the repository may be meant by name, they are listed with
`by name: ` and each one's file and line. Here `message` has been opened in `greet`:

```text
src/session.rs > Session > greet
▸ Called at 1 place  by main                                16
 +1 by name, unconfirmed                                 1  17      /// Writes one greeting and counts
                                                                      it.
 What it does                                               18      pub fn greet(&mut self) {
  self.greeted += 1                                      1  19          self.greeted += 1;
▾ let text = message(&self.name, self.greeted)           2  20▌         let text = message(&self.name,
  ▸ match count  2 cases → maybe format!  +1             3    ▌           self.greeted);
▸ plain::write(&text, style(Style::Plain))               4  21          plain::write(&text, style(Style
                                                                          ::Plain));
 References  1                                              22      }
 main                           .../src/main.rs, line 11 1  23  }
                                                            24
                                                            25  /// The words of the greeting number `
                                                                  count`.
                                                            26  fn message(name: &str, count: usize) ->
                                                                   String {                6 more: C-d
src/session.rs:20
 NOR  codex greeter                                                                    index, function
```

A server is asked only for the page that is open: who calls the function, and where each of its
calls leads. Opening a call asks for that call.

### Keys on the page of a function

| Key | What it does |
| --- | --- |
| `l` | Opens the row in place. On the closed row of the callers, lists them |
| `h` | Folds the row that the cursor is on or in. When nothing is open, goes back |
| `z` | Opens every branch and loop on the page, but no further call; pressed again, folds everything |
| `d` | Goes to the page of what the row calls |
| `u` | Shows who calls what the row calls. On a row that calls nothing of the repository, lists the callers of this function |
| `ret` | Opens the editor at the line of a step |
| `esc` | Goes back, whatever is open |
| `f`, `b`, `a`, `space E`, `space L` | Act on what the row calls, else on the function of the page |

What is open stays open when you come back to the page.

### Languages with steps

A function has steps in Rust, Go, TypeScript, TSX, JavaScript, JSX, Python, Java, Kotlin, C#, C,
C++, Zig, Swift and PHP: the languages with a [steps query](../../reference/queries/steps.md). The
page has the sections Callers and Callees instead in another language, such as Ruby, where a call
without arguments looks like a variable, or Lua. So does a function that the grammar cannot read,
such as one with a syntax error or with macros that take C apart.

## The life of a type

The page of a type tells what becomes of its values: what one holds, where one is made, who keeps
it, who uses it, what changes it and how it ends. With the cursor on `Session`, `l` shows it:

```text
src/session.rs > Session
 greeter         Has  2                                        1  //! One run of the program.
  src/           name     String                           1   2
   session.rs    greeted  usize                            2   3  use crate::render::{plain, style,
    Session                                                         Style};
                 Made in  1                                    4
                 main  by new                                  5  /// Who is greeted, and how often
                                                                    it has happened.
                 Used  2                                       6  pub struct Session {
                 new    makes one                          1   7▌     name: String,
                 greet  by main                            2   8      greeted: usize,
                                                               9  }
                 Seen to change it  1                         10
                 greet  changes greeted                       11  impl Session {
                                                              12      /// A session that has greeted
                 ▸ +1 by name  unknown to rust-analyzer                  nobody yet.

src/session.rs:7  name: String
 NOR  codex greeter                                                                     index, type
```

Each row names something and says what that does with the type. Beside the list is the place that
says so, and the line above the statusline has the file, the line and all that the row says.

A part is there when there is something to tell of it. The parts come in this order:

| Part | What it lists |
| --- | --- |
| Has | Its fields, with their types |
| Made in | The places where a new one is made |
| Kept in | The fields and variables that hold one |
| Used | The functions that take one, and its own functions that are called from outside of it |
| Its other functions | Its own functions that nothing else is seen to call: `by itself`, `by tests, no other call seen` or `no call seen` |
| Seen to change it | The functions that are seen to set or change one of its fields, or to call something on one |
| Put there, replaced, let go | The places that set or change what keeps it |
| Its end | What the language runs when one goes, and the methods that use one up. Only where this is known |
| Named elsewhere | What else names it, such as a function that gives one back, or a type that is one of it |
| In tests | What names it in tests |

### Where one is made

A function that only makes one and gives it back is not the place where it is made: its caller is.
The row names the caller, and says `by new` with the name of the function that it calls. A function
that no call is seen of is listed itself, with `no call of it seen`. A copy or a clone of one is not
a new one.

### Who keeps it

A row of Kept in is a field or a variable whose type holds one, directly or through a wrapper, such
as an option, a shared pointer, a list, a map or a pointer. A variable of a module keeps it
`as long as the program`. In a Go repository that manages certificates, the page of `Cache` says:

```text
                 Kept in  2
                 defaultCache      *Cache, as long as the~ 1
                 Config.certCache  *Cache  ← ACMEIssuer, ~ 2
```

| A row says | What it means |
| --- | --- |
| `← A ← B` | What keeps the keeper, and what keeps that, up to four steps. Several keepers at one step are listed together |
| `← A, a ring` | The chain comes back to `A` and ends there. `← itself`: the type keeps its own kind |
| `as X, if it is one` | The field is of the interface or base type `X`, which this type implements or extends. It may hold one |
| `handed to NAME` | A new one goes to a function that takes anything, such as one that serves what it is given. Who keeps it then is not known |

`l` on a keeper goes to the life of the type that holds the field, or of the variable. `u` goes
there straight to its Kept in, so you climb from a type to what keeps it, and on from there. `d`
goes to its Has.

### Who uses and changes it

Used has two kinds of rows. `handed to NAME` is a function that takes one, with the type as it is
written there. A method of the type says who calls it, as `by Config, main`, or `makes one`. Calls
on an interface or a base type, which may or may not reach this type, are counted apart, as in
`maybe 2 calls through Writer`.

A row of Seen to change it says which fields a function sets or changes, or what it calls on them.
What only may change a field, because it calls something on it or hands it on, is gathered in the
row `maybe also`. The list never claims to be complete. When nothing is seen, the row is
`none seen`, and says `what it holds may still change`.

A function that makes a new one, and one that fills it, such as a constructor, are not listed there.

### Closed rows

A part that is long, or that matters less, is one row that begins with `▸` and names some of what is
in it:

- In tests and Named elsewhere;
- Has, and Its other functions, with more than four entries;
- any part with more than 24 entries;
- the places [found by name](#places-found-by-name).

`l` or `ret` on the row opens the part, and `h` closes it. A page with fewer than five rows in all
closes none but the places found by name, and has no headings: each row says itself what it does,
such as `makes one` or `keeps one`.

## The life of a field

The page of a field, or of a variable or constant of a module, tells what is done with its value.
`l` on a row of Has goes there:

```text
src/session.rs > Session > greeted
 greeter         Session.new  sets it: Self { name, greet~     1  //! One run of the program.
  src/                                                         2
   session.rs    Session.greet  changes it: self.greeted ~     3  use crate::render::{plain, style,
    Session      Session.greet  reads it: let text = mess~          Style};
    greeted                                                    4
```

| Part | The places that |
| --- | --- |
| Set | Give it a value. `where it is declared` shows the value of its declaration |
| Changed | Make another value of the one that it has, or set a part of it |
| Called on it, or handed out | Call something on it, or hand on its place, which may change it |
| Decides | Read it to decide what happens, as a condition does |
| Read | Read it in any other way |
| Its outside name, in text | Write the name that it has outside of the code, such as a column name in SQL, taken from its tag or attribute. These are found by the name only |
| In tests | Name it in tests |

Each row has the line of code. A row that says `copied into Type.field` leads on: `l` goes to the
life of that field. With fewer than five places there are no headings, as on the page of a type.

## Places found by name

The life of a type or a field is told from the places that the language server reports. Some places
write the name and are not among them, and the server does not say what they mean: code that is not
part of the build, for one. They are gathered in a row such as `+2 by name`, with
`unknown to rust-analyzer`, which `l` opens:

```text
                 With this name, unknown to rust-analyzer  1
                 greet  by name only: session.greet();
```

A row of another part that says `by name only` is such a place whose text shows what it does, such
as the declaration of a field. When several things have the name, no places are listed by name.

Without a language server the whole page is found by names, and a line over it says
`by name only: ` and why, such as `no language server`. Where several things have the name, only the
places near the declaration count. A name that is written in more than 150 files is not looked for
in all of them: the line says `by name only, and a common one`, and the page has the places in the
file of the declaration.

Over the rows, the page says how far it is. As long as more may come, no row says that something
was not seen:

| Text | Meaning |
| --- | --- |
| `loading...` | Nothing is told yet |
| `asking rust-analyzer, 12 of 40` | Questions are still being answered. Rows are added and can change |
| `rust-analyzer still loads: more may come` | The server has not read the workspace yet |
| `rust-analyzer left 2 questions unanswered` | A request failed, and something may be missing |
| `no place seen that names it` | Nothing was found |
| `couldn't be told` | The page could not be made |

### Languages

Lives are told in Rust, Go, TypeScript, TSX, JavaScript, JSX, C#, Python, Java, Kotlin, C, C++, Zig
and Swift: the languages with a [lives query](../../reference/queries/lives.md). In another
language, such as PHP or Ruby, a type has Members, Callers, Callees, Implementations, Definition,
Type definition and References, and a field has the last three. So does a type whose declaration the
grammar cannot read.

## Calls by name

A language server does not say which calls it could not resolve: code behind a feature that is off, a
call on a value whose type it does not work out, a file it has not been told about. On the page of a
function, Codex therefore compares the server's callers with the places of the repository where
something of the function's name is called, which the syntax trees show. It asks the server about
each place that the answer does not account for:

- a place that leads to the function is one more caller;
- a place that leads elsewhere is the call of something else, and is left out;
- a place about which the server says nothing is shown as what it is: a name.

So there are two kinds of entry, and only one is confirmed:

| Where | What it means |
| --- | --- |
| Among the callers | The language server says that this calls the function |
| Under `+1 by name, unconfirmed` | Something of this name is called here. It may be this function, or another of the same name |

The second kind is one row under the callers until you open it:

```text
src/session.rs > Session > greet
▸ Called at 1 place  by main                                Something called greet is called here too.
 +1 by name, unconfirmed                                 1  rust-analyzer doesn't say what it is: it
                                                            may be this one, or another with the same
 What it does                                               name.
  self.greeted += 1                                      1
▸ let text = message(&self.name, self.greeted)           2  src/main.rs:14
▸ plain::write(&text, style(Style::Plain))               3

 References  1
 main                           .../src/main.rs, line 11 1

 NOR  codex greeter                                                                    index, function
```

`l` or `ret` on the row lists the entries under it, and beside the list each is shown at its call:

```text
src/session.rs > Session > greet
▸ Called at 1 place  by main                                 7  fn main() {
                                                             8      let args = args::parse();
 +1 by name, unconfirmed  1                                  9      let mut session = session::Session:
 main                           .../src/main.rs, line 14 1            :new(args.name);
                                                            10      for _ in 0..args.times {
 What it does                                               11          session.greet();
  self.greeted += 1                                      1  12      }
▸ let text = message(&self.name, self.greeted)           2  13      #[cfg(feature = "loud")]
▸ plain::write(&text, style(Style::Plain))               3  14▌     session.greet();
                                                            15  }
 References  1
 main                           .../src/main.rs, line 11 1

main  src/main.rs > main  9 loc  2 callees  fn()
 NOR  codex greeter                                                                    index, function
```

While the server is loading, the row says `not checked yet`. Without a language server, nothing is
confirmed, and the places are listed at once under `By name`. They are left out where the server
tells of the function's references, which are the same places.

A function whose callers have no entry says `Callers  none found`, or `none confirmed` when there
are calls that may be of this function:

- `none confirmed`: there are places by name.
- `none confirmed (2 call a namesake)`: the server says that the calls with this name are of another
  function so named, such as the method of a base class or a trait that this one overrides.
- `none confirmed (a common name)`: more than 40 places have the name.

What can still be missing:

- A call that is not written with the function's name, such as one through a variable that holds the
  function. A file that gives the function another name with `as`, as in
  `use l4::connect as l4_connect`, is searched for that name too; one that renames it in another way
  is not.
- When more than 40 places are left unaccounted for, the name is too common to say anything about this
  function, and none of them is shown.
- Files larger than 2 MiB, and files of a language whose [tags
  query](../../reference/queries/tags.md) does not mark calls, are not searched.
- The comparison is made on the page of a function. A type in a language [without
  lives](#languages) has the server's callers alone.

## Going to an entry

| Entry | What `ret` does |
| --- | --- |
| An import, caller, callee, implementation or definition, a file that changes with this one, or an entry found by name | Goes to it in Codex, among its neighbours |
| A step of [a function](#what-a-function-does) | Opens the editor at its line |
| A reference | Opens the editor at the first reference in that entry |
| A dependency | Goes into the package, as `l` does |
| A used part of a package | Shows its documentation in a popup |
| An entry of Available, or a member of a type of a package | Opens its source in the editor |
| A document in `Folios` | Opens it at its first mention of the item |
| A symbol of this file, or a member of this type | Opens the editor at its line |
| A row of a [life](#the-life-of-a-type) | Opens the editor at the place that the row is about. On a closed row, opens the part |

On a row of a life, `l` goes to what the row names, and `u` and `d` go on from there as they [do in
the list](the-index.md#going-in-and-back).

`h` goes back to where you were, unless there is something
[to fold](#keys-on-the-page-of-a-function), and `ga` to the last place in Codex.

The code beside the list shows a caller, a reference or an importer at the call, the reference or the
import, so most entries need no `ret` to be read.

## Dependencies

A package is code outside the repository that a file imports, named after the folder that holds its
`Cargo.toml`, `package.json` or other root file. Packages installed in a folder of the repository
that git ignores or that is hidden, such as `node_modules` or `.venv`, count as outside. Go into one
to see:

- **Imported by**: the files of the repository that import it;
- **Used**: the parts of it that the repository uses, with the number of places;
- **Available**: what it offers from outside: modules, types, functions, macros and constants.

An entry of Available says after its name what it is, such as `macro_rules! join`, or the first line
of its documentation. One that the repository uses says `used`.

`ret` on a used part asks the language server for its documentation. No network is used.
`:codex-browse PACKAGE` opens a package directly, with the cursor in Available. The name may leave
out the version, or be the one that an import has: `golang-lru/v2` and
`github.com/hashicorp/golang-lru/v2` both find `golang-lru/v2@v2.0.7`. If Codex does not
know it yet, you see the dependencies of the current file until an answer names the package.

While Codex looks for the package, the first line says `looking for PACKAGE`.

### What a package offers

`l` on an entry of Available goes into the package: a module lists its own contents under Available,
and a type its public methods and fields under Members. Beside the list is what Codex knows of the entry,
such as its signature and the first line of its documentation. `ret` opens the source at the definition. An entry whose place Codex does not
find stays listed, and `ret` says so.

An entry marked `used` is used by the repository, or holds something that is. The standard library of
a language is a package like any other.

The list is asked for when the section is on the screen, one level at a time, and kept until you
quit. The names arrive first, then what they say. It has no part in the weights and the numbers of
the other sections, the Atlas and the search leave out what is only offered, and a
[Folio](folios.md) does not take it.

## Files that change together

Changes with lists the files that were committed together with this one: `.../src/, 7 of 12 commits`
means that 7 of the 12 commits that changed this file also changed the other.

- The newest 5000 commits reachable from HEAD count, without merges. The setting `history-commits`
  changes the number, and `0` turns the section off.
- Commits that change more than 100 files do not count.
- A file is listed when it shares at least 3 commits with this one, and at least 30% of this one's.
  So a file can list another that does not list it back.
- A renamed file starts a new history.

The history is read in the background when the Index opens, with its progress in the
section, and again when HEAD has moved.

## Empty sections

A section without entries is left out, except when it has something to say: why it has nothing yet,
or nothing at all. `Callers`, `Imported by` and `References` also say when there is none. A [life
of a type or a field](#places-found-by-name) says how far it is in one line over its rows.

| Text | Meaning |
| --- | --- |
| `none` | The language server answered, and there is nothing |
| `none found`, `none confirmed` | No call is known. With `none confirmed`, there are [calls by name](#calls-by-name) |
| `3 not resolved` | The server did not say where 3 of the file's imports lead |
| `loading...` | The answer has not come yet |
| `no functions in it` | A type without methods has no calls to ask for |
| `starting NAME...` | The language server is starting |
| `no rust server running`, `open a .rs file, or`, `see vx --health rust` | No language server for the language runs. The second line is left out when opening a file would not help |
| `no rust server configured` | [`languages.toml`](../../reference/languages.md) has none for the language |
| `not supported`, `NAME doesn't answer calls` | The server runs, but does not offer this |
| `the workspace isn't trusted` | Language servers do not start in an [untrusted workspace](../workspace-trust.md) |
| `language servers are off` | `editor.lsp.enable` is `false` |
| `no answer` | The request failed. Codex asks again when you go into the item, or come back to it |
| `not supported`, `NAME doesn't answer completions` | The server cannot list what a package offers |
| `only the imported` | Available lists the modules that the repository imports. The package may have others |
| `not imported here` | No import of the package leads the server to it, so it cannot be asked what the package offers |
| `its place in the package`, `isn't known` | The source of the type was not found, so its members are not listed |
| `no git history`, `off (history-commits = 0)` | Changes with has no history to read |

Implementations and References are left out altogether when no running server answers them.

## Limitations

- The sections are as complete as the answers of the language server, but for the [calls by
  name](#calls-by-name). See [Where the facts come
  from](facts.md#what-the-language-server-does-not-know).
- The condition of a step or a caller is quoted, not evaluated. Steps follow the text of a function,
  not its values: what the owner of a callback does with it is not known, and the row says `later:`.
- The grammar misreads a `for` without braces whose body is on the next line in Kotlin, and
  `if let x = try await f(y) {` in Swift. Such a function has its callees, or says `not read`.
- Code in the arguments of a macro of Rust is read only as calls. Default values of parameters are
  not steps, and what a label of `goto` groups is not nested under it.
- Available lists what the server completes after the package's name in a file that imports it. A
  package whose modules are imported by strings of their own, such as the standard library of Go,
  lists only the modules that the repository imports, and says `only the imported`.
- The members of a type of a package are those that the file of its definition gives it. Methods that
  come from an interface, or are written in another file, are not listed.
- References and lives can take long in a large repository. They are asked for one symbol at a
  time, and only while its page is open.
- A life does not follow what is done with a value through a local variable or through the result of
  a function, except where a part above says that it does.
- Without a language server, or with one that does not list the symbols of a file, `l` on a row of
  Has does nothing.
- Moves and renames of files are not followed in the history.
