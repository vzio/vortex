# Workspace trust

A repository can carry configuration that runs programs on your machine. Vortex loads it only after
you say that you trust the workspace.

The first time you open a file in a workspace that has its own configuration, Vortex asks:

```text
┌──────────────────────────────────────────────────────────────────────────────────┐
│ Trust this workspace?                                                            │
│                                                                                  │
│ Trusted workspaces may load local Vortex config files (`.vortex/*`) and          │
│ auto-start language servers. Both can execute arbitrary code. Only trust         │
│ workspaces whose contents you have inspected.                                    │
└──────────────────────────────────────────────────────────────────────────────────┘
 Trust
 Never
```

Inspect the workspace first, then pick `Trust`.

## Commands

| Command | What it does |
| --- | --- |
| `:workspace-trust` | Trusts the workspace of the current file and restarts its language servers |
| `:workspace-untrust` | Withdraws the trust, or the exclusion. Running language servers are not stopped |
| `:workspace-exclude` | Excludes the workspace: nothing in the table below is allowed there, and Vortex never asks again |

`:lsp-stop` stops the language servers.

A workspace is the first folder, from a file's folder upwards, that holds `.git`, `.svn`, `.jj` or
`.vortex`. Without one, it is the folder of the file.

## The prompt

| Answer | What happens |
| --- | --- |
| `Trust` | The workspace is trusted, and stays trusted |
| `Never` | The same as `:workspace-exclude` |
| `esc` | The workspace stays untrusted. Vortex asks again the next time it starts |

The prompt appears at most once in a session for each workspace, and only when trusting would change
something: the workspace has a `.vortex/config.toml` or `.vortex/languages.toml`, or, at the level
`"none"`, a language server would start for the file. A workspace whose only reason is [saved
macros](macros.md) or git filters does not prompt; run `:workspace-trust` to use them.

## The mark

`[⚠]` in the bottom right corner means that the current file's workspace is restricted and that
`:workspace-trust` would change something. It shows whether or not the prompt is on. An excluded
workspace has no mark.

## What an untrusted workspace may not do

| Gated | In an untrusted workspace | Allowed without trust at `"servers"` |
| --- | --- | --- |
| `.vortex/config.toml` and `.vortex/languages.toml` | Not loaded | No |
| Saved macros in `.vortex/macros/` | Not listed, saved or deleted | No |
| Programs named in the repository's `.git/config`, such as clean and smudge filters | Not run | No |
| Language servers | Not started | Yes |
| Debug adapters | Cannot be launched | Yes |

An excluded workspace is stricter than an untrusted one: no language server or debug adapter starts
there at any level, and nothing else in the table is allowed. `:workspace-untrust` lifts the
exclusion.

Git features otherwise work in an untrusted workspace. Line ending and other built-in conversions
still apply.

Your own configuration applies everywhere. Debug adapters never start by themselves.

## Levels

`level` sets what is trusted in every workspace without asking:

| `level` | Trusted without a grant |
| --- | --- |
| `"servers"` (default) | Language servers and debug adapters. Their programs are the ones you installed, found on your `PATH` |
| `"none"` | Nothing |
| `"insecure"` | Everything, except excluded workspaces. No prompt and no mark |

With `"insecure"`, any repository that you open can run programs on your machine through its
configuration. Do not use it unless you trust every folder you work in.

To be asked nothing and grant trust by hand:

```toml
[editor.workspace-trust]
level = "none"
prompt = false
```

## Trusting folders by pattern

`trusted` lists glob patterns. A workspace whose path matches one is trusted for everything:

```toml
[editor.workspace-trust]
trusted = ["~/src/github.com/me/*"]
```

`~` and environment variables are expanded. A `*` also matches `/`, so this pattern covers every
folder below `me`, at any depth.

This is weaker than `:workspace-trust`. Changes to `.vortex/` are not detected, and a repository
that you later clone under a matching path is trusted too. `:workspace-exclude` still wins over a
pattern.

`[editor.workspace-trust]` is read from your own configuration only, never from a workspace's.

## Changes after you trust

Vortex records a checksum of every file under `.vortex/` when you trust a workspace, except the
[Folio documents](codex/folio-documents.md) in `.vortex/folios/`. If any of these files changes
afterwards, by a checkout or by your own edit, the workspace is stale: its local configuration is
not loaded, its saved macros are hidden and its git filters are not run. Language servers still
start. Vortex says so when you open a file:

```text
Workspace `.vortex/` config changed since `:workspace-trust`. Local config not loaded. Run
`:workspace-trust` to re-allow.
```

A Folio document configures nothing, and its commands run only when you press the key on them, so
documents can be added, edited and saved without affecting the trust.

Read the changes, then run `:workspace-trust` again. Saving or deleting a macro with Vortex's
commands does not make a trusted workspace stale.

Vortex checks the files when it first looks at a workspace, and again on `:config-reload`.

## The configuration that is loaded

The `.vortex/config.toml` and `.vortex/languages.toml` that Vortex loads are those of the workspace
of the folder it is working in, not of each file you open. `:workspace-trust` trusts the workspace
of the current file. See [Workspace
configuration](../reference/configuration.md#workspace-configuration).

## Where trust is kept

Each trusted or excluded workspace has one small file in `~/.local/share/vortex/workspace_trust/`,
named after a hash of its path. Moving a workspace therefore loses its trust. See
[Files](../reference/files.md#data-folder).

## Settings

[`[editor.workspace-trust]`](../reference/configuration.md#editorworkspace-trust) has `level`,
`prompt` and `trusted`.

## Limitations

- When Vortex starts in a stale workspace, the message about the changed files can be replaced at
  once by another one, and only `[⚠]` remains.
