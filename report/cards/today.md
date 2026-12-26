YOUR TOOL: vx's debugger ("debug mode"), on top of the editor.
Start: `space G` enters debug mode. A mode overrides the editing keys, so put the cursor on your line first, or press `v` (view: look around with your own cursor: arrows, ctrl-d/u, and / : work) — `v` again follows the program.
  s                    start: picks a template, then asks for the program (and arguments)
  :dbg "binary with arguments" ./ring jobs.txt      the same in one line (several arguments: quote them together, "a b")
  :dbg binary ./net                                  … without arguments. The program then stands at its first line.
Running        L full speed to the next breakpoint (or to the end)   space  play line by line / pause    r  run to the cursor's line
               .  step over   i  step in   o  step out   k j  playback faster, slower   f  fast forward until a watched value changes
Looking back   h  one recorded stop back   l  forward   H  previous breakpoint hit   p  back to the present (only stops that were played or stepped are recorded)
Breakpoints    b  on the cursor's line   C  its condition   M  its log message (prints, doesn't stop: `n = {n}`)   E  stop on exceptions
Values         the panel at the bottom: 1 Variables  2 Watch  3 Call stack  4 Breakpoints  5 Console (the program's output)
               tab  goes into the panel and back; there j k moves, ret or l opens a value, 1-5 or [ ] changes section
               ret on a name in the code (view mode) shows it in the panel   x  value of an expression   w  adds a watch   m  memory
               n N  next, previous change of the followed variable (among recorded stops)
Threads, calls t  pick a thread   F  pick a stack frame   > <  follow the next, previous thread   z freeze   a only this thread
Session        S  end   R  restart   P  show or hide the panel (after the end it is hidden; the output is in it)   ?  all keys   esc  leave the mode
A crash stops the program where it happened. A program that hangs: `space` pauses it.
