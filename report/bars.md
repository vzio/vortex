# Validation: what would convince me

26 December 2026. Written before anything of this round was built,
chosen or run. This part isn't changed afterwards. Where a bar
turns out to be the wrong one, the result says so beside it.

"Build" needs every bar. "Kills it" needs only one. Between them
lies "change".

## 1. The Flow: can it summarise?

Thirty functions, chosen before the rules. Questions and answers
are written by somebody who sees only the code. A point is a third
of a question, or of the three sentences; 100 is everything right.

| Must be true | Build | Kills it |
|---|---|---|
| The story is true: nothing false in it, nothing hidden that changes the meaning | 27 of 30 stories, and 8 of the 10 ugly ones | under 22 of 30, or under 5 of the 10 ugly ones |
| Of those that fail, the reader can see that something is missing (the count of what's hidden says so) | all | — |
| It tells more than the name | 20 points more than name and signature | under 10 more |
| It tells nearly what the code tells | at most 15 points under the code | 30 or more under it |
| It is needed beside today's Flow | within 5 points of the Flow, with half its rows or fewer | 15 or more under the Flow |
| It is short | half the stories have 12 rows or fewer; long ones 40 or fewer | the middle one of the long is over 60 |

**The Flow without a story** is worth it alone if, in my three
tasks at the end, I open it by myself in two of three, and it
answers there without the editor. Never opened: I wouldn't build
it.

**New local names.** Of the names that a shown condition or call
uses and that are born in the function, 95 of 100 are explained on
the screen, for at most a quarter more rows. If it costs half more
rows, they belong beside the cursor and not into the list.

## 2. The Index with the thing beside it

Twelve new players, the six old questions and the three hard ones,
so that the numbers can stand beside the old ones.

| Must be true | Build | Kills it |
|---|---|---|
| No worse than D was | as many right (12 of 12), and at most 61 keys on the six | under 10 right, or over 80 keys |
| The search closes D's hole | on the hard three at most 75 keys (D had 98, B 64) | over 98 |
| What was searched for is found | among the first five hits in 80 of 100 searches | under 50 |
| `u` and `d` lead where one thinks | half of the players use one; at most 1 in 10 presses surprises | under a quarter use them after seeing them, or 1 in 3 surprises |
| The mark is seen | 10 of 12 can say which line is the call | under 6 |
| Words are right | of 100 by hand: none wrong, at most 10 useless | over 5 wrong after the best rule |
| Words are there | half of the files with code still have some | under a fifth: then no words, only first lines |
| The search costs nothing | first hit within 100 ms of the key on the largest repository; 50 MB more at most; no key ever waits | 1 s, or a key that waits |
| Nobody misses the minimap | each thing that it gave has another place or a reason; no player asks for it | — |

## 3. The life of a piece of data

| Must be true | Build | Kills it |
|---|---|---|
| Places are in the right group | 92 of 100, by hand, two languages | under 85 |
| "Set" is never hidden among the others | at most 1 of 100 | over 3 |
| It answers quicker than today | in 2 of 3 real questions, and never wrong | in none |
| It beats the plain list | there's a number of places from which it does, and at least a quarter of all fields have as many | under a tenth |
| The trail can be followed on | of ten values followed from where they come in to where they're saved, seven arrive, in five steps or fewer | under four: then the trail ends, and it says so |

## 4. The Skyline

Folders of code, new readers, three names from each. "Agrees" is
the share of the readers' names that the other way also gives. How
well two readers agree with each other is the ceiling.

| Must be true | Build as information | It is decoration |
|---|---|---|
| It points to the logic | agrees at least 10 points better than the number of branches, and than the length | a number does as well |
| It can be read | at 80 columns no name is cut for it that isn't cut without it; it says the same without colour | |

If it's decoration I say so, and whether I'd still take it.

## 5. The lights

| Must be true | It can be | It waits |
|---|---|---|
| Another language than Go, with an adapter that people have | one real test, 20 or more lines watched, under 5 s, three times without a crash | only Go |
| The counts are of this path | 10 of 10 counts right where others call the function too | they can't be told apart, and saying it differently misleads too |
| What didn't happen can be seen | every line on the screen that could run and didn't is marked, without colour too | |

## 6. All together

- Fewer keys than today's Codex, counted the same way.
- The same key means the same in all three places; `h` goes back
  from everywhere.
- In an unknown repository I can say after ten seconds what it is
  and where it starts, in three of three.
- In three real tasks I write down each time that I leave, and why.
  More than half of them "to read code": it has failed at its job.

## What I expect, so that you can laugh later

The story: true for the ordinary, not for the ugly, and only a
little better than a good name. The Index: holds. The words: a
third must go. The life of data: holds, following copies doesn't.
The Skyline: decoration. The lights: gdb works, counts by path only
with a trick.

---

## Added on 26 December 2026, after your second message

Nothing above is changed. "The Flow" above now means the steps, in
the Bibliography. At this point the thirty functions were chosen
and the questions about them were being written; no rule and no
story existed, and nothing of the below was built.

## 7. Do the steps belong in the Bibliography?

| Must be true | Build it there | It is spoiled |
|---|---|---|
| Who calls this is as quick to see as today | from `l` on a function, at most one key more than today, also with forty callers | two or more, or the callers can't be seen as a plain list |
| Steps have room | at 120 columns nine of ten rows, three levels deep, aren't cut, with 50 columns of code beside; at 80 nine of ten aren't cut one level deep, and the code is one key away | at 120 a third are cut |
| One knows what `l` will do | new players say it before they press it, for 9 of 10 rows shown to them | under 7 of 10 |
| One knows where one begins to read | the first screen shows the first step and the number of callers, at 80x24 | |
| The Index doesn't jump | going in and out leaves the list's left edge where it was | |

If it is spoiled, I show both.

**Expected:** steps first, callers as one line with their number
above them. The width is what could break it, at 80.

## 8. The life of a type (added 2026-12-26, before any of it was built)

Asked for after the bars above were written. Two languages: Rust, with
owners, and Go or TypeScript, with a collector.

- **Each line is true or isn't shown.** Of 100 rows by hand, over the
  lines "has", "born", "kept in", "used", "changed", "replaced",
  "dropped", in two languages: 92 right. Under 85, the line that is
  wrong goes; a type's life stays with the others.
- **"Kept in" is nearly whole.** Of 20 types, every field that holds
  one is found, also behind `Arc`, `Option`, `Vec`, a pointer: at most
  1 of 20 keepers missed, none invented. Under 17 of 20: dropped.
- **Never "never changed".** Of 20 types that change something
  shared inside though no method takes them to change them, the screen
  claims for none that they don't change. One such claim: "changed"
  isn't shown at all.
- **Dropped** may be missing. What it says is right 19 of 20 times, or
  it goes. For a language with a collector I expect no line.
- **A clone isn't a birth.** 0 clones of a shared pointer among "born".
- **The example.** Every line of the planner's drawing is there, or the
  report says why not, and the drawing's own mistakes are named.
- **From type to type.** One real question on a proxy I don't know,
  answered mostly there: at least half of the steps from life to life.
  If I go to files and folders instead, it isn't how one reads.
- **Nothing is lost.** Members, Callers, Callees and References of a
  type each have a place in it.
- **Which types first.** An order that falls out of "kept in": of the
  thirty it puts first in two repositories, 20 are ones I would have
  named after reading. Else the list stays as it is.

I expect: has, born, kept in and used hold; "changed" needs the words
"may change"; dropped only where its own clean-up is written; that Go
does as well as Rust, but for values that end; and that it's the best
of all the pages for a type and useless for a small one.
