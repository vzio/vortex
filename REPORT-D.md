# Your idea, design D

26 December 2026. Five minutes. The screens are real.
The first report is [REPORT.md](REPORT.md).

## 1. The verdict

1. **Build something between the two**: your columns, with the
   code beside the list, and from B the search, `u` and `d`, and
   words instead of cards and the minimap.
2. Your main change is right, and you were right that the columns
   needn't go for it; I had asked for more than was needed.
3. **As you described it, it isn't enough**: D's players were no
   faster than today's, and on the hard questions B's needed a
   third fewer keys than D's, mostly thanks to its search.

## 2. Three screens

**A function.** Its code, and the counts above it.

![A function](report/d-func.png)

**One of its callers.** `u` (or `l`) on `SendEvent`, then `7`. The
code opens at the call, the last line but one, and it is marked.
A little further up stands why no webhook is sent the second time:
`if !changed`. This is the best screen in the design.

![A caller](report/d-caller.png)

**A file.** As today, as you asked. Compare it with the other two.

![A file](report/d-file.png)

**The function at 80x24.** The path column is gone; the path
stands on top.

![80x24](report/d-80x24.png)

**What I built first and then changed.** Your version, exactly as
described, came first. This is what failed when I looked at it:

| As described | What happened | Now |
|---|---|---|
| `l` shows callers, code beside | While the server starts, or without one, the list is empty: the code vanished and the minimap came | The function's own code stays; "Named in" fills the list |
| `C-d` `C-u` move the list | No way to read on | They move the code; `C-f` `C-b` the list |
| Narrower path at 80 columns | 6 to 9 letters of path, 31 columns of code | No path column under 100 |
| A reference that is a file | Cards and minimap | Its lines, at the place |
| Long lines cut | 5 of the first 9 players complained | They wrap |

## 3. Your questions

**1. Is the rule right?** Half. "Beside the list stands what the
cursor is on" is one idea. "Code for this, cards for that" is two:
the right side changes from *the thing* to *facts about the thing*
and back while you press `j`. Keep the rule and make it true
everywhere: words for a folder, an outline for a file.

**2. What has B that this lacks?** Not the single list. It has:

- a search in words and code, with the code beside each hit;
- `u` and `d`;
- words about folders and files.

None of them needs the columns gone. So I take back step 5 of my
path, "one list". What B's list still has is calm: fewer things on
the screen. That's taste; I can't show that it helps.

**3. Is `l` as good as `u` and `d`?** No. `l` works once you know
it, and most found it, some only through `?`. But 4 of 24 pressed
`Tab` on a function to get *its* callers and got the file's imports
or another symbol's callers: the list belongs to the level, the
code to the item. My help line for `Tab` was partly to blame. And
40 callers do push the callees off the screen. Keep `l`, add the
two keys: they open the same list at the right section.

**4. What is lost on a function?** Little. Nobody asked for the
names back. The line of counts is enough if it doesn't lie: it said
"0 callers" where the server couldn't know, and confused two of 24.
Now it adds "maybe more".

**5. A type with many methods?** Both. The type's code, and of its
functions only the first line. Members alone are what today shows.

**6. No code, or no answer yet?** Yes, "Named in" belongs here. It
lists where the name is written, says so, and shows each place. It
is a search for text, not a fact about calls. A function outside
the repository has no code here: a plain list, as today.

**7. How does one read on?** `C-d` and `C-u` for the code; 17 of 24
used them. The first line stays on top. Beyond some 100 lines it's
tiring: one pressed 17 times through a function of 586 lines, and
others went to the editor. That is right: `Enter`.

**8. A file?** You're wrong to keep the minimap, and the cards.
Players called it "unlabelled squares" and "unreadable"; one file
had "only an empty relations diagram". Show the file's first
comment, then the first line of each function. For a folder: what
its parts are for. That also answers 4.1.

**9. The five additions**

| | Verdict |
|---|---|
| Counts above the code | Keep, with "maybe more" |
| Code for every symbol | Keep |
| Opens at the call, marked | Keep; the best of the five |
| One-line constants last | Keep; small |
| Narrower path at 80 | Drop; no path there at all |

What's missing: search (4.6). It is now the biggest hole. Players
typed "webhook send" or a field's name and found nothing.

## 4. The numbers

New players for D, the same six questions, then three harder ones
with answers written before. Twelve runs in each cell,
and one blind grader per table, so B's and today's old answers were
graded again and differ a little from the first report.

**The six questions**

| | Today | B | B changed | D |
|---|---|---|---|---|
| Right, of 12 | 10 | 12 | 11 | 12 |
| Points | 89 % | 89 % | 88 % | 91 % |
| Keys per question | 60 | 77 | 74 | **61** |
| Surprises | **1.3** | 2.4 | 2.1 | 2.5 |
| Dead ends | **0** | 0.2 | 0.8 | 0.2 |
| Left for the editor | 3.8 | 2.2 | **1.4** | 2.1 |

**The three hard ones** (several functions)

| | Today | B changed | D |
|---|---|---|---|
| Right, of 12 | 12 | 12 | 12 |
| Points | 95 % | 98 % | 97 % |
| Keys per question | 88 | **64** | 98 |
| Surprises | 2.3 | 1.8 | 2.3 |
| Dead ends | 0.3 | 0.4 | 0.2 |
| Left for the editor | 3.8 | 1.6 | **1.5** |

**How sure?**

- *Fairly sure:* code beside the list halves the trips to the
  editor. It did so in every version.
- *Fairly sure:* B beats D in keys on the hard ones (chance alone:
  1 in 200). Two thirds of that comes from one question, the live
  reload in kanata: three of B's four players searched once, D's
  three to five times.
- *Not shown:* that D is better or worse than today in keys, or
  that anybody *understands* more with any of them. All 36 hard
  answers were right, so those questions were too easy to tell.

**What is wrong with the test**

- Players are language models. They don't tire, don't admire, and
  read every cell. Trust what they stumbled over, not the averages.
- D wraps long lines, B cuts them: a gift to D.
- Nine runs with an earlier D are thrown away. They showed faults
  of my build (numbers that picked the wrong thing), which I fixed;
  all 24 runs were then played by new players. B had such a repair
  too, "B changed".
- The mark on the call was invisible in the players' theme, in B
  and in D. I found it afterwards.
- `u`, `d`, "maybe more" and that mark came after the test. **No
  player has used them in D.** In B, 9 of 24 used `u`.

## 5. What I'd build now

One PR each. The path changes: search moves up, "one list" goes.

1. **Code beside the list**, your idea: for every symbol, with
   `C-d` `C-u`, wrapped lines, the counts, "Named in".
2. **`u` and `d`**, opening at the call, with the mark.
3. **`s` finds words** in names, comments and code, with the code
   beside each hit. Was step 4.
4. **Words for files and folders**, in place of cards and minimap.
   The first sentence of a comment, behind every name.
5. **Delete** the minimap, the Atlas, and the Folio's building keys.

After 1 and 2 use it for two weeks. If you don't press `Enter` less
often *just to read*, stop.

Still open is 4.5, the many levels. At 80 columns I hid them, which
isn't an answer. The search makes them matter less.

    atuin/…/setup/desktop.rs
     Symbols (41)          │ desktop.rs   412 loc
     1 ask_for_permission  │ Sets up desktop capture.
     2 capture_phrase      │
     3 later_conflict      │ fn ask_for_permission(…)
     4 offer_start         │ fn capture_phrase(…)

Drawn, not real, words and size made up: a file after step 4.

## 6. Try it

In your Vortex checkout, on a clone, not on your work:

    git fetch origin && git switch design/index-d
    cargo run --release -- -C ~/a/repo

1. `s`, a function's name, `Enter`: its code. `C-d` reads on.
2. `u`, then `j` through its callers. Then `h`, and `d`.
3. `h` to the file, `h` again, and look at the right side. Do you
   miss the code there? Then you agree with me on question 8.

It's rough: no tests, no docs, and I haven't run the repository's
checks on it. Known: for a caller the line at the bottom can count
more callees than the line above the code. Your version exactly as
described exists only as my first build, not as a commit.
