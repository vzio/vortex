# Writing the documentation

The documentation is for people who use Vortex and people who contribute to it. A reader has never
seen a pull request or a discussion about Vortex. They want to do something, or to look something
up.

A pull request that changes what a user sees updates the page about it, in the voice described here.
The report about the work (why, how it was measured, what was tried) goes in the pull request's
description, never in `docs/`.

## Where things go

| Folder | What it holds | A page answers |
| --- | --- | --- |
| `getting-started/` | Installing Vortex and the first steps | How do I begin? |
| `guide/` | One page for each subject, for users | How do I do this, and what exactly happens? |
| `reference/` | Complete lists: settings, keys, commands, scopes, files | What is this called, and what is its default? |
| `development/` | How Vortex is built, tested and released | How do I change it? |

Each subject has one page, so two pull requests about different features do not touch the same file.
A large subject has a folder, whose `README.md` introduces it and links to its pages. The index of
all pages is [docs/README.md](../README.md): add a new page there.

Each fact is written once. Other pages link to it:

- A setting's type and default are in [the configuration reference](../reference/configuration.md).
  A guide page names its settings and links there.
- A theme's scopes are in [the themes reference](../reference/themes.md#scopes).
- A difference from the editor that Vortex is a fork of is in [Coming from
  Helix](../getting-started/coming-from-helix.md), and nowhere else.
- Credits are in [Credits](../credits.md), and nowhere else.

## The voice

- Formal and plain. Use the present tense, and describe what Vortex does. Write "you" for the
  reader. Do not write "I" or "we", and do not joke or advertise.
- Say what Vortex does, not how it came to do it. Leave out dates, pull request numbers and words
  such as "now", "no longer" and "used to".
- Keep every rule that a user could run into, stated exactly. Leave out measurements and
  implementation details; what a contributor needs is in `development/`.
- Write short paragraphs with one idea each. Use tables for keys, settings and states, and code
  blocks for commands and configuration.
- Check every statement against the code. Try every command and every configuration snippet.

## A guide page

1. One or two sentences that say what the feature is for.
2. A short example of using it.
3. The keys and commands, in a table.
4. The behaviour in full, in sections named after what the reader looks for.
5. The settings, with links to the reference.
6. `Limitations`, where there are any, stated plainly.

[Inline blame](../guide/git/blame.md) is a short page with all six.

## Conventions

- **Keys** are written as in a configuration file and in Vortex's own menus: `C-w`, `A-o`, `S-tab`,
  `space`, `esc`, `ret`, `tab`. Plain characters that follow each other are written together (`gd`,
  `]d`, `mi(`). With a named key or a chord among them, all are separated by spaces (`space f`,
  `C-w v`, `space w v`).
- **Commands** are written as they are typed: `:toggle-inline-blame` on the command line,
  `toggle_inline_blame` for a command that a key can be bound to.
- **Settings** are written with their full path when they stand alone
  (`editor.inline-blame.enable`), and as TOML in examples.
- **Placeholders** are in capitals: `:write PATH`.
- **Screens** are drawn as text in a code block, copied from the program and trimmed, never
  invented.
- **Headings** are in sentence case. A heading is also a link target, so changing one can break a
  link.
- **Links** between pages are relative.
- Lines are wrapped at 100 columns. Tables and links may be longer.

## Generated tables

The tables of keys, commands and languages come from the code. They stand between two comments:

```markdown
<!-- generated: typable-commands -->
<!-- end -->
```

Do not edit such a table by hand. Change the description in the code, then write the tables again:

```sh
cargo xtask docs
```

## Checks

`cargo test` fails when:

- a relative link or an anchor in `docs/` leads nowhere;
- a generated table differs from the code;
- a setting is missing from the configuration reference, is unknown to the code, or has another
  default than the reference says;
- a default key or a command is missing from the reference;
- a page mentions a pull request number or the project's own history.
