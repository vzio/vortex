# Notes of the validation round, for whoever goes on

What is decided, with its numbers. `bars.md` (what had to be true) was written before any of it;
the result is `../VALIDATION.md`.

## Stories and steps

- **The short story (rules decide what matters) is dropped.** Thirty functions, rules frozen
  first: only 10 of 30 stories didn't mislead (2 of 10 ugly ones). Told a reader (0–100): story
  85, name and signature 76, all steps 94, the code 98. Rules changed once, 13 new functions: 5 of
  13 misled.
- **The steps, folded, are kept**: every step is there, a closed row says some of what is in it
  and counts the rest; nothing is interpreted, only quoted. As much told as by the story (83 to
  82, the name 68). True, each time on functions not seen before, after repairs: 6 of 13, 13 of
  20, 15 of 20, 14 of 20, 17 of 20 without anything that misleads; false rows 9 of 590 last.
- **A mechanical check found more than the readers**: every `if`, `for`, `return`, `+=` of the
  source must have become a step (`Func::unread`). 41,428 functions of seven repositories: 5 with
  something unread. This belongs in the tests of the first step to `main`.

## Skyline: dropped

Five folders, two readers each, three functions with the most logic. The readers agree 3 of 3 with
each other. Skyline looked at: 67 %, number of branches 87 %, length 67 %, number of steps 73 %.

## Words of files and folders

17 % of the code files say what they are (soft-serve 1 of 254, atuin 811 of 1283): under the bar.
What stands beside a file is therefore what it defines; the words are an extra. Of 99 looked at by
hand after the rules: 1 wrong, 7 useless; then three rules more.

## design/next

The grown Bibliography (`screen/design/grown.rs`), the list and the search
(`screen/design/list.rs`), the reader of the steps (`steps/`). No minimap, no cards.

## State at the end of the round

Done: everything in `VALIDATION.md`. Not done: key counts of today's Codex for the three field
questions; asking players which line is marked; the 80-column screen with and without the Skyline;
types ordered by their keepers in the Index; `steps/run.rs.off` on `design/next` is the switched-off
experiment with the lights. No checks were run on `design/next`.
