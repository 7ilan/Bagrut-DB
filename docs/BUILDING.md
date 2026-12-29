# Building Bagrut DB

## Where things are

| What | Where |
|---|---|
| Your tests, your tag changes, settings | `%APPDATA%\Bagrut DB`. Copy this folder to back them up. |
| Exam and solution PDFs | `data/pdf` and `data/solutions` in this folder. The program finds them as long as it is somewhere inside this folder. |
| PDFs it downloads by itself | `%LOCALAPPDATA%\Bagrut DB` |

If you move only the exe elsewhere, it still works: it downloads each exam from the Ministry's site when you open it,
or all of them from the settings screen.

## Build it

Needs Rust (MSVC) and the Visual Studio Build Tools.

```sh
cargo build --release
mkdir -p dist && cp target/release/bagrut-db.exe dist/
cargo test
```

### Make the installer

Needs [Inno Setup 6](https://jrsoftware.org/isinfo.php). It packs `dist/bagrut-db.exe` and takes its version from it
(`version` in `Cargo.toml`):

```sh
"$LOCALAPPDATA/Programs/Inno Setup 6/ISCC.exe" installer/bagrut-db.iss
```

The installer is `dist/Bagrut-DB-Setup.exe`. It installs for the current user, without an administrator password. The exam PDFs are not inside. Uninstalling keeps your
tests and settings and asks about the downloaded exams.

## Release a new version

Installed copies look at the latest GitHub release at every start and then every six hours, download its installer in the background, and install it
after the user closes the program. So that a release reaches them:

1. Raise `version` in `Cargo.toml`: three numbers, higher than before.
2. Add an entry at the top of `data/changelog.json` with the same version. A test fails without it.
3. Build the exe and the installer, and run the tests.
4. Publish a GitHub release with the tag `v` + version, for example `v1.2.0`, not as a draft or pre-release and marked as the
   latest, with the installer as an asset named exactly `Bagrut-DB-Setup.exe`.
5. Then run `python tools/release_file.py VERSION` and push `data/release.json` to `main`. GitHub's API answers a network only 60 times
   an hour; after that the program reads this file. If it is old, nothing breaks, but such a network hears of the version later.

The program refuses an installer whose size or SHA-256 differs from what GitHub's API states, and versions that are not
newer. An installer that fails is tried four times. Never change `Id` in `installer/bagrut-db.iss`. Version 1.1.0 and older do not
update themselves: their users install once more by hand.

Exams that come out between releases are found by the program itself. When they are added to `data/`, the entries of a
release replace those that the program made.

To test all this without the internet: `tools/update_server.py` and "Updates" in `crates/bagr-app/README.md`.

## Get the PDFs again

They are not in git. Either use the settings screen of the program, or, with Python 3 (`pip install pypdfium2`):

```sh
python -I tools/fetch.py
python -I tools/fetch_solutions.py
```

## After changing libraries

`python -I tools/licenses.py` rewrites `THIRD-PARTY-LICENSES.txt`. Keep the Slint badge in the settings screen, which its
licence asks for, and never put exam PDFs or pictures of their questions in git or in the installer.

More: `docs/design.md`, `docs/PLAN.md` (file formats), `crates/*/README.md`, `tools/*/`.
