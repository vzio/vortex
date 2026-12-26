YOUR TOOL: vx's debugger. The idea: THE STOP IS IN THE CODE. The program stops at a line; the values stand at the ends of the lines, and those of the line it is on also below the text. There is no panel.
Start: `space G` turns it on (again: off). The editor's moving and searching keys keep working; these keys are the debugger's:
  d   breakpoint on this line, on or off. Mark: ●
  r   run the program. The first time a line `run:` asks for the arguments: type them after the name, ret. Later r runs it again at once
  R   run with other arguments
At a stop (▶ is the line that runs NEXT; values are those before it runs; `(was …)` is the value at the stop before):
  .   next line     i   into the call     o   out of this function     c   go on to the next breakpoint (or to the end)
  u   to the caller's line, with its values      U   back towards the innermost call
  ret opens the value under the cursor, as a list below: j k moves, ret opens the part, esc closes
  x   value of an expression: type it, ret (`it->prev->key`, `buf[2]`)
  t   the threads: each with the function it waits in and who called it; j k ret goes to one
  p   what the program printed
  c   while it runs: pauses it (for a program that hangs)
  esc closes a list; then leaves
The line under the text says why it stopped and who called whom: `breakpoint · main:104 › shut:67 › [lock:17]`, the frame in [ ] is the one shown.
A crash stops the program where it happened. When the program ends, what it printed is listed.
Values further up in the function stand beside the last line that names them.
Every value you see is the current one; while the program runs, none is shown.
A local that isn't set yet has whatever was in its memory.
