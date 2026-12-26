YOUR TOOL: no debugger. You have the editor and a terminal beside it, and put prints in the source.
  PLAY sh "make && ./ring jobs.txt"     types a line into the terminal and presses ret; prints the terminal's screen
  PLAY shkey C-c                         a key in the terminal (C-c stops a program that hangs)
  PLAY look 2 sh                         waits 2 seconds and prints the terminal's screen
In the editor you change the source as you like: `o` opens a line below and you type (`fprintf(stderr, "len %d\n", len);`, `eprintln!("{:?}", x);`), esc, `:w` ret. `u` undoes.
In the terminal you may: `make`; run the program; send its output through grep, head, tail, less, sort, uniq, wc or into a file you then look at with those; `timeout 2 ./net`.
In the terminal you may NOT: read or change the source (that is what the editor is for), or start gdb, lldb, strace, valgrind or the like, or build with sanitizers.
Prints the program needs to flush: stderr isn't buffered; or `fflush(stdout)`.
A crash prints only the shell's message: what you printed before it tells how far it got.
The sources are C, C++ and Rust; `make` builds them again when they were saved.
Threads: pthread programs; `pthread_self()` or a number you pass tells them apart.
What counts as seen is what your prints showed in the terminal.
Take the prints for the next question out, or leave them, as you would at work.
