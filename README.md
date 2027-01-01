# intercalat

> *Catalan: interleaved / interspersed.*

Turn any English book (Standard Ebooks repo or DRM-free `.epub`) into a **progressive English → German EPUB** for vocabulary immersion: clean English for the opening two paragraphs, ramping steadily through German vocabulary and grammar until the final chapter is 100% natural German — formatted specifically for basic e-ink readers like the **BOOX Picco**.

Each chapter appends compact progress stats (German %, newly flipped words, cumulative vocabulary, and an in-context end-of-chapter glossary like `der Schritt (ladder step)` while keeping the prose itself free of inline translations).

## Quickstart

Build the zero-dependency Rust CLI:

```sh
cargo build --release
```

1. **Ingest a book** (either a Standard Ebooks checkout or any DRM-free EPUB):
   ```sh
   ./target/release/intercalat ingest --book books/red-harvest
   # or:
   ./target/release/intercalat ingest-epub --epub path/to/book.epub --book books/my-book
   ```
2. **Generate the master vocabulary schedule:**
   ```sh
   ./target/release/intercalat plan --book books/my-book --seed data/a1_core_vocab.tsv --ramp gradual
   ```
3. **Translate chapters strictly sequentially** using `workflows/translate_book.py` (fresh Flash agent per chapter → `validate` → `sync-ledger` → next chapter's prompt).
4. **Build the EPUB** (auto-run at the end of the workflow, or manually):
   ```sh
   ./target/release/intercalat build-epub --book books/my-book --cover books/my-book/work/cover.jpg --output books/my-book/dist/my-book-de.epub
   ```

## Design & Technical Decisions

- **Zero-dependency Rust CLI (`src/`):** Pure `std` Rust (custom JSON parser, XHTML sanitizer, English lemmatizer, sticky-word validator, and EPUB/ZIP writer). Compiles in ~1.5s offline inside restricted sandboxes with no crate fetching or external build dependencies.
- **Deterministic ledger + filtered per-chapter briefs:** Handing an LLM a growing 2,000-word glossary causes silent drift and regressions. Instead, `plan` lemmatizes the whole book up front, detects proper nouns, and schedules every lemma to a specific `intro_chapter` (skipping rare early-chapter hapax words instead of forcing them into Chapter 1). Before each chapter, `prompt` filters the ledger down to only the ~100–350 sticky and new words actually present in that chapter.
- **Strict sequential sync (`validate` → `sync-ledger`):** Core A1/A2 vocabulary (`data/a1_core_vocab.tsv`) is pre-locked; book-specific Tier 3 words are chosen in narrative context on their introduction chapter, then locked into `vocab_plan.json` before generating chapter *N*+1's prompt. Translator agents run as strict black-box workers (reading only the style recipe and their chapter prompt).
- **Three-phase linguistic ramp (for A1 vocab / rusty A2–B1 grammar):**
  - *Phase 1 (Weave):* English syntax with German nouns (always flipping articles/possessives for passive gender learning), adjectives, and adverbs; newly switched words are `<em>italicized</em>` on first appearance only, with no inline translations.
  - *Staged preposition load:* Brand-new italicized nouns keep their English preposition (`to <em>einem Haus</em>`) to avoid double cognitive load; already-sticky nouns flip common prepositions along with them (`zu dem Haus`, `vor der Tür`).
  - *Phase 2–3 (Clauses → Prose):* Personal pronouns (`ich/er/sie/wir`) flip early alongside core verbs, shifting into German V2/verb-final word order before reaching 100% idiomatic German by the final chapter. `--ramp fast|gradual|slow` tunes how wide Tier 2 spreads.
- **BOOX Picco basic EPUB 2.0 + stored ZIP:** The BOOX Picco is a 3.97" non-Android micro e-reader. Output EPUBs use strict EPUB 2.0 + `toc.ncx` + minimal CSS, whitelist only basic tags (`<p>`, `<em>`, `<strong>`, `<ul>`, `<hr/>`, `<blockquote>` — no tables, SVGs, web fonts, or popup footnotes), strip Standard Ebooks invisible joiners (`U+2060`, `U+200A`) to prevent orphan-punctuation wrapping bugs, embed lightweight raster JPEG covers (`<meta name="cover">`), and pack entries as uncompressed Method 0 ZIP (`mimetype` first) for instant parsing on low-power hardware.

## Repo Layout

```text
src/                  Zero-dependency Rust CLI (`intercalat`)
data/                 Curated A1/A2 core vocabulary seed (`a1_core_vocab.tsv`)
recipes/              Written pipeline, linguistic style, Picco EPUB, and swarm specs
workflows/            Reusable strict-sequential agent workflow (`translate_book.py`)
books/                (gitignored) Per-book sources, work artifacts, and output EPUBs
```

See [recipes/BOOK_PIPELINE.md](recipes/BOOK_PIPELINE.md), [recipes/TRANSLATION_STYLE.md](recipes/TRANSLATION_STYLE.md), [recipes/PICCO_EPUB_SPEC.md](recipes/PICCO_EPUB_SPEC.md), and [recipes/SWARM_PROTOCOL.md](recipes/SWARM_PROTOCOL.md) for the full specs.
