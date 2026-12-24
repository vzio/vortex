# Credits

Vortex is built on the work of other people. This page names them.

## Helix

Vortex is a fork of [Helix](https://github.com/helix-editor/helix), by Blaž Hrastnik and the Helix
contributors, from commit
[`ba40e5474`](https://github.com/helix-editor/helix/commit/ba40e547426b0f9896c8bdc699a4ab11f2b37dbc).
Most of the editor is their work. Helix and Vortex are distributed under the [Mozilla Public License
2.0](https://www.mozilla.org/en-US/MPL/2.0/), whose text is in the file `LICENSE`.

Parts of this documentation are adapted from the [documentation of
Helix](https://docs.helix-editor.com), under the same license.

## Features

| Feature | From |
| --- | --- |
| The [diff view](guide/git/diff-view.md), staged files among the changed files, the [file tree](guide/file-tree.md) and the [commit log](guide/git/commit-log.md) | [marcos-venicius/helix](https://github.com/marcos-venicius/helix) by Marcos Sousa: [PR #2](https://github.com/marcos-venicius/helix/pull/2), [PR #3](https://github.com/marcos-venicius/helix/pull/3), [PR #4](https://github.com/marcos-venicius/helix/pull/4), and later fixes from the branch `marcos`. The commits keep their authorship |
| [Inline blame](guide/git/blame.md) | Helix [PR #13133](https://github.com/helix-editor/helix/pull/13133) by Nik Revenco (nik-rev) |
| [Moving lines](guide/editing.md#moving-lines) | Written anew, after Helix [PR #4545](https://github.com/helix-editor/helix/pull/4545) by sireliah and the version of it in [helix-ext](https://github.com/omentic/helix-ext) by omentic |
| The colours of bytes in the [hex view](guide/hex-view.md) | The kinds of bytes of [hexyl](https://github.com/sharkdp/hexyl) by David Peter |

## Code

| Where | From |
| --- | --- |
| `vortex-tree-house` | [tree-house](https://github.com/helix-editor/tree-house) 0.4.0 by the Helix project: Pascal Kuthe and Michael Davis (MPL-2.0) |
| `vortex-tui` | [tui-rs](https://github.com/fdehau/tui-rs) by Florian Dehau |
| `vortex-lsp-types` | [lsp-types](https://github.com/gluon-lang/lsp-types) 0.95.1 by Markus Westerlind and Bruno Medeiros (MIT, see its `LICENSE`) |
| `vortex-stdx/src/faccess.rs` | [faccess](https://github.com/Freaky/faccess) |
| `vortex-stdx/src/rope.rs`, in part | The standard library of Rust |
| `vortex-core/src/graphemes.rs` | [led](https://github.com/cessen/led) |
| `vortex-core/src/auto_pairs.rs` | [closebrackets](https://github.com/codemirror/closebrackets) of CodeMirror |
| `vortex-parsec`, in part | [snippets.nvim](https://github.com/archseer/snippets.nvim) |
| `vortex-lsp/src/jsonrpc.rs` | [jsonrpc](https://github.com/paritytech/jsonrpc) by Parity |
| The movements in prompts | [WezTerm](https://github.com/wez/wezterm) |
| `vortex-view/src/clipboard.rs` | Written after the clipboard provider of [Neovim](https://github.com/neovim/neovim) |

The libraries that Vortex depends on are listed in the `Cargo.toml` files.

## Test diagrams

The Mermaid diagrams that the tests draw, in `vortex-mermaid/tests/corpus/`, are copied from public
repositories, each under the licence of its source:

| Licence | Repositories |
| --- | --- |
| MIT | mermaid-js/mermaid, microsoft/semantic-kernel, ethereum-optimism/design-docs |
| Apache-2.0 | kubernetes/enhancements, backstage/backstage, apache/pulsar, medplum/medplum, kubeflow/model-registry |
| MIT or Apache-2.0 | rust-lang/rustc-dev-guide |
| CC-BY-4.0 | open-telemetry/opentelemetry.io |

[`SOURCES.md`](../vortex-mermaid/tests/corpus/SOURCES.md) names each file's origin and copyright.

## Themes

| Theme | From |
| --- | --- |
| `vortex`, `vortex_phosphor` | The structure of the files is based on [Ashen](https://sr.ht/~ficd/ashen) by Daniel Fichtinger, under the [license below](#the-license-of-ashen) |
| `vortex_mono`, and the restraint of `vortex_phosphor` | Inspired by [Alabaster](https://github.com/tonsky/sublime-scheme-alabaster) by tonsky, and by [wolf-alabaster](https://github.com/wolf/alabaster-for-helix) by Wolf. No file was copied |
| `helix` | The default theme of Helix |
| `base16_default` | NNB, in Helix |

The themes in `runtime/themes` come from Helix. Their authors are named in the files, and the
licenses that they need are in `runtime/themes/licenses`.

### The license of Ashen

```text
MIT License

Copyright (c) 2025 Daniel Fichtinger

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
