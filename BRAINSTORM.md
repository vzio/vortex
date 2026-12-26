# What happens: ideas for Codex

26 December 2026. About twelve minutes. Pictures are real screens
of the rough version. Drawings use real names from the
repositories; where I drew instead of ran, it says so.

One thing first: your five ideas stood in the same message as the
task, so I had read them before I wrote my own pile.

## 1. The one I'd build: the Flow

**A function read by what it does.** What it decides, calls, sets,
and where it leaves. A call unfolds where it stands. Beside it
stands what must be true for the program to arrive at that line.

![Lit by a real test](report/storm-lit.png)

This is `SetPrivate` of soft-serve, lit by one of its own tests.
Green: these lines ran, that often, and this is what each
condition was. It took 1.8 seconds, and nothing in the program was
changed.

Why this one, in five sentences:

1. It answers "what happens", which nothing in Codex does today.
2. It holds four ideas on one screen: your 2, 4 and 5, and my two
   best ("the way here" and "from the message").
3. It needs almost nothing: a syntax tree is enough to read, a
   server to unfold, a debugger only for the lights.
4. It survived its experiments: half the rows of the code, and
   none of 50 lines that I checked by hand said something false.
5. It is the first screen in Codex that I'd open with a real
   question rather than to look around.

**You bet on 1+2 as one thing.** I'd build 2, and 1 later as a
second way into the same screen. Section 3 says why.

### Three real questions, honestly

| Question | With the Flow | Search + go to definition |
|---|---|---|
| kanata says "failed to parse config file". When does that happen? | `:flow` + the message, `u`, `l` | Search finds the line as fast. Then references, pick, read upwards. **Flow faster**: the caller's condition (reload asked for *and* no key held) stands on the same screen |
| soft-serve: a webhook's server is down. Does making a repository private fail? | `l` into `SendEvent`, `l` into `SendWebhook` | Two jumps and about 130 lines. **Flow faster to the place, but the answer was in the code**: `reqErr` is only stored, and a new local name doesn't show in the Flow. (No, it doesn't fail) |
| outline: a published document is moved out of every collection. What happens to its children? | `a` twice on one condition, read down | One function of 204 lines, one file. **A draw**: I'd have found `publishedAt = null` by scrolling |

So: it wins when the answer lies in more than one function, and it
wins nothing inside one. I built it and I asked the questions, so
take this as a hint and not as proof.

## 2. The five

### A. The Flow, and "assume" (your 2, my 3)

*What does this do, and what does it do in my case?*

You stand on `documentMover` in outline and press `e` in Codex.
204 lines are 51 rows. Your case: the document leaves its
collection. Two presses of `a`:

```
 if collectionChanged && collectionId  ✗ doesn't hold
 else if !collectionId  ✓ holds
   sets newCollection = null
 if document.publishedAt
   collection?.removeDocumentInStructure
   …
 if collectionChanged
   document.findAllChildDocumentIds
   if collectionId  ✗ doesn't hold
   else
     sets document.publishedAt = null
     Document.update
```

One assumption is carried to the conditions further down: the
children become drafts. (Shortened; the rows are the screen's.)

- **Facts**: the tree. Grammars call the parts of a node by the
  same names (`condition`, `body`), so no language is named in it.
  Where calls lead: the server.
- **Experiment**: 5 repositories in 4 languages.
  Rows are 35 to 47% of the lines. Functions of 20+ lines that fit
  40 rows: from 58–73% to 83–95%. outline whole: 1,734 files in
  3 s, once, in slow Python.
- **What the experiment took from me**: *assume* was my favourite,
  and it is only good. The best single condition of a function
  switches off 13–20% of its steps (jq: 44%). It helps in one
  function of six, not in all.
- **Gaps**: 12% of soft-serve's calls go to an interface. The row
  says `one of 2 ▸`, and `l` lets you choose. Calls that nobody
  resolves stay grey. A macro is a black box. New local names
  don't show. An assumption ends where a name in it is set again;
  a *call* that changes it isn't seen.
- **No server**: everything but unfolding; a name that exists once
  in the folder unfolds and says `by its name`.
- **Comfortable**: `j k l h` as everywhere, one new key, and the
  last row says what can be done here. **Beautiful**: only four
  colours, and the calls that leave the repository are grey.
- **Before me**: unfolding in place (Fluid Source Code Views),
  assuming (conditioned slicing, never left research), outlines of
  control flow (Shneiderman, 1982). He found that experienced
  programmers preferred the code to detailed flowcharts, so the
  code always stays beside it.

### B. The way here, and from the message (my 1+2, your 4)

*Why did it say that?*

`:flow failed to parse config file` in kanata, then `u`, `l`:

![From a message](report/storm-message.png)

You start at the end. The text with its holes is found, the cursor
stands on the line, and `u` puts the caller around it. Each `u`
adds its conditions, up to where nobody calls any more.

- **Experiment, the way**: 50 random lines by hand: 0 false, 41
  complete, 9 true but incomplete (a macro that returns, a way out
  inside an earlier branch). The screen says `and past 1 other way
  out`.
- **Experiment, the message**: 50 error texts for each of three
  repositories. The right line alone on top: 38, 27, 38. Among the
  first five: 47, 38, 48. kanata is worst because it says the same
  sentence in several places.
- **Your doubt, a hundred paths**: mostly not so. Of 30 functions
  of outline 16 have exactly one door above them and 8 have no
  caller at all; in soft-serve half have at most two doors.
  Exception: `useMediaQuery`, 45 doors. Then you choose one caller
  at a time, as now.
- **Gaps**: a function that is handed on instead of called. The
  list says `handed on, not called`.
- **Comfortable**: nothing to press for the conditions; they
  follow the cursor. **Beautiful**: it reads like an alibi.
- **Before me**: SherLog (2010) went from a log back to the paths.
  LaToza and Myers found that nine of the ten longest searches in
  their study were questions of this kind.

### C. The life of a piece of data (your 1)

*Who changes this, and what hangs on it?*

`live_reload_requested` in kanata, 20 places. Drawn, not built;
the places and functions are real:

```
 live_reload_requested: bool            kanata/mod.rs:255
 born      false   new, new_from_str
 set       true    request_live_reload          2417
                   request_live_reload_next     2466
                   request_live_reload_prev     2480
                   request_live_reload_num      2501
                   request_live_reload_file     2517
 decides   the reload itself   handle_time_ticks    1115
                   start_processing_loop  2738, 2807
           idle?   can_block_update_idle_waiting
                   is_idle
                   is_reload_complete
 changed   |= a key pressed   tick_states             1202
 set       false   handle_time_ticks, start_processing_loop
 other     2 places in windows/mod.rs
```

What you know at the end: it is a request and not a state, five
functions and a key can ask, two functions obey, and three want
to know whether it's still pending.
`Enter` on a line opens **its Flow, at that line**.

- **Experiment**: 25 fields in each of three repositories, 1,003
  places. Of 54 checked by hand about 48 were in the right group.
  8–54 ms in the middle, 773 at worst.
- **Gaps**: a quarter to two fifths of the places only *ask*
  something of the value (`store.save()`), and that may change it.
  Such a row says `may change it here`. Copies end the trail; the
  last line says so.
- **No server**: nothing. Then it doesn't open.
- **Comfortable**: `l` on a field, a key you have already.
  **Beautiful**: 20 hits become five groups with a verb.
- **Before me**: IntelliJ has "Data Flow to Here" since 2009, as a
  tree in a tool window. Research on slicing says why few use it:
  too many results. Hence groups, not a tree.

### D. The label on the tin (my 4 and 5)

*What does it touch, before I read it?*

Beside the function in the Index, instead of its card. Drawn from
the source by hand:

```
 SetPrivate
 takes     a name, private or not
 touches   files (os.WriteFile, os.Remove)
           the database, through the store
           the network, through SendWebhook
 may fail  with errRepoUpdate, or what the others return
 says      "failed to write …", "failed to remove …" (log)
```

- **Facts**: the calls that leave the repository, by package, also
  through the functions it calls.
- **Experiment**: half of outline's functions reach 3 others, half
  of soft-serve's 7, and packages 1 and 5. So the label stays
  short. The worst, `CommandMiddleware`, reaches 316 functions and
  51 packages, and a label of 51 is none: then it says only
  `nearly everything`.
- **Where it lies**: at interfaces it is silent. It must say `and
  what 2 interfaces hide`. A label that's quietly incomplete is
  worse than none; this is the riskiest of the five.
- **No server**: only the calls of the function itself.
- **Comfortable**: no key at all. **Beautiful**: six lines, words.
- **Before me**: "effects" in type systems. In an editor for
  ordinary languages I know of none, but I didn't search long.

### E. The wacky one: the Skyline (my 11, your 3)

*Where in this folder is the logic?*

Every function's shape in ten characters: nesting is height. This
is real output, from `pkg/backend/repo.go`:

```
 ▁▁▁▂▂▁▁▂▂   IsMirror
 ▁▁▁▂▂▁▁▂▂   IsPrivate
 ▁▁▁▂▂▁▁▂▂   IsHidden
 ▁▁▁▂▂▁▁▂▂   ProjectName
 ▁▁▂▂▃▂▂▁▁▁  SetHidden
 ▂▃▃▃▆█▇▃▃▂  SetMirror
 ▁▁▂▂▃▂▃▃▂▁  SetDescription
 ▁▃▃▄▅▅▂▂▂▂  SetPrivate
 ▂▃▄▄▃▃▃▄▂▂  DeleteRepository
```

You see without reading: the first four are one function with
different names (I compared `IsMirror` and `ProjectName`: yes),
and `SetMirror` hides something. It does: inside the setter it
walks through every remote of the git configuration.

- **Experiment**: I expected this one to die. Of 257 functions
  with 12+ steps in soft-serve 227 have a skyline of their own; of
  1,045 in outline 857. Those that share one are often twins.
- **Where it lies**: the order of steps isn't time, and a table of
  constants looks like a plain. It says nothing about difficulty.
- **No server**: needs none.
- **Comfortable**: it is simply there, beside the name.
  **Beautiful**: yes. I'd put it in for that alone.
- **Before me**: SeeSoft drew each line of code as a thin row in
  1992, and the minimap is its grandchild. A word-sized one beside
  a name I haven't found.

**What died**: *the odd one out* ("11 of 12 callers check the
result, this one doesn't"). I read 31 of its finds in soft-serve
and outline: not one was a mistake or even interesting.

## 3. What I think of yours

**1. The life of a piece of data.** Good, and it is C. It sounds
better than it is in one respect: "what happens to it" is only
known up to the next method call or copy. As a *picture of a
flow* it would lie; as *groups of places* it's right nine times in
ten. What makes it twice as good is that each place opens the Flow.

**2. Reading by execution.** The best of the five. Your question
was what may be left out without lying: getters and `if err`
needn't go, they only need to share a row. What may never go is a
call; my first version swallowed two (`os.WriteFile` and
`os.Stat`), and I only noticed by comparing it with the code.

**3. A map of decisions.** This is the one that sounds better than
it is. "Decides" is easy to fool: by a simple count the most
decisive file of kanata was a table of key codes. In soft-serve
only 8% of the functions clearly decide, 69% only connect. A map
of that is mostly one colour. As the Skyline it lives.

**4. How does A reach B?** Right question, wrong form. Nobody has
an A and a B; one has a B and wonders. So: `u`, upwards, with the
conditions. That's B.

**5. Light up a real run.** You like it most, and I now do too. I
expected to report that it's too slow. The trick is not to watch
the program but **only the rows on the screen**: a debugger can
write a note at a line without stopping there (a *log point*, part
of the protocol that Vortex already speaks).

| | Measured |
|---|---|
| soft-serve, 32 lines on the screen | 1.8 to 2.4 s in all |
| The same test, notes on all functions | 1.3 s against 0.16 s; 3.2 ms a note |
| Building the first time | 17 s |
| C, plain gdb, 2,930 notes | 0.6 s |
| C, lldb's adapter, stopping each time | about 1 ms a stop |

What doesn't work yet: lldb's adapter (version 18) crashed with
log points on all functions, and gdb's I didn't get to run. So
"for any language" is likely and **not proven**. It also fills the
gap of A: a run says *which* of the two implementations it was. It
stays a bonus; without it no screen is missing anything. Wallaby
does this for JavaScript, live and well, by changing the code.

## 4. What they know, and what Codex uses

Asked: gopls, rust-analyzer, typescript-language-server.

| Knowledge | Codex today |
|---|---|
| Symbols of a file, of everything | shown well |
| Who calls, what is called | shown well |
| References | shown well, as a list |
| Implementations | shown, rarely found |
| Definition, type definition | shown well |
| Type hierarchy (gopls only) | shown |
| Hover, completion | for packages only |
| Is a reference read or written (highlights) | not used |
| Colours with meaning (semantic tokens) | **not used** |
| Inlay hints: types, names of arguments | not used |
| Folds, growing selections | not used |
| Signature at a call | not used |
| Diagnostics | not in Codex |
| Moniker (names across repositories) | none has it |
| **Tree**: conditions, cases, loops | only counted |
| **Tree**: ways out, errors passed on | not used |
| **Tree**: what is set, and where | not used |
| **Tree**: functions handed on | not used |
| **Tree**: texts, for messages | not used |
| **Tree**: nesting, shape | not used |

**What surprised me:**

- rust-analyzer marks tokens as `controlFlow`, `consuming`,
  `mutable`, `unsafe`. It *knows* where a value is used up and
  where a function can be left. No editor I know shows it.
- gopls marks what a name is: channel, pointer, interface.
- Once warm they answer mostly within 0 to 20 ms. Everything here
  could be asked while you move the cursor.
- Grammars by different people use the same words for the parts of
  an `if`. That's what makes the Flow possible without a list of
  languages. (Checked for Go, Rust, TypeScript, C and Python.)

## 5. The whole pile

| Idea | Verdict |
|---|---|
| The way here | **chosen**, built |
| From the message | **chosen**, built |
| Assume | **chosen**, built; weaker than I hoped |
| The label on the tin | **chosen** |
| The coast: calls that leave the repository | in the label |
| Skyline | **chosen**, wacky |
| By example: real calls beside a function | next in line; Glamorous Toolkit lives by it |
| Where errors die | mostly answered by the Flow |
| In your hands: which values do I hold here? | good, small, for the editor |
| Twins side by side | the Skyline finds them, a diff shows them |
| The switchboard: what each setting turns on | the life of a field, for settings |
| The underground of types: "I have A, want B" | Prospector solved 17 of 20 and never spread |
| The score: tasks as voices | only a run knows it |
| Fog of war: what have I read? | Mylyn did it; needs saving what you look at |
| The odd one out | dead, by experiment |
| The house rules | dead with it |
| Strata: a function by age | the Archive's job |
| The dictionary of names | nice once |
| The trail: my way as a document | Folios, nearly |
| *Embarrassing:* text adventure ("Exits: run, bail") | it became the Flow, truly |
| Codex asks me: a quiz | belongs to `:practice` |
| The playbill: types as a cast | no |
| Dating profile of a type | no, but it became the label |
| Weather report | no |
| Obituaries of dead functions | a joke for the Archive |
| Hear it: nesting as a melody | the Skyline is its score |
| The jury: callers against tests | no |

## 6. Codex in the end

Three views, where there are three now. The Atlas goes.

- **Index** says where things are. Beside each name its skyline,
  beside a function its label.
- **Flow** says what happens. You come from a function, a field, a
  message, or the cursor in the editor.
- **Archive** says how it came to be.

Folios stay documents. The life of a field is a section of the
Index, not a view.

## 7. Try it

    git fetch origin && git switch design/idea-flow
    cargo run --release -- -C ~/a/repo

1. **`:flow` in any function**, or `e` on one in Codex. `l`
   unfolds, `h` folds, `u` goes up to the caller.
2. **`:flow` and an error message** your program has printed.
3. **`a` on a condition.** In a Go repository also `r` and a test
   (needs `dlv`): the lights.

Rough, and said openly:

- The lights know only Go's tests. A line counts every time the
  program was there, by whatever way. Repeated values are shown
  once: `true, false, true ×4`.
- `r` runs your test, for real. It is built in the temporary
  folder and removed afterwards.
- Files that you unfold become open buffers.
- C, D and the Skyline aren't built.
- I tried it on soft-serve, kanata, outline and jq, at 80x24, 100
  and 120 columns, and on soft-serve without a server. There are
  no tests. Nothing else is saved to disk.

![80x24](report/storm-flow.png)

## Sources

Slicing and why it isn't used:
[Slicer4D](https://people.ece.ubc.ca/mjulia/publications/Slicer4D_2024.pdf),
[thin slicing](https://homes.cs.washington.edu/~bodik/ucb/research/pldi07-thin-slicing.pdf),
[conditioned slicing](https://bura.brunel.ac.uk/bitstream/2438/3386/1/Backward%20conditioning.pdf).
Questions people ask:
[LaToza and Myers](https://memphis-cs.github.io/comp-7085-8085-2012-fall/papers/LaToza2010ICSE.pdf),
[Whyline](https://faculty.washington.edu/ajko/papers/Ko2009JavaWhylineUI.pdf).
From the log back:
[SherLog](https://www.cs.purdue.edu/homes/lintan/publications/sherlog_asplos10.pdf).
Unfolding in place:
[Fluid views](https://ppig.org/papers/2009-ppig-21st-desmond/).
Outlines of control flow:
[Shneiderman 1982](https://www.cs.umd.edu/users/ben/papers/Shneiderman1982Control.pdf).
Data flow in an IDE:
[IntelliJ, 2009](https://blog.jetbrains.com/idea/2009/08/analyzing-dataflow-with-intellij-idea/).
Values beside the code:
[Wallaby](https://wallabyjs.com/docs/intro/vs-code/).
Lines as rows:
[SeeSoft](https://researchr.org/publication/EickSS92).
The odd one out:
[Engler](https://www.cs.columbia.edu/~junfeng/08fa-e6998/sched/readings/deviant.pdf).
Types as a map:
[Prospector](https://homes.cs.washington.edu/~bodik/ucb/research/prospector.html).
Fog of war:
[Mylyn](https://eclipse.dev/mylyn/publications/2006-11-mylar-cscw.pdf).
Examples:
[Glamorous Toolkit](https://arxiv.org/pdf/2409.00514).
Some I read only as summaries in search results: SeeSoft,
Shneiderman, IntelliJ, Wallaby.
