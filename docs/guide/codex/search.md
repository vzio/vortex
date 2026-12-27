# Searching

`s` or `/` in [Codex](README.md) looks for words in the whole repository: in the names of folders,
files, packages and definitions, in paths, in comments, in code, and in the messages that the
program writes. The code of the chosen hit stands beside the list.

```text
search  feed already   50
 IsFeedAlreadyDownloaded          .../finder.go  36  func (f *subscriptionFinder) IsFeedAlreadyDo
 HasFeedIcon           internal/storage/icon.go  37      return f.feedDownloaded
 buildFeed       internal/reader/rss/adapter.go  38  }
 InsertEntryForFeed   internal/storage/entry.go
 FeedURLExists         internal/storage/feed.go
 FindSubscriptions   .../subscription/finder.go
internal/reader/subscription/finder.go:36  IsFeedAlreadyDownloaded
 NOR  codex miniflux                                                                     search
```

The search begins with the first letter and begins again with each one. A row is a definition and
its file, or a file and its folder. The line above the statusline says where the hit is, and for a
hit in a text which definition it is in.

## What to type

| To find | Type |
| --- | --- |
| A definition | Its name, in any case, or the words of it: `cache manager` finds `CacheManager` |
| Code by what it does | A few words: `connection reuse` |
| A file or a folder | Its name, or a part of its path: `http/mod.rs`, `forward/kafka` |
| A setting | Its name. The place that declares it comes before those that use it |
| What writes a message | The message as it was printed, pasted or typed |

A word is found with other endings, too: `filtering` finds `filter`. Several words need not all be
in one place.

A message leads to the line that writes it, even when the code has a placeholder where the message
has a value: `proxy [web] already exists` finds `"proxy [%s] already exists"`. The placeholders of
`printf`, `{}`, `{name}`, `${name}` and `#{name}` are known. A message that the program takes from a
file of texts is found in that file.

## The order

1. The line that writes the message.
2. The definition, the file or the folder with just this name; a type before a function, a function
   before a field.
3. Names that contain it, the closest first.
4. What several words are about: their share in a name counts most, then the comment over a
   definition, the path, and the code. Rare words count more than common ones.

Prose and data come after code. [Tests and generated code](the-index.md#order-and-numbers) come last.
At most 300 hits are listed.

## Keys

| Key | What it does |
| --- | --- |
| `down`, `up`, `C-n`, `C-p`, `tab` | Choose another hit |
| `C-f`, `C-b`, `pagedown`, `pageup` | Move a page in the list |
| `C-d`, `C-u` | Move the code |
| `ret` | Goes to the hit in Codex; `h` leads back from there. Pressed before there is a hit, it goes there once there is |
| `C-w`, `backspace` | Delete a word, a letter |
| `esc` | Closes the search |

After `ret` on a hit in a text, the line stays marked in the code beside the list, and `ret` on the
definition opens the editor at that line.

When the search is opened again, the last text is still there, marked: typing replaces it, and
`down`, `ret` or `backspace` use it.

## Limitations

- Names are complete once the files of the repository are read. Until then the first line says how
  many are.
- Files larger than 2 MB, lines longer than 1,000 characters, binary files, and files that git
  ignores are not searched.
- A buffer with unsaved changes is searched as it is in the editor.
- Words are compared as they are written. `purge` does not find `delete`.
- The names of definitions come from the [tags queries](../../reference/queries/tags.md). In a
  language without one, the hits of a file are the file's.
