<p align="center"><img src="docs/images/hero.png" alt="Bagrut DB: every maths bagrut, your own test in minutes"></p>

<p align="center"><b>English</b> · <a href="README.he.md">עברית</a></p>

<p align="center"><a href="https://github.com/7ilan/Bagrut-DB/releases/latest/download/Bagrut-DB-Setup.exe"><img src="docs/images/download.png" alt="Download for Windows" height="64"></a></p>
<p align="center"><sub>Free · Windows 10 and 11 · 13 MB · no administrator password</sub></p>
<p align="center"><a href="https://github.com/7ilan/Bagrut-DB/releases"><img src="https://img.shields.io/github/downloads/7ilan/Bagrut-DB/total?label=Downloads&color=0b6b50" alt="Downloads"></a> <a href="https://github.com/7ilan/Bagrut-DB/releases/latest"><img src="https://img.shields.io/github/v/release/7ilan/Bagrut-DB?label=Release&color=0b6b50" alt="Release"></a></p>

## Install

1. **[Download Bagrut-DB-Setup.exe](https://github.com/7ilan/Bagrut-DB/releases/latest/download/Bagrut-DB-Setup.exe)**
2. Open the file and follow the steps. That's it.

> [!NOTE]
> The installer is not signed, so Windows may say it protected your PC. Click **More info**, then **Run anyway**.
> Exams are downloaded from the Ministry of Education's site when you open them, so the first time needs internet.

## What it does

Bagrut DB puts 756 Israeli maths bagrut exams (3, 4 and 5 units, 2003 to 2026) in one table, and lets you build your own
test out of their questions. The program is in Hebrew.

### All the exams in one table

Years down the side, papers across the top, and a colour for each level: blue for 5 units, orange for 4, plum for 3.
Zoom out to see everything at once. When the Ministry publishes a new exam, it appears here by itself.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/fit-dark.png">
  <img src="docs/images/fit-light.png" alt="The table of all the exams, zoomed to fit the window">
</picture>

### Search by what is in the question

Type "אליפסה" and every exam with an ellipse question lights up, even if the word itself is never written in it.
4,684 questions are tagged by topic and content.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/search-dark.png">
  <img src="docs/images/search-light.png" alt="Searching for ellipse questions">
</picture>

### Pick questions with a click

Every question sits in its own box, with its topics. Where the Ministry published answers, they are one click away.
In paper 571, the short questions of question 1 can be picked one by one from different exams; their letters follow by themselves.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/exam-dark.png">
  <img src="docs/images/exam-light.png" alt="An open exam with a button on each question">
</picture>

### Get a finished test

Questions line up in one style. Click any title to change it, drag to reorder, then save as PDF or print,
with a preview inside the program. One switch adds a last page with the official answers to the questions you picked.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/test-dark.png">
  <img src="docs/images/test-light.png" alt="The test page">
</picture>

<sub>The questions in these pictures were written for this page. They are not from a real exam.</sub>

### Add your own exams

Have a mock exam as a PDF? Add it, and the program finds the questions in it. Fix a box or draw one with the mouse, which
also works for scans. The questions then show up in the search and go into your tests like all the others.
Your files stay on your PC.

## Also inside

| | |
|---|---|
| **Light and dark** | Follows Windows, or choose yourself |
| **Bigger text** | Up to 150% for all buttons and menus |
| **Always up to date** | Looks for a new version every time you open it, and installs it when you close it. New exams arrive by themselves |
| **Works offline** | Exams you opened stay on your PC, or download them all in the settings |
| **Nothing gets lost** | Saves by itself, and Ctrl+Z undoes |
| **Official answers** | For 323 of the exams; most are final answers only |

<details>
<summary><b>Questions and answers</b></summary>

**Where are my tests saved?** On your PC only, in `%APPDATA%\Bagrut DB`. Copy that folder to back them up. Exams you added yourself are in `%LOCALAPPDATA%\Bagrut DB\own`.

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
