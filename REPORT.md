# Is Codex the right thing at all?

A design critic's report, 26 December 2026. Fifteen minutes. Every
screen in it is real unless it says "drawn". More screens, in every
state you asked for: [SCREENS.md](report/SCREENS.md).

## 1. The verdict

1. The Index answers *how big?*, and nobody who opens a repository
   that they don't know asks that; on its first screen 0 of 4,800
   cells say what anything is for.
2. It shows the names of code and never the code, so understanding
   begins where Codex ends, in the editor.
3. Under it lies something good, the facts; on top of them stand
   five tools, of which a year from now you would use one and a half.
4. The Atlas and the minimap are the mistake: the most work and the
   best place on the screen for what readers get least from.
5. My three replacements are better at saying what a program is, and
   keep people in Codex, but **in my test they cost more keys than
   today's Index and I can't show that they make people understand
   more**; I recommend one of them for its argument, not its score.

## 2. The recommendation

**Build B: names on the left, the thing itself on the right.** One
list; beside it always what the cursor is on: a folder's own words
and what its parts are for, a file's outline, a function's code.
Who uses it (`u`) and what it calls (`d`) are lists of the same
kind, with the code of each beside them.

Drawn, from atuin's real files, with what the test taught me:

```text
atuin                                                      
 1 crates/       432k │ atuin                              
 2 integrations/ 2.6k │ Search your shell history and      
 3 demos/         475 │ coding agent sessions across       
 4 scripts/       435 │ machines                           
 5 docs/          234 │                                    
 6 devenv.nix     365 │ It starts in                       
 7 install.sh     194 │  crates/atuin/src/main.rs          
 8 atuin.nix       74 │  crates/atuin-server/src/bin/main… 
   28 other files     │                                    
                      │ crates/                            
                      │  atuin-common  common library for… 
                      │  atuin-ai      AI integration for… 
                      │  atuin-server  server library for… 
                      │  atuin-domain  Core domain and AP… 
```

And the screen that matters most, real, from the branch: *who
calls this, and how*, without leaving the list and here before the
language server had answered.

![B: who names later_conflict, and the code of the first of them](report/b-callers.png)

**Keys** (drawn): `j k` or a number; `l` into, `h` back; `u` who
uses it; `d` what it uses; `C-d C-u` scroll the right side; `Enter`
the editor; `s` find; `?`. Ten, for 24 rows of help today.

Three things I would build differently from the branch, because the
test showed them wrong:

- **Find goes there on the first `Enter`.** In the branch the first
  `Enter` only leaves the box, and four of twelve players then typed
  `l`, `s` or `d` into it. It was my idea, and it was bad.
- **Numbers stay**, without zeros.
- **"It starts in" says what it has while files are still read.**
  I hid it until all were, and one player never saw it.

### The path

Each step is one PR and leaves a Codex that can be used.

1. **The right side shows the thing.** In today's Index, the code of
   the function, the outline of the file, in the place of minimap
   and "nothing below". The most for the least. *If you do only one
   thing, this one.*
2. **What for.** The README's first words, `description` of a
   manifest, the first sentence of a comment, behind every name. And
   where it starts. Sizes become one dim number.
3. **`u` and `d`** are lists with their code beside them; empty
   sections are gone. Where no server has answered: the places where
   the name is written, called that ("named in").
4. **`s` finds words** in names, comments and code.
5. **One list** instead of three columns; one-line constants last.
6. **Delete**: see 3.

### What would change my mind

- After step 1, for two weeks at work, count how often you press
  `Enter` to the editor *just to read*. If it isn't clearly less, my
  main argument is wrong; stop there and keep the columns.
- If you miss seeing parent and children side by side, step 5 is
  wrong. Steps 1 to 4 don't need it.
- If the first thing that you do is always `s`, A was right after
  all, and the first screen may shrink to a prompt.
- And the hard one: #94 found that readers *without* Codex did
  better (35 of 40 against 30). I didn't repeat that comparison. If
  after step 4 you still reach for `space /` and the file picker,
  Codex shouldn't be a screen at all, but `u`, `d` and "what for"
  inside the editor.

## 3. What to delete

Three things, today:

1. **The minimap.** The largest thing on a large screen; repeats the
   path.
2. **The Atlas** (`e`), its zoom, cards, animations.
3. **The Folio's building keys** `f b U C O I F` in the Index.
   Folio documents stay.

After that: the squares in front of names, "loc" and "5 folders, 4
files", empty sections, the Archive inside Codex (the commit graph
belongs to the git tools).

What it frees: `vortex-codex-layout` has 14,300 lines, mostly to
draw maps and cards. I haven't measured how much of it can really
go; the section lists in it stay.

## 4. The Index, strongest criticism first

I used it on jq (C, 440 files), atuin (Rust, 1,937) and outline
(TypeScript, 2,895), at 80x24, 120x40 and 200x50.

### 4.1 It answers a question that nobody asks

*What is it for, in one sentence?* It shows how much code is
where. That is a question for somebody who cleans a repository
up. The person who doesn't know it asks: what is this for, where
does it start, what does this function do. For none of the three
is there one cell on the screen.

atuin's fifteen crates, as the Index shows them, and what each
one's own `Cargo.toml` says, which Codex could read and doesn't:

```text
today                          the file next to it says
01 atuin-common/               common library for atuin
   5 folders, 4 files, 106.7k
05 atuin-ai/                   AI integration for Atuin CLI
   3 folders, 2 files, 29.2k
09 atuin-pty-proxy/            a PTY proxy for atuin
   2 folders, 3 files, 4468
11 atuin-domain/               Core domain and API types
   1 folder, 2 files, 2334     shared across...
```

### 4.2 I counted the cells

atuin's first screen, 120x40, 4,800 cells:

| What is in them | Cells | |
|---|--:|--:|
| Nothing | 3,102 | 65 % |
| Sizes: `5 folders, 4 files, 106.7k loc` | 552 | 11 % |
| Names of `cliff.toml`, `VOUCHED.td`, `demo.gif`... | 338 | 7 % |
| Frames | 330 | 7 % |
| **Names of the parts of the program** | **278** | **6 %** |
| Numbers and squares in front of rows | 166 | 3 % |
| Titles | 34 | 1 % |
| **What any of it is for** | **0** | **0 %** |

`README.md` is row 21 of 39, after `demo.gif`, and what is said
about it is `9 KB`. At 200x50 it gets worse, not better: 80 % of
the cells are blank and more than half the width belongs to the
minimap, which draws the path that the left column has already
written.

### 4.3 "The heaviest first" is wrong where it matters

The order is by lines. In jq the first file is `jv_dtoa.c`, a
copied-in library that prints floating-point numbers. And this is
what you get for free beside it, on the first real step into jq:

```text
src/                        Symbols (119)
01 ■ jv_dtoa.c - 4083 loc   001 ■ Avoid_Underflow - 1 loc
02 ■ builtin.c - 2223 loc   002 ■ BCinfo - 1 loc
03 ■ jv.c - 1901 loc        003 ■ Bias - 1 loc
04 ■ compile.c - 1263 loc   004 ■ Big0 - 1 loc
...                         ...
08 ■ main.c - 717 loc       033 ■ INFNAN_CHECK - 1 loc
...                         v 94 more
41 ■ parser.y - 22 KB
42 ■ builtin.jq - 9 KB
```

Thirty-three one-line constants, in the alphabet's order. In
`jv.c`, the heart of jq, the first function is number 32 of 177.
The grammar of the language and the library written in it are
numbers 41 and 42, because no loc is counted for them. In atuin,
`mod db;` is a symbol of its own, "1 loc". The guide promises that
1 is always the heaviest: it isn't.

### 4.4 A function has no code, and no words

`documentCreator()` in outline, all of it, on a 120x40 screen:

```text
documentCreator()
146 loc, 23 branches
Callers
  starting typescript-language-server...
Callees
  starting typescript-language-server...
```

The code is on the disk, and half the functions around it have a
comment that says what they do. To *understand* it you must press
`ret`, and then you are in the editor and Codex is a file picker.
That is what the study of #94 saw from outside: readers with Codex
got 30 of 40 right, without it 35 of 40. In my test they left
Codex for the editor 3.8 times per question.

![Today, the heart of jq: names, "1 loc", an empty relation box](report/today-file.png)

### 4.5 Seven keys to something you would recognise

`crates/atuin/src/command/client/search/` is six levels, and every
level is one more screen of names and sizes. Then a file is a
stack of headings of the same weight, where `Imports`, `Imported
by`, `Dependencies`, `Callers` say `none` or `starting
rust-analyzer...`, one after the other, each on two rows. On the
file of atuin's search engines the fullest section on the screen
is `Changes with (15)`, in which `Cargo.lock` is an answer.

### 4.6 The way in that people take is the weakest part

In #94 nearly everybody pressed `s` first. Sadowski's study of
Google's developers says the same of real work: five search
sessions a day, half of them under 90 seconds, one or two queries.
Yet `s` knows only names and paths. `run_interactive` or `sync
conflict` in atuin: *No file or symbol is called...*. `authorize`
in outline leads to the typings of a foreign package. And after
`s` you stand in the columns again, on a card with a size.

### 4.7 What it makes you remember

`?` lists 24 rows of keys. Seven letters (`f b U
C O I F`) belong to the Folio, which a newcomer hasn't got; in the
60 runs of my test nobody pressed one of them. `ret` does four
different things by what it is pressed on.

I had also written here that the numbers in front of the rows are
useless. **I was wrong**: seven of twelve players typed them, to
get to a row in one key. The leading zeros and the squares are
still useless.

### What is good

- The facts. Callers, importers, `Changes with`, all exact, with
  "possibly incomplete" where they aren't. All three new designs
  are only a new face on them.
- It opens at once and nothing waits: true on 2,895 files.
- `h` and `l`, and numbers to jump: the fewest keys of all four
  designs in my test, and nobody ever got stuck.
- It says honestly which server is missing and why.

### Your five doubts

I had them before me from the start, so agreeing is cheap. I
checked each against the screens instead.

1. *How big, not what for.* **Yes, and it is the main fault** (4.1).
   One limit: only 0 to 14 % of the files in five of the eight
   repositories I measured open with a comment, folders 2 to 30 %.
   A design that shows *only* documentation is empty in soft-serve
   and outline. It needs a second choice: the names of the main
   things inside. And it needs the code, which is always there.
2. *No code.* **Yes** (4.4).
3. *Sections weigh the same.* **Yes**, but it is a symptom. Empty
   sections should not be dimmed, they should be gone.
4. *Where to begin.* **Yes.** The model knows the entry points
   already (`main.rs` gets the words "entry point" on its card,
   five levels down).
5. *The order looks random.* **Half.** The numbers do show it, `365
   loc` after `112 B`. It looks random because three orders are
   mixed and the weight is the wrong weight (4.3). A bar would make
   a wrong order clearer.

What you missed: **search** (4.6), the vendored code and the
constants in the first place (4.3), and that the minimap is the
largest thing on a large screen and says the least.

## 5. Three other Indexes

I built all three. They share their facts, which are Codex's own:
the graph, the servers, the README, manifests, comments. None names
a language.

### A. The search is the front door (the radical one)

*There is no tree: you type what you want to know, and names,
comments and code answer at once.* It breaks what every Index took
for granted: that you begin at the root and walk. Answers 4.6, 4.1.

*jq, two words, 60 columns*

```text
jq
 find parse error▏
 Named so  8
  yy_syntax_error_argumen… src/parser.c
  YYerror                  src/parser.c
  yytable_value_is_error   src/parser.c
  YYERROR                  src/parser.c
  yysyntax_error           src/parser.c
  YYerror                  src/parser.h
 Say it  56
─src/parser.c:1830──────────────────────────────────────────
 }
 #endif


 static int
 yy_syntax_error_arguments (const yypcontext_t *yyctx,
                            yysymbol_kind_t yyarg[], int yy
 {
   /* Actual size of YYARG. */
   int yycount = 0;                           55 more: C-d
parser.c  src/parser.c  3668 loc  19 import sites
 NOR  codex jq                            index, repository
```

**Keys**: letters are words to look for; `Down` `Up`; `Enter` its
page, on the page's first line the editor; `Esc` back; `C-d` `C-u`.

**Gives up** every letter key: Atlas, Folio, Archive only from `:`.
Who misses it: the person who doesn't know which word to type, which
is the newcomer. **The rest**: Bibliography is the links of a page;
no minimap, no Atlas; Folio and Archive stay as commands. **Cost**:
model, session, facts stay; columns, cards and sections (about 4,000
lines) go; a real text index is new.

**Against it.** A key that means something everywhere else (`e`,
`s`, `V`) is a letter to look for here, and players fell into it;
the next word was glued to the last one. "Named so" and "Say it" are
headings that a player had to ask about. Nine lines of code at 80x24
are too few. The help key works only while nothing is
typed. The most surprises of all: 3.5 a question. *Thrown away from
my first idea*: a list that also ran commands; one box, two meanings.

### B. Names on the left, the thing itself on the right

*You always see the thing the cursor is on.* Answers 4.1, 4.2, 4.4,
4.5.

*jq without a server: who uses jv_parse_sized*

```text
src/jv_parse.c
jv_parse_sized is named in      │ src/lexer.c › YY_STATE_E…
 YY_STATE_EOF       src/lexer.c │ YY_RULE_SETUP
 lexer.l            src/lexer.l │ #line 90 "src/lexer.l"
 NEWS.md                NEWS.md │ {
 f_json_parse     src/builtin.c │   yylval->literal = jv_st
 jv_parse        src/jv_parse.c │ }
 err_data         src/jq_test.c │     YY_BREAK
                                │ case 40:
                                │ YY_RULE_SETUP
                                │ #line 94 "src/lexer.l"
                                │ {
                                │    yylval->literal = jv_p
                                │ }
                                │     YY_BREAK
                                │ case 41:
                                │ YY_RULE_SETUP
                                │ #line 98 "src/lexer.l"
                                │ {
                                │   yy_push_state(IN_QQSTRI
                               95   return QQSTRING_START;N
lexer.c  src/lexer.c  2277 loc  10 import sites
 NOR  codex jq                                  index, file
```

![atuin, 120x40, the first screen](report/b-first.png)

**Keys**: as in section 2; the branch has `n` `N` too (next place),
which none of the twelve pressed. Drop them.

**Gives up** seeing two levels at once, cards, numbers (wrongly).
Who misses it: somebody who compares folders by weight. **The rest**:
`u` and `d` *are* the Bibliography; the code takes the minimap's
place; Atlas and Folio have nothing to add on this screen. **Cost**:
as A without the index: one list and one page to paint are new.

**Against it.** At 80x24 the code gets 52 columns and is cut. It is
close to a file manager with a preview; what makes it more is `u`,
`d` and the words behind the names, and in a repository without
comments (soft-serve: one file in 254 opens with one) the words are only
the names of what is inside. A function of 586 lines is paged blind.
*Thrown away*: a third column with relations: at 120 columns the
code lost, and code is the point.

### C. A table of contents (the reduction)

*One column that unfolds where it stands: a name, what it is for,
its size.* No columns, cards, numbers, pictures, empty sections.
Answers 4.2, 4.5.

*jq, the first screen*

```text
jq
   `jq` is a lightweight and flexible command-line JSON
   processor akin to `sed`,`awk`,`grep`, and friends for
   JSON data. It's written in portable C and has zero
   runtime dependencies, allowing you to easily slice,
   filter, map, and transform structured data.…

 ▸ src/             jv_dtoa.c, builtin.c, jv.c, comp…   25k
 ▸ docs/            The jq website, manpages and som…   344
 ▸ scripts/         gen_utf8_tables.py                   22
 ▸ compile-ios.sh   Mac C. compile-ios.sh for JQ.        84
 ▸ 18 other  config, m4, sig, ChangeLog, NEWS.md, AUTHORS…









src/  25.0k loc
 NOR  codex jq                            index, repository
```

**Keys**: `j` `k`; `l` unfold; `h` fold; `Enter` editor, or follow an
arrow; `Esc`; `s`; `?`.

**Gives up** code. Who misses it: whoever wants to understand a
function. **The rest**: relations are folded lines under a function;
nothing else has a place here. **Cost**: the least: one renderer.

**Against it.** Everything below the cursor jumps when something
unfolds, and again when a server answers. An open file of 60
functions pushes the rest of the book away. It got the most points
in the test (95 %), and its players left for the editor most among
the three. If you want the smallest Codex, it is an honest second
choice. *Thrown away*: a filter that hid all but the open branch;
then it was today's columns, turned by 90 degrees.

## 6. The numbers

Two repositories that #94 didn't use, soft-serve (Go) and kanata
(Rust); right answers written first. Six questions: what is it and
where do I begin (both), where is it decided whether a private
repository may be read, what happens from `git push` to the webhook,
what does the module `zippychord` do, where does a tap become a
hold. Each twice, at 120x40 and 80x24, by somebody new each time, one
key at a time, at most 120. 60 runs. The grader saw answers under
random numbers and didn't know that there were designs. A second
grader graded today, B and the changed B again, mixed.

| | Today | A | B | C | B changed |
|---|--:|--:|--:|--:|--:|
| Right, of 12 | 10 | 12 | 12 | 12 | 11 |
| Points | 90 % | 91 % | 91 % | 95 % | 88 % * |
| Keys per question | **60** | 74 | 77 | 72 | 74 |
| Surprises per question | **1.3** | 3.5 | 2.4 | 2.2 | 2.1 |
| Dead ends per question | **0** | 0.25 | 0.17 | 0.33 | 0.83 |
| Left for the editor, times | 3.8 | 1.3 | 2.2 | 2.8 | **1.2** |
| False statements, all runs | 1 | 2 | **0** | 1 | 2 * |
| Ten sentences: true, of 10 | 9.5 | 10 | 10 | 9.9 | 10 * |
| Ten sentences: depth, 0-4 | 2.5 | 2.75 | **3.25** | 3.0 | 2.75 * |

\* second grader, who gave today 88 %, 2.75 and 2 false statements,
and B 91 %, 3.25 and none.

**What it says**

- *What is this program?* in soft-serve: today's Index failed twice
  out of twice, all other runs got it. Its players looked at names
  and sizes, pressed 21 keys, and believed they were done. In kanata,
  whose folders say more and which has a `docs/design.md`, today's
  Index was as good as any, in fewer keys.
- *Where is it, what happens then?*: no difference. Anybody who can
  search and read gets there.
- Showing the code keeps people in: 3.8 trips to the editor became
  2.2, then 1.2.

**How sure**

- Of *right answers*: not. 10 against 12 of 12 is what chance does
  one time in four. The questions were too easy to separate designs.
- Of *more keys*: fairly; all three, by about the same. Part of it is
  scrolling code in a small window instead of the editor's.
- Of *B before C*: not from this table. That is an argument: C
  doesn't show code.
- **The change didn't help.** I changed B once by what I saw: words
  search code, callers without a server, line numbers, a list that
  keeps its order, `?` that lets the next key through. Fewer trips and
  surprises, but one answer less, and five times the dead ends (10
  in 12 runs, against 2); half of them come from my find box with
  two modes.

**What it can't show.** The players are language models. They read all
4,800 cells at once, so clutter costs them nothing; they don't tire,
don't get used to a place, and know Go and Rust projects well. So
"65 % of the screen is empty", "the eye finds the name", "you learn
it in a week" are arguments of mine, not results. And I wrote the designs, the questions and
the right answers: only the grading was blind. The machine was under
load, servers were slow for all designs alike.

## 7. The other parts

**Atlas.** At 120x40 it draws three boxes and says what the Index
already said: `15 folders, 432.3k loc`. Its players in #94 opened
it in 5 of 80 runs and none stayed. Codemap's authors found the
same with real programmers: the map was "rarely used for direct
navigation", and its layout "surprising and often confusing"; it
earned its place only by showing search results and callers *on*
it. This Atlas shows neither. In my own test 13 of 60 players tried it; those
who said anything said "unlabelled squares" and "unreadable". It is
beautiful and I would delete it.

**Minimap.** The Atlas again, smaller, in the best place on the
screen. In #94 it told nobody anything. Its place belongs to the
code. Delete.

**Bibliography.** The best facts in Codex, in the worst form: a
stack of headings, one name per row, without the line in which the
call stands. A caller without its code is an address; you go
there, read, come back, and take the next. Keep the facts, show
the call itself beside the list (design B does).

**Folio.** An honest idea: only the cards of my question. But it
asks for seven keys *before* it gives anything back, and its cards
say `13 loc`. Somebody who understands code already needs no
picture of four boxes, and somebody who doesn't cannot choose the
cards. The *documents* (Markdown with live code) are another
matter: they are for writing down what you understood, and nothing
else in a terminal does it. Keep them, open them from the editor,
and take the building keys out of the Index.

**Archive.** A good commit graph with a bad picture: beside it the
Atlas again, with `+` and `~` strewn over it. "Why was it written
so?" is the question developers most often give up on (Ko 2007),
and history is the one source of an answer, but it is wanted *per
function*, in the place where I read: the last commits that
touched these lines. Vortex can do that already (`space L`). Keep
the graph in the git tools; out of Codex.

**One tool or five?** Five. The Index is for finding, the Atlas for
looking, the Archive for git, the Folio for drawing. They share a
model and a `Place`, which is why it felt like one tool to build.
After a year I would still not press `e`, `m`, `U C O I`, or
`:archive /`.

## 8. What others do better

| Who | What Codex lacks | In a terminal? |
|---|---|---|
| Smalltalk's browser [1] | Choosing a method *shows* it below; "senders of" is a list of the same kind | Yes, it was made for less |
| rustdoc, pkg.go.dev [2] | The first sentence of a comment stands next to every name in every list | Yes, one line each |
| ranger [3] | The last column shows the file itself, not facts about it | Yes, it is one |
| GitHub's code view [4] | A search over names *and* text, and the symbols beside the code | Yes |
| Aider's repo map [5] | Orders by who is referred to, not by size, and shows the signature | Yes; needs all references, so only with a server |
| Code Bubbles [6] | Several functions side by side in one view; measurably faster | Hardly: two at 120 columns, one at 80 |
| Codemap, CodeCity [7] | Places that you remember. CodeCity's users were better, on a big screen with a mouse | No: 4,800 cells aren't enough. Tried here twice |
| Notebooks | Your words next to live code | Folio documents do it |

[1] Pharo by Example, "The main code browser". [2] rustdoc book,
"How to write documentation": the first paragraph is reused in
searches and module overviews; go.dev/about on synopses. [3]
en.wikipedia.org/wiki/Ranger_(file_manager). [4] docs.github.com,
"Navigating code on GitHub". [5] aider.chat/docs/repomap.html. [6]
Bragdon et al., CHI 2010. [7] DeLine et al., arXiv 1007.4303;
Wettel et al., ICSE 2011.

Also used: Ko, DeLine, Venolia, *Information Needs in Collocated
Software Development Teams*, 2007; Sadowski et al., *How Developers
Search for Code*, 2015; the study of #94.

## 9. Try them

Rough versions: they open and read, and save nothing. No tests, no
documentation; take a clone, not your work. In your Vortex checkout,
after `git fetch origin`:

**A**

    git switch design/index-a && cargo run --release -- -C ~/a/repo

1. Type two words of something that you wonder about.
2. `Enter` on a hit, then `Down` to "Called by" and `Enter` again.
3. `Esc` until the first page. Did you miss a tree?

**B** (changed; as first tested: commit `1e27ff6`)

    git switch design/index-b && cargo run --release -- -C ~/a/repo

1. Before any key: say aloud what the program is for.
2. `s`, a function's name, `Enter`, `u`, then `j` through its users.
3. Answer one real question without pressing `Enter` to the editor.

**C**

    git switch design/index-c && cargo run --release -- -C ~/a/repo

1. `l` on the biggest folder, `l` on a file, `l` on a function.
2. Unfold three files. Do you still know where you are?
3. `j` to an arrow under a function and `Enter`.

**What is fake.** *All*: a comment is found by the shape of its line;
a README's paragraphs by a crude reader. *A and B*: the word search
reads all text files into memory at its first opening, and thinks
that a definition ends where the next name begins. *B*: "named in" is
where the word is written, not who calls it, and says so. Help,
Atlas, Folio and Archive are today's, behind the same keys where
those are free.
