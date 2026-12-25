# Hex view

The hex view shows the bytes of a file: offsets, the bytes in hex or bits, and the same bytes as
ASCII. It lets you look at binary files and patch them. It reads only what is on screen, so a file
of several gigabytes opens at once.

Open a binary file, or run `:hex` on the current one:

```text
0x00000000  89 50 4e 47 0d 0a 1a 0a  00 00 00 0d 49 48 44 52  .PNG........IHDR
0x00000010  00 00 00 10 00 00 00 10  08 02 00 00 00 90 91 68  ...............h
0x00000020  36 00 00 01 62 49 44 41  54 78 9c 63 60 60 e7     6...bIDATx.c``.

 HEX RO  image.bin                      0x0 (0)  89 137 10001001  of 47 B  2%
```

## When it appears

- Opening a file that looks binary shows it in the hex view, from a picker, `:open`, `gf` or the
  command line. A file looks binary when its first KiB holds a NUL byte, or when it starts like a
  PDF or a PNG. A file that starts with a byte order mark is text.
- `:hex` shows the file of the current buffer in the hex view, text files too, and `:hex` again
  closes the view. It shows the file on disk, so write or reload a modified buffer first. Closing is
  refused while overwritten bytes are not written.
- The previews of the file pickers show binary files in hex.

The view is a [screen](windows-and-screens.md#screens): it covers its window, and `esc` closes it,
showing what the window held. `ga` does the same, and history keeps the view. It appears in the
buffer picker as `hex`.

## The layout

- Offsets are on the left, after `0x`, with 8 digits, or more in files over 4 GiB.
- In hex mode, the default, a row holds 32, 16 or 8 bytes, as fits the window, in groups of 8.
- In bin mode (`~`), each byte is 8 bits, and a row holds 16, 8, 4, 2 or 1 bytes, as fits, in
  groups of 4.
- On the right, printable ASCII is shown as itself and other bytes as `.`.
- The colours show the kind of byte: null, printable, whitespace, other control bytes, and bytes
  past ASCII.
- The cursor is on a byte. It is highlighted in the column where typing goes and underlined in the
  other. It stays on its byte, and on screen, when the window changes size.

With offsets of 8 digits, a window needs these widths:

| Bytes per row | Hex | Bin |
| --- | --- | --- |
| 8 | 45 columns | 94 columns |
| 16 | 78 columns | 176 columns |
| 32 | 144 columns | 340 columns |

A narrower window holds 8 bytes in hex, and 4, 2 or 1 in bin.

## Keys and commands

| Key | What it does |
| --- | --- |
| `h` `l`, `left` `right` | Previous or next byte |
| `j` `k`, `down` `up` | Next or previous row |
| `w` `b` | Next or previous word of 4 bytes, from a multiple of 4 |
| `gg`, `ge` | First or last byte |
| `gh` `gl`, `home` `end` | Start or end of the row |
| `C-d` `C-u` | Half a page down or up |
| `C-f` `C-b`, `pagedown` `pageup` | A page down or up |
| `tab` | Switch between the hex (or bin) column and the ASCII column |
| `~` | Switch between hex and bin mode |
| `G` | Go to an offset: `0x1a4` in hex, `420` in decimal. After a count, to that offset |
| `:goto 0x1a4`, `:0x1a4`, `:420` | Go to an offset, from the command line |
| `/` | Search forward |
| `n` `N` | Next or previous match, wrapping around the file |
| `v` | Select bytes from the cursor, or stop selecting |
| `;` | Drop the selection |
| `y` | Yank the selection, or the byte, as hex text (`de ad be ef`); `"ay` yanks to register `a` |
| `i` | Overwrite mode, until `esc` |
| `u` `U` | Undo or redo |
| `?` | List the keys, as they are bound |
| `esc` | Drop the count, stop the search, drop the selection, or close the view |
| `:w` | Write the overwritten bytes |
| `ga`, `gA` | As in the [editor](history-and-bookmarks.md) |

`:`, `space` and keys with `C` or `A` that the view does not use work as usual, so `:q`, the pickers
and the window keys (`C-w`) are available. Any other character is refused with `read-only`.

The mouse wheel scrolls, a click puts the cursor on a byte in the column you click, and dragging
selects.

### Counts

A number typed before a key repeats it: `5j` goes down 5 rows, `10l` goes 10 bytes on, `3n` goes to
the third match and `2u` undoes 2 steps. Counts apply to moving by bytes, rows, words, half pages
and pages, to `n` `N` and to `u` `U`. Before `G`, the count is the offset in decimal: `420G` goes to
offset 420. A count is at most 100000000; for a larger offset, type it after `G`.

`esc` ends one thing at a time, in this order: the count, a search that is running, the selection,
and then the view.

### Changing the keys

The keys of the view are in the `[keys.hex]` table of your configuration. They can be bound to other
commands, menus included:

```toml
[keys.hex]
J = "hex_half_page_down"
K = "hex_half_page_up"

[keys.hex.g]
t = "hex_first_byte"
```

The commands of the view start with `hex_`, and are listed in the
[keymap](../reference/keymap.md#hex-view). [Changing keys](key-bindings.md#keys-of-the-hex-view) has
the rules. In overwrite mode, what you type is data: these keys do not apply there.

### Searching

Press `/` and type hex bytes, with or without spaces (`de ad be ef` or `deadbeef`), or text in
double quotes (`"IHDR"`). The matches on screen are highlighted. There is no backward search prompt:
use `N`.

A match in the bytes that the view has already read is found at once. Otherwise Vortex reads the
rest of the file in the background, and every key works meanwhile. The right side of the statusline
shows how much has been read for the search, such as `searched 12.0 MiB`. When the match is found,
the cursor goes to it, also if you have moved the cursor. A search that wraps around the end of the
file says `Wrapped around document`, and one that finds nothing says `not found`.

While a search runs:

- `n` in a forward search, or `N` in a backward one, goes one match further, or as many as the
  count.
- `N` in a forward search, `n` in a backward one, or a new `/` search replaces it, and starts from
  the cursor.
- `esc` stops it. Closing the view and reading the file again stop it too.

## Overwriting

`i` starts overwriting, and the statusline says `OVR` instead of `RO`. `esc` stops. What you type
overwrites the byte at the cursor:

| Column | You type |
| --- | --- |
| Hex | A hex digit overwrites a nibble, the high one first, then the cursor moves to the next byte |
| Bin | `0` or `1` overwrites a bit, then moves to the next |
| ASCII | A character overwrites a byte; a character beyond ASCII overwrites as many bytes as its UTF-8 form, and is refused when they do not fit before the end |

The arrows move by digit in the hex and bin columns, `backspace` goes back one without deleting, and
`tab` switches column. These keys are fixed. Bytes are never inserted or deleted, so the size of the
file does not change. Because every character you type overwrites, press `esc` before using `:` or
`space`.

Overwritten bytes are coloured until written, the statusline shows `[+]`, and `:q` refuses to quit.
`u` and `U` undo and redo one stay in overwrite mode at a time, also after writing.

## Writing

`:w` writes only the bytes that changed, in place, and says how many:

```text
'image.bin' written, 4 bytes changed in place
```

If the file changed on disk since it was read or last written, the write is refused until you
`:reload`, which drops your bytes, or use `:w!`. The view takes changes on disk at the same moments
as [text buffers](files.md#files-that-change-on-disk): a view with no unwritten bytes reads the file
again.

## The statusline

The left side shows `HEX RO`, `HEX OVR`, `BIN RO` or `BIN OVR`. The right side shows the offset in
hex and decimal, the byte in hex, decimal and bits, the character, `[N B sel]` while selecting, the
size of the file, and how far into it you are. While a search reads the file, it starts with the
amount read.

## A program's memory

The [debug panel](debugging/panel.md) shows the memory of a debugged program in the same view,
with the same keys. A search there looks only through the bytes read so far.

## Settings

[`editor.hex.bytes-per-row`](../reference/configuration.md#editorhex) sets the most bytes a row
holds. The default, `"auto"`, is as many as fit, up to 32:

```toml
[editor.hex]
bytes-per-row = 16
```

The values are `"auto"`, `8`, `16`, `32` and `64`. In bin mode a row holds at most half as many. A
window too narrow for the number holds fewer.

The colours are the scopes `ui.hex.*`, described in
[Themes](../reference/themes.md#scopes).

## Limitations

- The keys of overwrite mode are fixed.
- `:w PATH` is refused: the view writes to its own file only.
- A file changed on disk counts as changed when its modification time does, even if its bytes are
  the same.
