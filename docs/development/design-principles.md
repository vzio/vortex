# Design principles

This page says what decides whether something belongs in Vortex, and how it should work. Use it when
you plan a feature, and point to it when you review one.

## You pay only for what you use

A feature that is not in use costs nothing that you can notice: no process, no polling, no work on
each key. Work that takes time runs in the background, so that no key waits for git, the disk or a
language server. The [tests](testing.md) hold typing, startup and idling to budgets.

## A feature depends on a capability, not on a language

Nothing is built for one language. A feature asks what is there, such as a server that answers
calls, a query that marks imports, or a debug adapter that can restart, and works for every language
that has it. Where something is missing, the feature says what, instead of showing less without a
word.

## Facts only

What Vortex shows comes from the files, from git, from tree-sitter, from language servers and from
debuggers. It does not guess, and it does not use AI to produce content. Where an answer can be
incomplete, the screen says so.

## No network

Vortex's own code does not use the network, with one exception: fetching the sources of grammars,
when you ask for it. It has no telemetry, looks for no updates and downloads no language servers.
Programs that you configure, such as language servers and git, do what they do.

## Little state

Vortex remembers little between two runs, and [Files](../reference/files.md) lists all of it. It
writes to a repository only when you ask it to. A new feature that wants to store something needs a
good reason, and a line on that page.

## Tools are connected, not built in

Compilers, formatters, language servers, debuggers and shells stay programs of their own. Vortex
starts them, shows what they say and lets you act on it. It does not reimplement them, and it does
not ship them.

## Git, not a particular host

Git features work with what is in the repository. They do not know GitHub or any other host, need no
account, and are the same for a repository that has no remote.

## One rule everywhere

The same key means the same thing in every screen and list: `?` shows the keys, `esc` goes back,
`ga` returns to where you were, `/` and `n` search, `y` yanks. A new screen takes the keys that
exist before it gets new ones. Consistency is worth more than a saved keystroke.

Selection comes before action, everywhere. You see what a command will act on before you run it.

## The screen explains itself, the message area stays quiet

Keys and help are in the menus, the mode bar and the `?` boxes. The message area is for errors and
the short results of commands.

## Every feature is taught

A feature ships with an exercise in [`:practice`](practice-exercises.md), or, when it does not
change text, with a section of `:tutor`. A test fails for a default key that neither teaches.

## Linux and macOS, in a terminal

Vortex is a terminal program. It works over SSH and in any terminal with 16 colours, and uses more
where the terminal offers more. Its defaults are meant to be good enough to work without a
configuration.
