# Progressive English → German Book Pipeline

This recipe defines the reusable workflow for turning any public-domain **Standard Ebooks** repository into a progressive English → German EPUB designed for vocabulary acquisition (starting around A1 with A2–B1 grammar familiarity, ending at 100% natural German) and formatted specifically for basic EPUB readers like the **BOOX Picco**.

## Directory Layout

Every book lives under `books/<slug>/`:

```text
books/<slug>/
├── source/                  # Unpacked Standard Ebooks repo (src/epub/text/chapter-*.xhtml)
├── work/
│   ├── book.json            # Parsed chapters, titles, clean paragraphs, word counts
│   ├── vocab_plan.json      # Master lemmatized vocabulary schedule (sticky-word ledger)
│   ├── prompts/             # Generated per-chapter briefs (only active words for that chapter)
│   │   └── chapter-01.md
│   └── chapters/            # Translated chapters (JSON + rendered Picco XHTML + validation report)
│       ├── chapter-01.json
│       ├── chapter-01.xhtml
│       └── chapter-01.report.json
└── dist/
    └── <slug>-de.epub       # Final BOOX Picco-compatible EPUB
```

## Step-by-Step Pipeline

All deterministic processing is handled by the Rust CLI (`cargo run -- ...`).

### 1. Ingest a Book (Standard Ebooks OR Any DRM-Free EPUB)

- **Standard Ebooks repository:** unpack into `books/<slug>/source/` and run:
  ```sh
  ./target/release/intercalat ingest --book books/<slug>
  ```
- **Any DRM-free `.epub`:** run:
  ```sh
  ./target/release/intercalat ingest-epub --epub path/to/book.epub --book books/<slug>
  ```

What `ingest` / `ingest-epub` does:
- Locates `content.opf` (via `META-INF/container.xml` for generic EPUBs) for title, author, raster cover (if any), and chapter `<spine>` order, automatically skipping front/back matter (`toc`, `copyright`, `halftitle`, `backmatter`).
- Parses every narrative chapter into structured blocks (`Paragraph`, `Separator`, `Blockquote`) while stripping publisher CSS bloat, pagebreak anchors, and invisible joiners (`U+2060`, `U+200A`) that cause line-wrap bugs on the BOOX Picco.
- Preserves original inline emphasis (`<em>`, `<strong>`) cleanly and computes per-chapter and book-wide word counts.

### 2. Analyze Vocabulary & Generate Master Schedule

```sh
./target/release/intercalat plan --book books/<slug> --seed data/a1_core_vocab.tsv --ramp gradual
# --ramp options: fast (Ch 2-4 Tier 2), gradual (Ch 2 to ~40% of book), slow (Ch 2 to ~55% of book)
```

What `plan` does:
- Lemmatizes and counts every word across all chapters of the book.
- Ranks lemmas by a blend of:
  1. **Core A1/A2 seed tier** (`data/a1_core_vocab.tsv`) — flipped immediately in Chapter 1–3 so momentum builds fast.
  2. **Book-wide frequency** — high-frequency nouns, verbs, adjectives, and adverbs appear earlier so every flipped word pays off repeatedly across the novel.
  3. **Chapter of first appearance** — a word is never scheduled earlier than the first chapter where it actually appears.
- Assigns each chapter a **phase** (`phase-1-weave`, `phase-2-clauses`, `phase-3-german`) and target German word percentage curve (from ~15–25% in Ch 1 after the two clean opening paragraphs up to 100% in the final chapter).
- Writes `work/vocab_plan.json`, locking the canonical English lemma → German mapping and `intro_chapter`.

> **Review checkpoint:** For a new book, quickly scan the top entries of `vocab_plan.json` (especially homonyms or book-specific proper nouns/slang) before launching chapter translation.

### 3. Generate Per-Chapter Briefs

```sh
./target/release/intercalat prompt --book books/<slug> --chapter 1
# or for a range / all chapters:
./target/release/intercalat prompt --book books/<slug> --all
```

What `prompt` does:
- Scans *only* the English source text of chapter $N$.
- Filters `vocab_plan.json` down to:
  - **Already Germanised (Sticky) Words** (`intro_chapter < N`) that actually appear in chapter $N$ (typically 100–350 words instead of the full multi-thousand-word ledger!).
  - **Newly Switched Words** (`intro_chapter == N`) to introduce in chapter $N$ (italicized on first appearance only).
- Emits `work/prompts/chapter-NN.md` containing the exact style rules for that chapter's phase, the filtered glossaries, and the numbered source paragraphs.

### 4. Translate Chapters (Flash Subagents / Swarm)

Follow `recipes/SWARM_PROTOCOL.md` and `recipes/TRANSLATION_STYLE.md`. Each chapter is translated by a fresh Flash subagent reading `work/prompts/chapter-NN.md` and writing `work/chapters/chapter-NN.json` (structured paragraphs + list of newly introduced German words/lemmas).

### 5. Validate & Compute Chapter Stats

```sh
./target/release/intercalat validate --book books/<slug> --chapter 1
```

What `validate` does:
- Checks paragraph count and structure match `book.json` 1:1 (no dropped or merged paragraphs).
- Checks **sticky-word regressions**: flags any English lemma with `intro_chapter <= N` that leaked back into English in chapter $N$ (except in Ch 1 paragraphs 1–2, which must stay 100% English).
- Checks **Picco XHTML safety**: valid XML, only allowed basic tags (`<em>`, `<strong>`), no orphan spaces inside `<em>` tags, no forbidden complex tags/entities.
- Computes objective chapter statistics:
  - New words switched to German in this chapter
  - Cumulative Germanised vocabulary so far
  - German word percentage in this chapter (token-based)
  - Current progression phase
- Renders `work/chapters/chapter-NN.xhtml` with the compact BOOX Picco-friendly end-of-chapter stats section appended.

### 6. Cover Art (Ask User for Style!)

Standard Ebooks repositories ship SVG covers (`cover.svg`), which basic embedded readers like the BOOX Picco do not render reliably. Before packaging the final EPUB:
1. Check `books/<slug>/source/src/epub/images/` for a usable raster cover (`.jpg` / `.png`).
2. If none exists (typical for Standard Ebooks), **ask the user what cover style they want** (e.g., classic vintage pulp/noir, minimalist typographic, woodcut/engraving, modernist paperback).
3. Generate a 2:3 vertical cover designed with high contrast (legible on a 3.97-inch grayscale e-ink screen), resize/convert it to a lightweight JPEG (~600×900, `< 150 KB`) at `books/<slug>/work/cover.jpg`, and pass `--cover books/<slug>/work/cover.jpg` to `build-epub`.

### 7. Build the BOOX Picco EPUB

```sh
./target/release/intercalat build-epub --book books/<slug> --cover books/<slug>/work/cover.jpg --output books/<slug>/dist/<slug>-de.epub
# Or build a preview subset of chapters (e.g., 1,2,3,14,27):
./target/release/intercalat build-epub --book books/<slug> --chapters 1,2,3,14,27 --cover books/<slug>/work/cover.jpg --output books/<slug>/dist/<slug>-preview.epub
```

Packages only the validated chapters (or requested subset) into a clean, minimal, BOOX Picco-ready EPUB file.
