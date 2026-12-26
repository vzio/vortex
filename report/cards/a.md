YOUR TOOL: vx's debugger. The idea: PRINT WITHOUT PRINTING. The program is never stopped: you mark lines, it runs to its end, and every time a marked line ran is a row in a table, with the values at that moment. The source is not changed.
Start: `space G` turns it on (again: off). The editor's moving and searching keys keep working; these keys are the debugger's:
  p   note this line (again: not any more). Marks: ◆
  P   note every line of this function
  x   add an expression as a column: type it, ret (`it->prev->key`, `buf[2]`)
  r   run the program. The first time a line `run:` asks for the arguments: type them after the name, ret
      (while it runs: r stops it here, for a program that hangs)        R   run with other arguments
The table (it opens when the run ends):
  A row per time a marked line ran, in order: its number, function:line, and the values BEFORE that line runs. `·` means: same as the row above.
  What the program printed is in the table where it happened. A crash or a stop is an `end` row at the bottom, one for each thread, with who called whom.
  j k  row (the code above follows, with that row's values beside the lines)   ctrl-d ctrl-u  half pages   g G  first, last
  h l  column (the one in [ ])     n N  next, previous row where this column CHANGES
  /    only the rows with a text; `name=text`: only rows where that value contains it. Empty: all rows again
  ret  the whole value of this column in this row
  x    add an expression (then r runs again and fills it)
  tab  to the code and back to the table; mark other lines there, r runs again
  esc  leaves
Several threads: a column T1, T2 says which thread ran the line, in the order it happened.
Every value you see is one that was there at that moment of the last run.
A local that isn't set yet has whatever was in its memory.
Good to know: marking a line that runs ten thousands of times makes the run slow (about 1,000 rows a second); r stops it.
