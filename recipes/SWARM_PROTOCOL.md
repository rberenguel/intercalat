# Agent & Swarm Execution Protocol

This protocol lets any fresh coordinator agent or agent swarm process a book in `books/<slug>/` cleanly using **Gemini Flash** subagents for chapter translation while the Rust CLI enforces vocabulary consistency, formatting, and statistics deterministically.

---

## Execution Mode: Strict Sequential (Chapter-by-Chapter)

For full books, we run **strictly sequentially** from Chapter 1 through Chapter $N$:
1. `intercalat plan` pre-computes the entire book's progression schedule (`intro_chapter` for every lemma) in `books/<slug>/work/vocab_plan.json`, with core A1/A2 words pre-populated from `data/a1_core_vocab.tsv`.
2. Each chapter $N$ is translated by a **fresh Flash subagent** using a prompt freshly generated right before that chapter (`intercalat prompt --book books/<slug> --chapter N`).
3. Immediately after Chapter $N$ validates cleanly (`intercalat validate`), we run `intercalat sync-ledger` to lock every new German word chosen in Chapter $N$ permanently into `vocab_plan.json`.
4. Only *then* do we generate the prompt for Chapter $N+1$ (`intercalat prompt --chapter N+1`), guaranteeing that every sticky word — including book-specific Tier 3 vocabulary and idioms — carries over with 100% consistency from Chapter $N$ to Chapter $N+1$.

*(Each subagent still only sees the ~100–350 active sticky words that actually appear in its chapter, keeping context lean and accurate even at Chapter 25.)*

---

## Automated Sequential Workflow Script

Once `ingest`, `plan`, and the cover image are ready, a single reusable workflow script runs the entire strict-sequential loop (`prompt N` → fresh Flash translator → `validate N` → `sync-ledger` → `build-epub` + ZIP/XML verification) with automatic resume support:

- Script: `workflows/translate_book.py` (invoke via `run_workflow` with `Args: {"book_dir": "books/<slug>", "cover": "books/<slug>/work/cover.jpg", "output": "books/<slug>/dist/<slug>-de.epub", "resume": true}`).

## Coordinator Workflow

### Phase A — One-Time Book Setup
1. Fetch the Standard Ebooks source into `books/<slug>/source/`.
2. Build the Rust CLI (`cargo build --release`) and run:
   ```sh
   ./target/release/intercalat ingest --book books/<slug>
   ./target/release/intercalat plan --book books/<slug> --seed data/a1_core_vocab.tsv
   ```
3. Inspect `books/<slug>/work/vocab_plan.json` summary (chapter curve, phase boundaries, top homonyms).

### Phase B — Strict Sequential Chapter Loop (`N = 1 .. total_chapters`)

For each chapter `N` in order (`1`, then `2`, then `3`, ...):
1. Generate Chapter `N`'s fresh prompt (pulling all locked sticky words from Chapters `1..N-1`):
   ```sh
   ./target/release/intercalat prompt --book books/<slug> --chapter N
   ```
2. Invoke a **fresh subagent** (Model: `flash`, Role: `Chapter NN Translator`, Type: `self`) with this concise brief:
   - **Strict scope:** Only read `recipes/TRANSLATION_STYLE.md` and `books/<slug>/work/prompts/chapter-NN.md`. Treat `./target/release/intercalat` as a black-box CLI — **NEVER** read `src/`, `vocab_plan.json`, `book.json`, or other chapter files.
   - Translate the chapter following the exact phase, sticky-word list, and new-word list in the prompt.
   - Write the result to `books/<slug>/work/chapters/chapter-NN.json` using the exact JSON schema specified in the prompt.
   - Run `./target/release/intercalat validate --book books/<slug> --chapter N` and fix any reported errors or genuine sticky-word regressions until validation passes cleanly (do not inspect validator source code).
   - Reply with the validation stats summary (new words, German %, any homonym/slang notes).
3. **Lock Chapter `N`'s newly introduced German mappings into the master ledger** before generating Chapter `N+1`:
   ```sh
   ./target/release/intercalat sync-ledger --book books/<slug>
   ```
4. Move on to Chapter `N+1`.

### Phase C — Cover Art, Package & Verify EPUB
1. Check `books/<slug>/source/src/epub/images/` for a usable raster cover (`.jpg` / `.png`). If only an SVG exists, ask the user for their preferred cover style, generate a 2:3 high-contrast cover image, and convert/resize to a lightweight JPEG (~600×900, `< 150 KB`) at `books/<slug>/work/cover.jpg`.
2. Run:
   ```sh
   ./target/release/intercalat build-epub --book books/<slug> --cover books/<slug>/work/cover.jpg --output books/<slug>/dist/<slug>-de.epub
   ```
3. Verify the output ZIP structure (`mimetype` uncompressed first, valid XML in all XHTML/OPF/NCX files) and inspect the rendered stats table across chapters.

---

## Chapter Translation JSON Schema (`work/chapters/chapter-NN.json`)

Every Flash subagent outputs a single JSON file matching this schema:

```json
{
  "chapter": 1,
  "title_de": "I: A Woman in Green and a Man in Gray",
  "blocks": [
    {
      "index": 0,
      "kind": "paragraph",
      "html": "I first heard Personville called..."
    },
    {
      "index": 34,
      "kind": "separator",
      "html": ""
    }
  ],
  "introduced_words": [
    {
      "en_lemma": "step",
      "de_display": "die Stufe",
      "de_forms": ["Stufe", "Stufen"],
      "context_gloss": "stair / ladder step"
    }
  ],
  "notes": "Optional short note on tricky idioms or homonyms."
}
```

### Rules for `html` inside each block
- Plain UTF-8 text containing **only** optional `<em>...</em>` and `<strong>...</strong>` tags (no outer `<p>` wrapper; the Rust renderer wraps each block cleanly).
- Escape literal `&` as `&amp;`, `<` as `&lt;`, `>` as `&gt;` (outside `<em>`/`<strong>` tags).
- `blocks.len()` and every `block.kind` MUST match the source chapter in `work/prompts/chapter-NN.md` 1:1.
