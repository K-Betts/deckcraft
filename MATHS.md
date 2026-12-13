# DeckCraft maths edition — plan and status

A free, Mac-first PowerPoint alternative for maths teachers, forked from DeckCraft (MIT or
Apache-2.0). Later, the same for Word (WordCraft) and Excel (GridCraft). Owner: the repository owner
(GitHub `K-Betts`).

**Success test:** a deck opened and saved by this app opens in PowerPoint with the same fonts,
layout and equations as the original.

Test material lives outside the repo (the owner's `test-decks` folder). It is never edited and never
committed.

---

## Phases (rebuilt 2026-10-24, revised 2026-10-25)

Rebuilt from an audit of what exists. The phase table was written for the owner's own use; since
2026-11-27 next term's users are the maths department (see the audit section). The original phase tables are summarised under "Done so far"; their
detail is in the [status log](docs/maths-history.md).

**Decision 2026-10-25: the app stays called DeckCraft.** The EduDeck rebrand is cancelled. Its
code commits (stages 1–12, `d90694c` to `2f813ad`) were undone in `39cad33`; the history is kept.
The rebrand plan (`PLAN-rebrand-full.md`) was moved to the archive folder outside the repo; it is still in git history.

| Phase | Work | Done when | State |
| --- | --- | --- | --- |
| E1. Rebrand, part 1 | Cancelled on 2026-10-25 (staying DeckCraft). | | Cancelled |
| E2. Rebrand, part 2 | Cancelled on 2026-10-25 (staying DeckCraft). | | Cancelled |
| E3. PowerPoint fidelity | Run `deckcraft-cli fidelity` on more of the owner's real decks (copies only); fix each difference or list it as a known gap. Old Phase 2. | Every deck in the test folder has a difference report; each difference is fixed or listed; the owner confirms in PowerPoint. | Tool built; not run on more decks |
| E4. iPad and touch | Touch maps to pointer events; Apple Pencil draws on the slide; palm wipe checked on real hardware. Old W2. | The owner draws on the iPad (web app) with Pencil and fingers during a lesson. | Partly built, unchecked on hardware |
| E5. Live projection | Presenter URL (editable) and viewer URL (read-only live view) through a tiny stateless relay; no slide content stored or logged. Old W3. | The owner edits on the iPad and the board shows the change in real time. | Not started |
| Later | Editable number lines and coordinate grids as slide shapes (done, `feat/number-lines-and-grids`); high-contrast projector mode; colour-blind palettes (rest of old Phase 3). | | Partly done. Projector contrast and colour-blind palettes and pens: PR `feat/projector-contrast-palettes` (2026-12-11; owner to check on a real projector) |
| Later | Sharing with colleagues: signed, notarised `.dmg` (Apple Developer account), app sandbox, `cargo audit`, privacy statement (rest of old Phase 4). | | Not started |
| Later | Word and Excel: fork WordCraft and GridCraft, repeat E1–E3 for `.docx` and `.xlsx` (old Phase 5). | | Not started |

**Done so far (old phases):** baseline build (0); the real deck's equations and notes (1); web build
in the browser (W1); installable, offline web app (W4); Teacher Mode with maths tools; Get Ready
starters (about 3,700 question templates, Years 7 to 11, curriculum mode); equation dialog with a
live preview; Reveal Step by Step; Exam Question slides; local Mac install and in-app updates.

---

## Audit, 2026-11-27: proposed next direction

The owner's answers: the users for next term are **the maths department**, and what has stopped real
use is **files looking wrong** and **crashes or bugs**. The web app has been
confirmed to work on a school laptop. The order below is a proposal until the owner agrees it.

1. **Stop the known crash.** PR #97 (Save As on macOS) is merged and the Mac app was rebuilt with it on 27 November.
   Not yet tried by hand.
2. **Make delivery work.** GitHub Actions refuses to run on this fork, so merges publish nothing.
   Until that is fixed, publish by hand and check what version teachers actually get.
3. **Protect what teachers type.** Back up the private server's data before inviting colleagues.
4. **Narrow what colleagues are asked to do.** Web app: make a Get Ready or exam slide, download
   it, open it in PowerPoint. Not yet: editing the department's existing decks.
5. **Branding.** Decided 27 November: keep the ArtCraft branding for now.
6. **Prove it on school machines.** Open those files in PowerPoint on Windows, then one colleague
   for two weeks, with each failure written down. Fix only those.
7. **Fidelity (E3)** on copies of real decks, run locally, reporting counts only. Running the same
   decks through this build and an upstream build also informs the open `craft-pptx` decision.

Paused until the pilot ends: new features, iPad (E4), live projection (E5), Word and Excel, and a
paid Apple account. Upstream merges continue (many are PowerPoint fidelity fixes), but not in the
two weeks before the pilot starts.

---

## Platform targets

| Platform | Build target | Status |
| --- | --- | --- |
| Mac | Native egui app | Local build and install: `packaging/macos/install-local.sh`. |
| Windows | Native egui app (`x86_64-pc-windows-gnu`) | Build: `packaging/windows/build-windows.sh`. Cross-compiling from Mac requires the MinGW-w64 toolchain. |
| Web | WASM (`wasm32-unknown-unknown`) | `packaging/web/package.sh`; browser startup verified, see W1 above. |
| iOS | TBD | No build target or supported workflow yet. |
| Chrome OS | Web build | Use the WASM build in Chrome. |

---

## Security posture (school context)

The security notes for the school context are in [docs/security.md](docs/security.md).

---

## Status

Full status log, one row per landed task: [docs/maths-history.md](docs/maths-history.md) (search it; do not read it whole).

- Teacher Mode with maths tools, and Get Ready starters (about 3,700 question templates, Years 7 to 11, in curriculum mode).
- Equations keep their size, font and colour, and survive a save: a real 54-slide deck came back with all 275 equations unchanged (2026-10-16).
- Equation dialog with a live preview, and Reveal Step by Step.
- Three question entries on Insert (Maths pack): Get Ready Starter, Practice Questions, Exam Questions; see "Three question entries" below.
- Web build runs in the browser and installs as an offline web app; a private copy runs on a Raspberry Pi behind a staff password.
- Local Mac install (`packaging/macos/install-local.sh`) with in-app updates.
- Questions from the Y11 revision hub (2026-12-09/10, branch `feat/hub-question-banks`): baked into
  a private build, the hub's checked GCSE practice recipes and its exam bank are the only
  questions offered (since 2026-12-12); see "Revision hub question banks" below.

## Revision hub question banks (owner's direction 2026-12-10; first built unattended 2026-12-09)

Owner, after trying the demo: exam questions only from the revision hub, tagged by skill not year,
and all questions baked into the app.

- **Importer, local only.** `tools/hub-import/hub_import.py` reads revision-site's recipes that
  passed its maths check (pass or warn, GCSE only: the hub's `quizexp.py` gate) and its exam bank
  (`content/bank/exam.json` and pictures), and writes DeckCraft's formats to
  `~/Library/Application Support/DeckCraft/hub/`. It refuses to write inside a git repository and
  prints counts only. It is now only a build step: the app no longer runs it.
- **Baked in at build time.** `DECKCRAFT_HUB_BANK=<importer output>` makes `apps/deckcraft/build_hub.rs`
  pack the practice bank, the exam questions and every exam picture into the Mac binary (and
  `apps/deckcraft-web/build.rs` the JSON into a private web build; the pictures go beside the private
  site). `packaging/macos/install-local.sh` and `update-local.sh` set it by default
  (`packaging/macos/hub-bank.sh`; importer run first if the folder is empty; `DECKCRAFT_HUB_BANK=none`
  to leave out). Unset, as in CI and every public build, the app has the built-in practice
  questions and no exam questions, and says so.
- **Exam questions = hub only, by strand and skill.** Removed: the Question Library's folder
  chooser and "Use my own folder", reading any curriculum-library exam folder, the year-sat filter,
  and Exam Question's exam-style questions generated from the (year-tagged) practice bank. Exam
  Question now offers the hub's questions by strand, skill and tier (or a blank one to type into);
  the Question Library browses them by strand, skill, tier, paper and marks. The slide footer still
  names the paper (series and year), as attribution.
- **Removed run-time switches:** Re-import, Use built-in questions, Use revision hub questions
  (and `bank.hubImport`, `bank.useBuiltIn`, `app.reimportQuestions`, `app.useHubQuestions`,
  `app.useBuiltInQuestions`). Built-in practice templates for Years 7 to 9 stayed until 2026-12-12.
- **Updates.** A baked copy never installs a published update (which has no hub questions): the
  Update dialog explains and points to `update-local.sh`; checking still works. Owner to decide if
  baked copies should instead update from a private source.
- **Never public.** `check-public.sh` (now also run on the `.app` by `package.sh` when not baking)
  fails on the importer's format mark, which every bake carries; `package.sh` refuses
  `DECKCRAFT_HUB_BANK` in CI, `nightly.sh` and the public web `package.sh` refuse it outright.
- **Incoming exam recipes** (`exam-bank-incoming/*.zip`) are only counted; none is used.
- **Open for the owner:** Key Stage 3 recipes from the hub; checking the incoming exam recipes; the
  screens and a real baked build have not been looked at on the Mac (binary grows by about 200 MB
  of exam pictures).

## Three question entries (owner, 2026-12-12)

Owner: "use the questions and exam questions from the revision site only"; the public site is of no
interest. A scheme of work is to follow.

- **Insert** shows Get Ready Starter, Practice Questions and Exam Questions. Practice Questions is
  the old Questions dialog (with skill browsing, Exam style and One worked example). Exam Questions
  is the old Question Library with "Insert a random match"; the blank-to-type-into mode is no longer
  offered (`slide.examQuestion` stays for scripts).
- **A build with the hub offers no built-in question**, Get Ready included. The hub has nothing for
  Years 7 to 9 yet, so those years have no questions. The built-in bank is still in the code and is
  what a build without the hub (CI, the public site) uses.
- **By skill, not year group** (owner: "they should just be by skill"): no year buttons or year
  labels when choosing questions; lists are by skill name. A skill the hub has in both Foundation and
  Higher is one skill (`hub_bank::one_entry_per_skill`). Year data stays in banks and slides.
  "From what I just taught" still needs a year, because the curriculum file is organised by year;
  a hub build opens Get Ready on "Choose each question" unless the teacher has picked otherwise.
  A scheme of work is to come.
- **Lost, for the owner to veto:** 13 to 16 questions on one slide (a set holds 12), and
  "+5 questions" in the show for new slides (old practice slides keep it).
- **Not decided:** whether questions added on the Pi's `/bank/` page or in Manage Questions should
  still be offered. They are, for now.

## Question sets: decisions taken while unattended (2026-12-10, owner to confirm)

Owner asked for a way to choose practice and exam questions "where i could click reroll and then
have a new set of similar questions" (branch `feat/question-set-reroll`).

- **One skill per set**, at one level (Support, Core, Stretch; Exam style when the skill has it),
  4 to 12 questions (default 12), lettered a), b)… down each column. Columns: auto (by count and
  length) or 1–3. Title defaults to the skill's name and follows a skill change unless typed.
- **Answers** are always in the speaker notes; an answers slide after the set is optional (off by
  default).
- **Reroll keeps the boxes**: new text goes into the boxes already on the slide, so a teacher's moves
  stay; a new count, columns or title redraws the slide.
- **Only template questions** (new numbers each time) and none that need a figure can be in a set.
- **Exam questions**: the pane's Another question keeps the slide's strand, skill and tier.
- **Practice Questions and Exam Question dialogs** were folded into three entries on 2026-12-12 (above).
- **v2 (owner's flow):** Insert › Questions is a type-a-skill dialog (default 8 questions). Each
  answer is on the slide after its question and appears on a click; the old answers slide stays as
  an option in the pane. The slide's Reroll button shows while editing, and in the show when the
  pointer moves (like the practice bar), so it does not sit on the board all lesson. A statement
  answer ("x = 3") stands apart from its question; a sum's answer follows "= ".

## Teacher Mode on the web: decisions taken while unattended (2026-12-11, owner to confirm)

Owner reported on the web app: missing maths tools, a side panel that covered the screen and would
not close, and pen strokes far too thick on the 100-inch TV (branch `fix/web-teacher-mode`).

- **Every maths tool is on to begin with**, on the Mac and the web (it was Ruler and Number line).
  A browser that saved that old two-tool list without anyone choosing it gets every tool; a list a
  teacher chose is kept.
- **Pens are thinner: 1, 1.75 and 3 points on a 540-point slide** (Thin, Medium, Thick; Medium was
  3.3). Ink was already sized by the slide, not the screen's pixels (measured: the same share of the
  slide at 1920×1080 and 3840×2160), so the fix is the widths. Medium is about 4 mm on a 100-inch
  board. Ink saved before keeps its width.
- **A tap on the board puts the maths tools chooser away** and does nothing else (no ink, no page
  turn). Choose tools is three across, and the chooser opens clear of the toolbar's tab.

## Tidy writing: decisions still open (owner)

Teacher Mode can turn trained handwriting into typed text (button in the pen's choices). Not yet
tried with real finger writing. To decide after trying it:

- **Button or automatic?** It is a button only. "Tidy as I write" (after a pause) was left out: a
  pause comes mid-sum as easily as at the end.
- **How much maths layout next?** Powers, fractions and roots stay as ink. Which first, if any?
- **Erasing typed text** removes the whole line, with either eraser. Is rubbing out single
  characters needed?
- **One Undo takes back one whole press**, however many lines it made.
- **A line written in two colours stays as ink**, so the colour is not lost.

## Equations inside a line: decisions taken while unattended (2026-12-09, owner to confirm)

Insert ▸ Equation while typing puts the equation in the line at the caret (branch `feat/inline-equations`).

- **Inline or display in the file.** An equation among words is saved as an inline equation
  (`m:oMath`); one alone on its line as a display equation (`m:oMathPara`, centred), as PowerPoint
  does. Typed maths (`x^2 `) now follows the same rule (it was always display before).
- **Typing next to a display equation later** leaves it a display equation in the file. Only
  PowerPoint can say whether that matters.
- **Inline fractions are drawn full size** here. PowerPoint may set them smaller in a line; check
  `~/Projects/personal/deckcraft/out/inline-eq/inline-eq-test.pptx` in PowerPoint.

## Known gaps

- The fidelity report has not yet been run on additional real decks from the owner's private test
  corpus; it compares imported models, not rendered pixels.
- STIX Two Math isn't bundled yet: macOS has it installed, other systems may not. Bundling it means
  adding it to a fork of `storytold/craft-fonts` (fonts never live in this repo, AGENTS.md §1.3).
- **Tests in a worktree need craft-fonts (environment, not code).** `.cargo/config.toml` points
  `CRAFT_FONTS_DIR` at `../craft-fonts` relative to the checkout. GitHub CI checks craft-fonts out
  there; a worktree under `.claude/worktrees/` does not have it, so the build only warns and about
  37 ui-egui tests panic on symbols the bundled fonts carry (`No glyph for "✕"`, `"⌘"`). Fixed on
  this Mac with a link `.claude/worktrees/craft-fonts -> ../../../craft-fonts` (2026-12-09);
  see CLAUDE.md. After adding the link, `cargo clean -p deckcraft-fonts` (cargo keeps the old build).
- **Local Mac builds stop without craft-fonts** (2026-12-12). `install-local.sh` and
  `update-local.sh` find the checkout beside the main one (or `CRAFT_FONTS_DIR`) and refuse to
  build an app without its fonts. Owner to decide if they should only warn instead.
- `tests::ctrl_word_keys_edit_text` (upstream test) fails on a Mac only: the test presses
  `Modifiers::COMMAND`, which egui reads as Cmd on a Mac, so with PC keys the caret goes to the
  line start instead of moving by word. It passes on GitHub's Linux CI. Not fixed.
