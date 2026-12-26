YOUR TOOL: vx's debugger. The idea: BACKWARDS FROM WHAT IS WRONG. You run the program to its end (or its crash) and go back from the wrong thing: from a line it printed to the moment it printed it, from a value to the moment it was written. To "go back" the program is run again, quietly, up to that moment.
Start: `space G` turns it on (again: off). The editor's moving and searching keys keep working; these keys are the debugger's:
  r   run the program to its end. The first time a line `run:` asks for the arguments: type them after the name, ret     R   with other arguments
      (while it runs: c stops it here, for a program that hangs)
When it ended: what it printed is a list. j k to the wrong line, ret goes to the moment that line was printed.
When it crashed: you stand at the crash.
At a moment (▶ is the line; its values stand beside it and below the text):
  w   WHO WROTE the value under the cursor (or under the > in an open value): the program runs again, and every write of that memory is listed: old ⇒ new, by whom. The last one is chosen.
      j k looks at each (the code follows), ret goes to that moment
  W   the same for an expression you type (`it->prev`, `buf[0]`)
  a   all the times the cursor's line ran up to now, with its values; j k, ret goes to that time
  o   back to the moment before (where you came from)
  u   to the caller's line, with its values      U   back towards the innermost call
  ret opens the value under the cursor, as a list: j k moves, ret opens the part, esc closes
  x   value of an expression: type it, ret
  t   the threads: each with the function it waits in and who called it; j k ret goes to one
  p   what it printed so far: also a way to another moment        esc  closes a list; then leaves
Works in any line of the code: also without a moment, `a` on a line runs the program and lists every time the line ran.
Each run has the same addresses. A program with several threads may run otherwise the next time.
Every value you see is one that was there at that moment. A local that isn't set yet has whatever was in its memory.
