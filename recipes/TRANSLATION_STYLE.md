# Linguistic & Translation Style Recipe (English → German)

Target reader profile: **~A1 active vocabulary, rusty A2–B1 grammar foundation**. The reader understands German sentence structure, cases, and verb conjugation well enough, and wants rapid, enjoyable vocabulary immersion inside a gripping novel.

---

## 1. Opening Onboarding Rule (Chapter 1)

- **Paragraphs 1 and 2 of Chapter 1 MUST remain 100% clean, unmodified English.**
- Starting at **Paragraph 3 of Chapter 1**, ramp quickly into core A1 vocabulary (common nouns with articles, basic verbs, adjectives, pronouns, conjunctions like *und, aber, nicht, mit*).
- Chapter 1 should immediately feel noticeably bilingual (~15–25% German tokens overall) without losing narrative flow.

---

## 2. The Sticky-Word Invariant

- **Once an English word/sense is switched to German, it stays German forever** across the rest of that chapter and all subsequent chapters.
- Respect **word sense** for homonyms:
  - *shot* (noun: *der Schuss*) ≠ *shot* (verb past of *shoot*: *schoss*).
  - *bar* (pub: *die Bar* / *die Kneipe*) ≠ *bar* (metal rod: *die Stange*).
  - *right* (correct: *richtig*) ≠ *right* (direction: *rechts*) ≠ *right* (entitlement: *das Recht*).
  - *well* (discourse marker: *nun / na ja*) ≠ *well* (healthy/good: *gut*).
- Use the canonical German translation from `vocab_plan.json` for sticky words so the reader sees consistent vocabulary repetition (inflected naturally for German case, number, and tense).

---

## 3. Marking Newly Switched Words (No Inline Translations)

- When a **newly introduced** German word or noun phrase appears for the **very first time** in the chapter where it is introduced, wrap it in `<em>...</em>` (italics).
  - Example: `I went to <em>das Haus</em>` or `He pulled out <em>eine Waffe</em>.`
- **Never add inline English translations** (no `(gun)`, no footnotes, no brackets). The reader wants immersion and italics-only marking.
- **Second and subsequent occurrences** of that same word in the same chapter — and **all occurrences in later chapters** — MUST be **plain, unitalicized text** (no `<em>`).
- Keep punctuation *outside* `<em>...</em>` with no stray spaces inside tags (`<em>die Waffe</em>.` — never `<em>die Waffe </em>.`).
- Note: Original book italics (e.g., newspaper names like *Herald* or emphasized spoken words like *What?*) can remain italicized, or use plain text if ambiguous.

---

## 4. Articles, Pronouns & Prepositions

### Always Flip Articles & Possessives with Nouns
- Whenever a noun is switched to German, **always flip its article or possessive determiner into German** with the proper gender and case:
  - `the city` → `die Stadt`
  - `a woman` → `eine Frau`
  - `my husband` → `mein Ehemann`
  - `her blue eyes` → `ihre blauen Augen`
- Capitalize all German nouns strictly according to German orthography (`Mann`, `Stadt`, `Haus`, `Waffe`).
- **Never attach English `'s` onto a German noun** (avoid `of der Stadt’s` — write `der Stadt` or `von der Stadt`).

### Flip Personal Pronouns Early (Chapter 2+)
- Starting in **Chapter 2** (right alongside core verbs like *sagen, fragen, gehen, kommen*), flip personal pronouns into German (`ich/mich/mir`, `du/Sie`, `er/ihn/ihm`, `sie/ihr`, `es`, `wir/uns`) whenever they pair with German verbs or clauses, so Phase 2 never produces awkward hybrids like `I sagte` or `he blieb`.

### Staged Preposition Load (Avoid Preposition + Brand-New Noun Overload)
- When a noun is **brand new** (italicized on its very first appearance), **keep the English preposition** unless that preposition is already a sticky word (`mit`, `ohne`):
  - First appearance: `brought me to <em>einem Haus</em>` (focus stays on the new noun + article/case).
- Once a noun is **already sticky/known** (subsequent occurrences and later chapters), **flip common German prepositions along with the noun phrase** (`zu dem Haus`, `vor der Tür`, `auf der Straße`, `aus dem Zimmer`, `in der Stadt`) to build preposition + case mileage naturally without cognitive overload.

---

## 5. Three-Phase Progression Curve

Because word-by-word swapping breaks down once ~45–55% of words are German (especially with German V2 word order, separable verbs, and subordinate clauses), every book progresses through three overlapping phases:

### Phase 1 — Word & Noun-Phrase Weave (Chapters 1 to ~30% of book)
- **Target German density:** ~18% in Ch 1 → ~45% by end of Phase 1.
- **Syntax:** Primarily English sentence structure, with German noun phrases (`die alte Stadt`), adjectives (`hässlich`, `klein`, `rot`), adverbs (`jetzt`, `immer`, `hier`), simple conjunctions/prepositions (`und`, `aber`, `mit`, `in der`), and straightforward verbs.
- **Avoid yet:** Clunky split separable verbs inside English syntax (e.g., avoid `I machte die Tür auf` inside an otherwise English clause; either keep the English verb until Phase 2 or translate the whole short clause cleanly as `Ich machte die Tür auf`).

### Phase 2 — Clause & Dialogue Weave (~30% to ~70% of book)
- **Target German density:** ~45% → ~80%.
- **Syntax:** Short sentences, dialogue tags (`sagte er`, `fragte sie`), prepositional phrases, and whole subordinate clauses shift into natural **German word order** (V2, verb-final `weil / dass / wenn`, separable verbs).
- Longer complex narration mixes German main/subordinate clauses with remaining English higher-level vocabulary or idioms.
- Idiomatic dialogue becomes increasingly natural German.

### Phase 3 — Full German Prose (~70% to 100% of book)
- **Target German density:** ~80% → **100% natural German** in the final chapter (and final pages).
- **Syntax:** Full, idiomatic German prose throughout. In early Phase 3, only rare/obscure B2–C1 words or untranslatable period slang may stay in English briefly before switching.
- **Final chapter:** **100% idiomatic German** (only proper names of people, streets, newspapers, and cities like *Personville* / *Poisonville* remain as-is).

---

## 6. Proper Nouns & Period Slang (Noir / Genre Flavor)

- **Proper names** (people, cities, streets, newspapers, hotels, organizations like *Personville*, *Poisonville*, *Donald Willsson*, *Continental*, *Great Western Hotel*, *Herald*) stay untouched across all chapters.
- **Period slang** (e.g. *mucker*, *wobbly*, *bootlegger*, *gat*, *hooch*) stays in English during Phases 1–2 to preserve the 1929 Hammett voice, then shifts into punchy idiomatic German noir (*Schnapsbrenner*, *Knallbüchse* / *Knarre*, *Fusel*, *Schläger*) in Phase 3.

---

## 7. End-of-Chapter Stats & In-Context Glossary

At the end of every chapter, the Rust validator automatically appends a compact, BOOX Picco-friendly summary section (single-column list, no wide tables):
- **New German words in this chapter** (count)
- **Total Germanised vocabulary** (cumulative lemma count)
- **German text in this chapter** (percentage of word tokens)
- **Phase** (Phase 1 / 2 / 3)
- **Neue Wörter (in-context glossary):** Clean bullet list of `<strong>German</strong> (in-context English meaning)` — e.g. `<strong>der Schritt</strong> (ladder step)` or `<strong>die Karte</strong> (union card)`. Every `context_gloss` must reflect the exact meaning replaced *in that chapter*, not a generic unrelated dictionary sense. (The story prose itself stays free of inline translations.)
