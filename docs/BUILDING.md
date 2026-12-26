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
