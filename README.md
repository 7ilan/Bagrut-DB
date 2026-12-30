<p align="center"><img src="docs/images/hero.png" alt="Bagrut DB: every maths bagrut, your own test in minutes"></p>

<p align="center"><a href="https://github.com/7ilan/Bagrut-DB/releases/latest/download/Bagrut-DB-Setup.exe"><img src="docs/images/download.png" alt="Download for Windows" height="64"></a></p>
<p align="center"><a href="https://github.com/7ilan/Bagrut-DB/releases"><img src="https://img.shields.io/github/downloads/7ilan/Bagrut-DB/total?label=Downloads&color=0b6b50" alt="Downloads"></a> <a href="https://github.com/7ilan/Bagrut-DB/releases/latest"><img src="https://img.shields.io/github/v/release/7ilan/Bagrut-DB?label=Release&color=0b6b50" alt="Release"></a></p>

## Install

1. **[Download Bagrut-DB-Setup.exe](https://github.com/7ilan/Bagrut-DB/releases/latest/download/Bagrut-DB-Setup.exe)**
2. Open the file and follow the steps. That's it.

> [!NOTE]
> The installer is not signed, so Windows may say it protected your PC. Click **More info**, then **Run anyway**.
> Exams are downloaded from the Ministry of Education's site when you open them, so the first time needs internet.

## Find it. Pick it. Print it.

Bagrut DB puts 756 Israeli maths bagrut exams, 3, 4 and 5 units, in one table, and builds your own test out of their
questions. It is made for teachers and students, and the program is in Hebrew.

<p align="center"><img src="docs/images/show-search.png" alt="Search what's inside the question: type ellipse, and every exam that has one lights up"></p>
<p align="center">
  <img src="docs/images/show-add.png" width="49%" alt="One click and the question is in your test, with its drawing">
  <img src="docs/images/show-sheet.png" width="49%" alt="A real sheet, ready to print, with numbers, chapters and a line for the name">
</p>
<p align="center"><img src="docs/images/show-own.png" alt="Got your own exam? Add the PDF: the program finds the questions, and they join the rest"></p>
<p align="center">
  <img src="docs/images/show-table.png" width="49%" alt="2003 to today on one screen: 3, 4 and 5 units, with special sittings">
  <img src="docs/images/show-dark.png" width="49%" alt="Easy on the eyes after midnight: light, dark, and text up to 150%">
</p>

**Also inside:** a test built for you from the paper, topics and difficulty you choose · folders for questions you like ·
similar questions · your own answers and points · official answers for 323 exams · an answer page for your test · new exams and versions arrive by themselves ·
works offline with exams you have opened

<sub>The questions in these pictures were written for this page. They are not from a real exam.</sub>

<details>
<summary><b>Questions and answers</b></summary>

**Where are my tests saved?** On your PC only, in `%APPDATA%\Bagrut DB`. Exams you added yourself are in `%LOCALAPPDATA%\Bagrut DB\own`. To back everything up or move to another PC, use "גיבוי" in the settings.

**How do I update?** You don't have to. When there is a new version it is installed after you close the program, and new
exams appear in the table when the Ministry publishes them. You can switch this off in the settings. (From 1.1.0, install once by hand.)

**What does it connect to?** GitHub, for new versions, and the Ministry of Education's site, for exams. Nothing else, and
nothing about you or your tests is sent.

**How do I remove it?** Windows Settings → Apps → Bagrut DB → Uninstall. Your tests are kept.

**A tag is wrong. Can I fix it?** Yes, with "עריכת תגיות" under the question.

</details>

## Build it yourself

It is written in Rust with [Slint](https://slint.dev). See [docs/BUILDING.md](docs/BUILDING.md).

## Copyright

© 2026 [7ilan](https://github.com/7ilan). All rights reserved. The program is free to use; the code may be read but not
copied or republished. See [LICENSE](LICENSE).

The exams and official answers belong to the State of Israel, Ministry of Education. They are not in this repository or in
the installer. Bagrut DB is an independent project, not made or approved by the Ministry.

Libraries and fonts: [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).

<a href="https://slint.dev"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-dark.svg">
  <img src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-light.svg" alt="Made with Slint" height="60">
</picture></a>
