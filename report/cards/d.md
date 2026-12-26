YOUR TOOL: vx's debugger. The idea: THE STOP IS IN THE CODE, AND YOU CAN ASK IT ABOUT BEFORE. The program stops at a line with the values at the ends of the lines (those of the line it is on also below the text). Two keys ask about the past: they run the program again, quietly, and list the answers.
Start: `space G` turns it on (again: off). The editor's moving and searching keys keep working; these keys are the debugger's:
  d   breakpoint on this line, on or off. Mark: ●        r  run (the first time `run:` asks for the arguments: type them after the name, ret)      R  run with other arguments
At a stop (▶ is the line that runs NEXT; values are those before it runs; `(was …)` is the value at the stop before):
  .   next line     i  into the call     o  out of this function     c  go on to the next breakpoint, or the end (while it runs: stops it here, for a hang)
  u   to the caller's line, with its values      U   back towards the innermost call
  ret opens the value under the cursor, as a list: j k moves, ret opens the part, esc closes       x   value of an expression
  t   the threads: each with the function it waits in and who called it; j k ret goes to one
Asking about before:
  a   ALL THE TIMES the cursor's line runs in the whole run (instead of conditions and counting): a table, a row for each time with the values, `·` = same as the row above, and what it printed in between.
      j k g G row, h l column, n N next change of the column, / only rows with a text (`name=text`; empty: all), x adds an expression, ret goes to that time
  w   WHO WROTE the value under the cursor (or under the > in an opened value): every write of that memory up to now, old ⇒ new, by whom. ret goes to that moment
  p   what it printed: ret on a line goes to the moment it printed it (this list also opens when the program ends)
  <   back to where you were before a, w or p
  esc closes a list; then leaves
A crash stops the program where it happened. `a` works also when nothing is stopped, once the program was run.
Each run has the same addresses. A program with several threads may run otherwise the next time. A local that isn't set yet has whatever was in its memory.
