# Releasing

This page says how Vortex is versioned and how a release is made.

## Version numbers

Vortex follows [semantic versioning](https://semver.org), starting at `0.1.0`. What counts is what a
user notices: keys, configuration and behaviour.

| Part | Raised when | Before `1.0.0` |
| --- | --- | --- |
| Major | A default key, a setting, a command or a file format that people rely on changes or goes away | The minor part is raised instead |
| Minor | Something is added: a feature, a setting, a command | The patch part is raised instead |
| Patch | Something is fixed, and nothing else that a user notices changes | The same |

Changes inside the code do not count, since the crates are not published for others to use.

The version is `workspace.package.version` in `Cargo.toml`. `vx --version` prints it with the commit
that the binary was built from.

## Making a release

1. Choose the version from the changes since the last tag:

   ```sh
   git log --oneline "$(git describe --tags --abbrev=0 --match '[0-9]*')..main"
   ```

   Before the first release there is no such tag: read the whole log.

2. Open a pull request that:
   - sets `workspace.package.version` in `Cargo.toml`, and runs `cargo check` so that `Cargo.lock`
     follows;
   - adds a `<release>` entry to `contrib/Vortex.appdata.xml`, with the version and the date.

3. Merge it when the [checks](contributing.md) pass.

4. Tag the merged commit on `main` with the version alone, such as `0.2.0`, and push the tag:

   ```sh
   git switch main && git pull
   git tag -s -a 0.2.0 -m "0.2.0"
   git push origin 0.2.0
   ```

5. Wait for the `Release` workflow. It builds and uploads the files, and creates the release on
   GitHub.

6. Edit the release: write what users should know, first what they have to change in their
   configuration or habits, then what is new, then what is fixed. Link to the pages of the
   documentation.

## What the workflow builds

`.github/workflows/release.yml` runs for a tag made of two or three numbers.

| File | For |
| --- | --- |
| `vortex-VERSION-x86_64-linux.tar.xz`, `vortex-VERSION-aarch64-linux.tar.xz` | Linux |
| `vortex-VERSION-x86_64-macos.tar.xz`, `vortex-VERSION-aarch64-macos.tar.xz` | macOS |
| `.deb` package | Debian and Ubuntu, x86-64 |
| `vortex-VERSION-source.tar.xz` | The source with the sources of the grammars |

Each archive holds `vx`, the `runtime` folder, the shell completions, the README and the license.
The files get an attestation of where they were built.

To try the workflow without releasing, push a branch named `patch/ci-release-NAME`, or open a pull
request that changes the workflow. The files are then kept with the run instead of being published.

`CHANGELOG.md` is the changelog of upstream Helix up to the commit that Vortex started from.
Releases of Vortex are described on their GitHub pages.
