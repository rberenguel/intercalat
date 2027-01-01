use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path;

use crate::json::{self, Json};
use crate::nlp;

#[derive(Debug, Clone)]
pub struct SeedEntry {
    pub tier: usize,
    pub pos: String,
    pub de_display: String,
    pub de_forms: Vec<String>,
    pub note: String,
}

#[derive(Debug, Clone)]
pub struct VocabItem {
    pub en_lemma: String,
    pub pos: String,
    pub tier: usize, // 1 = A1 Ch1 fast ramp, 2 = A1/A2 Ch1-4, 3 = book-discovered
    pub intro_chapter: usize,
    pub total_count: usize,
    pub chapter_counts: BTreeMap<usize, usize>,
    pub de_display: String,
    pub de_forms: Vec<String>,
    pub note: String,
}

#[derive(Debug, Clone)]
pub struct ChapterPlan {
    pub chapter: usize,
    pub phase: String,
    pub target_de_pct: usize,
    pub new_lemma_count: usize,
    pub cumulative_lemma_count: usize,
}

pub fn load_seed_tsv(path: &Path) -> Result<HashMap<String, SeedEntry>, String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("failed to read seed file {}: {}", path.display(), e))?;
    let mut map = HashMap::new();
    for (idx, line) in raw.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || idx == 0 && line.starts_with("tier\t") {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 5 {
            continue;
        }
        let tier: usize = cols[0].trim().parse().unwrap_or(2);
        let en_lemma = cols[1].trim().to_ascii_lowercase();
        let pos = cols[2].trim().to_string();
        let de_display = cols[3].trim().to_string();
        let de_forms: Vec<String> = cols[4]
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let note = cols.get(5).map(|s| s.trim().to_string()).unwrap_or_default();

        // If duplicate lemma exists (e.g. noun + verb), keep the lower tier (earlier intro)
        let entry = SeedEntry {
            tier,
            pos,
            de_display,
            de_forms,
            note,
        };
        map.entry(en_lemma)
            .and_modify(|existing: &mut SeedEntry| {
                if entry.tier < existing.tier {
                    *existing = entry.clone();
                }
            })
            .or_insert(entry);
    }
    Ok(map)
}

pub fn phase_for_chapter(chapter: usize, total_chapters: usize) -> (&'static str, usize) {
    if total_chapters <= 1 {
        return ("phase-3-german", 100);
    }
    let progress = (chapter - 1) as f64 / (total_chapters - 1) as f64;
    if chapter == total_chapters {
        return ("phase-3-german", 100);
    }
    if progress < 0.30 {
        // Phase 1: ~20% -> ~45%
        let pct = (20.0 + (progress / 0.30) * 25.0).round() as usize;
        ("phase-1-weave", pct)
    } else if progress < 0.70 {
        // Phase 2: ~45% -> ~80%
        let pct = (45.0 + ((progress - 0.30) / 0.40) * 35.0).round() as usize;
        ("phase-2-clauses", pct)
    } else {
        // Phase 3: ~80% -> ~98% (with final chapter at 100%)
        let pct = (80.0 + ((progress - 0.70) / 0.30) * 18.0).round() as usize;
        ("phase-3-german", pct.min(98))
    }
}

/// Build the master vocabulary schedule (`vocab_plan.json`) from `work/book.json` and the A1/A2 seed list.
/// `ramp` controls how fast Tier 2 (pronouns, core verbs, prepositions) and Tier 3 spread:
/// - "fast": Tier 2 across Ch 2..=4 (reaches high German density ~Ch 7–9, great for crisp dialogue)
/// - "gradual": Tier 2 across Ch 2..~40% of book (steady, even progression across the whole novel)
/// - "slow": Tier 2 across Ch 2..~55% of book (gentler early ramp for denser prose)
pub fn build_vocab_plan(book_dir: &Path, seed_path: &Path, ramp: &str) -> Result<String, String> {
    let book_json_path = book_dir.join("work/book.json");
    let raw = fs::read_to_string(&book_json_path)
        .map_err(|e| format!("failed to read {}: {}", book_json_path.display(), e))?;
    let book = json::parse(&raw).map_err(|e| e.to_string())?;

    let chapters = book
        .get("chapters")
        .and_then(|v| v.as_array())
        .ok_or("book.json missing chapters array")?;
    let total_chapters = chapters.len();

    let seed = load_seed_tsv(seed_path)?;

    // Gather all paragraphs to detect proper nouns across the whole book
    let mut all_paragraphs = Vec::new();
    for ch in chapters {
        if let Some(blocks) = ch.get("blocks").and_then(|v| v.as_array()) {
            for b in blocks {
                if let Some(text) = b.get("text").and_then(|v| v.as_str()) {
                    if !text.is_empty() {
                        all_paragraphs.push(text.to_string());
                    }
                }
            }
        }
    }
    let proper_nouns = nlp::detect_proper_nouns(&all_paragraphs);

    // Count lemmas per chapter (Note: in Chapter 1, skip paragraphs 0 and 1 for first-appearance eligibility
    // if a word only appears in the two clean opening paragraphs!)
    let mut lemma_chapters: HashMap<String, BTreeMap<usize, usize>> = HashMap::new();
    let mut lemma_totals: HashMap<String, usize> = HashMap::new();

    for ch in chapters {
        let ch_num = ch.get("number").and_then(|v| v.as_usize()).unwrap_or(0);
        let blocks = ch.get("blocks").and_then(|v| v.as_array()).unwrap_or(&[]);
        let mut para_idx = 0usize;
        for b in blocks {
            let kind = b.get("kind").and_then(|v| v.as_str()).unwrap_or("");
            if kind == "separator" {
                continue;
            }
            let text = b.get("text").and_then(|v| v.as_str()).unwrap_or("");
            let is_clean_opening = ch_num == 1 && para_idx < 2;
            para_idx += 1;
            if is_clean_opening {
                continue;
            }

            for tok in nlp::tokenize_words(text) {
                let lower = tok.to_ascii_lowercase();
                if proper_nouns.contains(&lower) && !seed.contains_key(&lower) {
                    continue;
                }
                let lemma = nlp::lemmatize_en(&tok);
                if lemma.len() <= 1 || lemma.contains('\'') {
                    continue;
                }
                if nlp::is_excluded_from_auto_schedule(&lemma) && !seed.contains_key(&lemma) {
                    continue;
                }
                *lemma_totals.entry(lemma.clone()).or_insert(0) += 1;
                *lemma_chapters
                    .entry(lemma)
                    .or_default()
                    .entry(ch_num)
                    .or_insert(0) += 1;
            }
        }
    }

    // Build VocabItem candidates and assign intro_chapter
    let mut items: Vec<VocabItem> = Vec::new();
    let mut tier3_candidates: Vec<(String, usize, usize)> = Vec::new(); // (lemma, total_count, first_chapter)

    let tier2_span = match ramp {
        "gradual" => ((total_chapters as f64 * 0.40).round() as usize).clamp(3, total_chapters.saturating_sub(1).max(3)),
        "slow" => ((total_chapters as f64 * 0.55).round() as usize).clamp(4, total_chapters.saturating_sub(1).max(4)),
        _ => 3usize, // "fast": Ch 2..=4
    };
    let tier3_start = match ramp {
        "gradual" => 4usize.min(total_chapters),
        "slow" => 5usize.min(total_chapters),
        _ => 3usize.min(total_chapters),
    };

    for (lemma, ch_map) in &lemma_chapters {
        let total = *lemma_totals.get(lemma).unwrap_or(&0);
        let first_ch = *ch_map.keys().next().unwrap_or(&1);

        if let Some(s) = seed.get(lemma) {
            let intro_ch = if s.tier == 1 {
                // Tier 1 flips immediately on first appearance (so Ch 1 gets a fast A1 ramp!)
                first_ch
            } else {
                // Tier 2 spreads across Ch 2..(2 + tier2_span)
                let spread = 2 + (hash_str(lemma) % tier2_span);
                first_ch.max(spread).min(total_chapters)
            };
            let Some(actual_intro) = ch_map
                .keys()
                .copied()
                .find(|&c| c >= intro_ch)
            else {
                continue;
            };

            items.push(VocabItem {
                en_lemma: lemma.clone(),
                pos: s.pos.clone(),
                tier: s.tier,
                intro_chapter: actual_intro,
                total_count: total,
                chapter_counts: ch_map.clone(),
                de_display: s.de_display.clone(),
                de_forms: s.de_forms.clone(),
                note: s.note.clone(),
            });
        } else {
            tier3_candidates.push((lemma.clone(), total, first_ch));
        }
    }

    // Sort Tier 3 candidates by frequency descending (tie-break alphabetically for determinism)
    tier3_candidates.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    // Schedule Tier 3 words smoothly across Chapters 3..=total_chapters based on rank percentile.
    // Higher-frequency words enter earlier; rarer words enter later; by the final chapter, 100% are in.
    let n_t3 = tier3_candidates.len().max(1);
    for (rank, (lemma, total, first_ch)) in tier3_candidates.into_iter().enumerate() {
        let frac = rank as f64 / n_t3 as f64;
        let start_ch = tier3_start;
        let span = total_chapters.saturating_sub(start_ch);
        let target_ch = start_ch + ((frac.powf(0.85)) * span as f64).round() as usize;
        let ch_map = lemma_chapters.get(&lemma).cloned().unwrap_or_default();
        let Some(actual_intro) = ch_map
            .keys()
            .copied()
            .find(|&c| c >= target_ch.max(first_ch))
        else {
            // Rare word that only appears in earlier chapters before its target difficulty/rank:
            // leave it in English rather than prematurely forcing it into Chapter 1.
            continue;
        };

        items.push(VocabItem {
            en_lemma: lemma,
            pos: "auto".to_string(),
            tier: 3,
            intro_chapter: actual_intro,
            total_count: total,
            chapter_counts: ch_map,
            de_display: String::new(),
            de_forms: Vec::new(),
            note: String::new(),
        });
    }

    // Sort items deterministically by (intro_chapter, tier, -total_count, en_lemma)
    items.sort_by(|a, b| {
        a.intro_chapter
            .cmp(&b.intro_chapter)
            .then_with(|| a.tier.cmp(&b.tier))
            .then_with(|| b.total_count.cmp(&a.total_count))
            .then_with(|| a.en_lemma.cmp(&b.en_lemma))
    });

    // Build chapter summary plans
    let mut chapter_plans = Vec::new();
    let mut cumulative = 0usize;
    for ch in 1..=total_chapters {
        let (phase, target_pct) = phase_for_chapter(ch, total_chapters);
        let new_count = items.iter().filter(|it| it.intro_chapter == ch).count();
        cumulative += new_count;
        chapter_plans.push(ChapterPlan {
            chapter: ch,
            phase: phase.to_string(),
            target_de_pct: target_pct,
            new_lemma_count: new_count,
            cumulative_lemma_count: cumulative,
        });
    }

    // Serialize vocab_plan.json
    let mut proper_vec: Vec<String> = proper_nouns.into_iter().collect();
    proper_vec.sort();

    let chapter_plans_json = Json::Array(
        chapter_plans
            .iter()
            .map(|cp| {
                json::obj(vec![
                    ("chapter", Json::Number(cp.chapter as f64)),
                    ("phase", Json::String(cp.phase.clone())),
                    ("target_de_pct", Json::Number(cp.target_de_pct as f64)),
                    ("new_lemma_count", Json::Number(cp.new_lemma_count as f64)),
                    (
                        "cumulative_lemma_count",
                        Json::Number(cp.cumulative_lemma_count as f64),
                    ),
                ])
            })
            .collect(),
    );

    let items_json = Json::Array(
        items
            .iter()
            .map(|it| {
                let mut ch_obj = BTreeMap::new();
                for (c, cnt) in &it.chapter_counts {
                    ch_obj.insert(c.to_string(), Json::Number(*cnt as f64));
                }
                json::obj(vec![
                    ("en_lemma", Json::String(it.en_lemma.clone())),
                    ("pos", Json::String(it.pos.clone())),
                    ("tier", Json::Number(it.tier as f64)),
                    ("intro_chapter", Json::Number(it.intro_chapter as f64)),
                    ("total_count", Json::Number(it.total_count as f64)),
                    ("de_display", Json::String(it.de_display.clone())),
                    (
                        "de_forms",
                        Json::Array(it.de_forms.iter().cloned().map(Json::String).collect()),
                    ),
                    ("note", Json::String(it.note.clone())),
                    ("chapter_counts", Json::Object(ch_obj)),
                ])
            })
            .collect(),
    );

    let plan_doc = json::obj(vec![
        ("total_chapters", Json::Number(total_chapters as f64)),
        ("total_scheduled_lemmas", Json::Number(items.len() as f64)),
        (
            "proper_nouns",
            Json::Array(proper_vec.into_iter().map(Json::String).collect()),
        ),
        ("chapter_plans", chapter_plans_json),
        ("vocab", items_json),
    ]);

    let out_path = book_dir.join("work/vocab_plan.json");
    fs::write(&out_path, plan_doc.to_pretty_string())
        .map_err(|e| format!("failed to write {}: {}", out_path.display(), e))?;

    let mut summary = format!(
        "Generated {} ({} chapters, {} scheduled lemmas):\n",
        out_path.display(),
        total_chapters,
        items.len()
    );
    for cp in &chapter_plans {
        summary.push_str(&format!(
            "  Ch {:02}: {:15} | target {:3}% DE | +{:3} new lemmas (cum {:4})\n",
            cp.chapter,
            cp.phase,
            cp.target_de_pct,
            cp.new_lemma_count,
            cp.cumulative_lemma_count
        ));
    }
    Ok(summary)
}

fn hash_str(s: &str) -> usize {
    let mut h: usize = 5381;
    for b in s.bytes() {
        h = h.wrapping_mul(33).wrapping_add(b as usize);
    }
    h
}

/// Generate a focused, chapter-specific Markdown prompt brief for a Flash subagent.
pub fn generate_chapter_prompt(book_dir: &Path, chapter_num: usize) -> Result<String, String> {
    let book_raw = fs::read_to_string(book_dir.join("work/book.json"))
        .map_err(|e| format!("failed to read work/book.json: {}", e))?;
    let plan_raw = fs::read_to_string(book_dir.join("work/vocab_plan.json"))
        .map_err(|e| format!("failed to read work/vocab_plan.json: {}", e))?;

    let book = json::parse(&book_raw).map_err(|e| e.to_string())?;
    let plan = json::parse(&plan_raw).map_err(|e| e.to_string())?;

    let total_chapters = plan
        .get("total_chapters")
        .and_then(|v| v.as_usize())
        .unwrap_or(1);
    let chapters = book
        .get("chapters")
        .and_then(|v| v.as_array())
        .ok_or("book.json missing chapters")?;
    let ch = chapters
        .iter()
        .find(|c| c.get("number").and_then(|v| v.as_usize()) == Some(chapter_num))
        .ok_or_else(|| format!("chapter {} not found in book.json", chapter_num))?;

    let ch_plan = plan
        .get("chapter_plans")
        .and_then(|v| v.as_array())
        .and_then(|arr| {
            arr.iter()
                .find(|c| c.get("chapter").and_then(|v| v.as_usize()) == Some(chapter_num))
        })
        .ok_or_else(|| format!("chapter {} not found in vocab_plan.json", chapter_num))?;

    let phase = ch_plan
        .get("phase")
        .and_then(|v| v.as_str())
        .unwrap_or("phase-1-weave");
    let target_pct = ch_plan
        .get("target_de_pct")
        .and_then(|v| v.as_usize())
        .unwrap_or(20);

    let ordinal = ch.get("ordinal").and_then(|v| v.as_str()).unwrap_or("");
    let title = ch.get("title").and_then(|v| v.as_str()).unwrap_or("");
    let blocks = ch
        .get("blocks")
        .and_then(|v| v.as_array())
        .ok_or("chapter missing blocks")?;

    // Collect lemmas appearing in this chapter
    let ch_key = chapter_num.to_string();
    let vocab = plan
        .get("vocab")
        .and_then(|v| v.as_array())
        .ok_or("vocab_plan missing vocab")?;

    let mut sticky_words = Vec::new();
    let mut new_words = Vec::new();

    for v in vocab {
        let count_here = v
            .get("chapter_counts")
            .and_then(|m| m.get(&ch_key))
            .and_then(|n| n.as_usize())
            .unwrap_or(0);
        if count_here == 0 {
            continue;
        }
        let intro = v.get("intro_chapter").and_then(|n| n.as_usize()).unwrap_or(999);
        let en = v.get("en_lemma").and_then(|s| s.as_str()).unwrap_or("");
        let pos = v.get("pos").and_then(|s| s.as_str()).unwrap_or("");
        let de = v.get("de_display").and_then(|s| s.as_str()).unwrap_or("");
        let note = v.get("note").and_then(|s| s.as_str()).unwrap_or("");

        let line = if !de.is_empty() {
            if note.is_empty() {
                format!("- `{}` ({}) -> **{}** (×{})", en, pos, de, count_here)
            } else {
                format!("- `{}` ({}) -> **{}** (×{}) — _{}_", en, pos, de, count_here, note)
            }
        } else {
            format!("- `{}` (×{}) -> *(choose canonical German & record in `introduced_words`)*", en, count_here)
        };

        if intro < chapter_num {
            sticky_words.push(line);
        } else if intro == chapter_num {
            new_words.push(line);
        }
    }

    let book_title = book.get("title").and_then(|v| v.as_str()).unwrap_or("Book");
    let author = book.get("author").and_then(|v| v.as_str()).unwrap_or("");

    let mut md = String::new();
    md.push_str(&format!(
        "# Translation Brief: {} — Chapter {} ({}: {})\n\n",
        book_title, chapter_num, ordinal, title
    ));
    md.push_str(&format!("- **Author:** {}\n", author));
    md.push_str(&format!("- **Chapter:** {} of {}\n", chapter_num, total_chapters));
    md.push_str(&format!("- **Phase:** `{}`\n", phase));
    md.push_str(&format!("- **Target German density:** ~{}%\n", target_pct));
    md.push_str(&format!(
        "- **Output path:** `{}/work/chapters/chapter-{:02}.json`\n\n",
        book_dir.display(),
        chapter_num
    ));

    md.push_str("## Mandatory Rules (from `recipes/TRANSLATION_STYLE.md`)\n\n");
    if chapter_num == 1 {
        md.push_str("1. **CLEAN OPENING:** Paragraphs index `0` and `1` MUST stay **100% clean, unmodified English**. Start ramping A1 German vocabulary from paragraph index `2` onward!\n");
    } else if chapter_num == total_chapters {
        md.push_str("1. **FINAL CHAPTER = 100% NATURAL GERMAN:** Translate this entire chapter into natural, punchy, idiomatic German prose (keeping only proper names of people, streets, newspapers, and towns like Personville/Poisonville).\n");
    } else {
        md.push_str("1. **Sticky words stay German:** Every word in the **Sticky Vocabulary** section below MUST appear in German (never slip back into English; plain text, NOT italicized).\n");
    }
    md.push_str("2. **Newly introduced words:** Wrap each newly switched German word/noun-phrase in `<em>...</em>` on its **VERY FIRST appearance in this chapter only**. Never add inline English translations (no parentheses, no glosses). All subsequent occurrences MUST be plain unitalicized German.\n");
    md.push_str("3. **Articles, pronouns & staged prepositions:**\n");
    md.push_str("   - Always flip articles/possessives with German nouns (`die Stadt`, `ein Mann`, `mein Haus`, `ihre blauen Augen`) and capitalize all German nouns. Never attach English `'s` onto a German noun (write `der Stadt` or `von der Stadt`, never `of der Stadt’s`).\n");
    if chapter_num >= 2 {
        md.push_str("   - Flip personal pronouns (`ich/mich/mir`, `du/Sie`, `er/ihn/ihm`, `sie/ihr`, `wir/uns`) whenever paired with German verbs or clauses (avoid `I sagte` / `he blieb`).\n");
    }
    md.push_str("   - **Staged preposition load:** On a noun's *first* (italicized) appearance, keep the English preposition (unless the preposition is already sticky, like `mit`/`ohne`) so you don't overload preposition + brand-new noun together. On *already-known* sticky nouns, flip common German prepositions with the noun phrase (`zu dem Haus`, `vor der Tür`, `auf der Straße`).\n");
    md.push_str("4. **Phase syntax guidance:**\n");
    match phase {
        "phase-1-weave" => {
            md.push_str("   - *Phase 1 (Word & Noun-Phrase Weave):* Keep primarily English sentence structure while smoothly weaving German noun phrases (with articles), adjectives, adverbs, conjunctions (`und`, `aber`, `nicht`, `mit`), and simple verbs. Do NOT leave clunky split separable verbs inside English clauses—either keep the English verb or translate the whole short clause into clean German.\n");
        }
        "phase-2-clauses" => {
            md.push_str("   - *Phase 2 (Clause & Dialogue Weave):* Shift short sentences, dialogue tags (`sagte er`, `fragte sie`), prepositional phrases, and subordinate clauses into natural German word order (V2, verb-final `weil/dass/wenn`, separable verbs). Keep only remaining higher-level English vocabulary or period noir slang where natural.\n");
        }
        _ => {
            md.push_str("   - *Phase 3 (Full German Prose):* Write natural, idiomatic German prose throughout. Only rare unscheduled words or proper names stay English—and in the final chapter, produce 100% natural German!\n");
        }
    }
    md.push_str("5. **BOOX Picco HTML safety:** Inside each block's `html` field, use ONLY raw UTF-8 text plus `<em>...</em>` and `<strong>...</strong>`. No `<p>` wrapper, no other tags, no spaces inside `<em>...</em>`, punctuation outside `</em>`.\n");
    md.push_str("6. **1:1 block preservation:** Output the EXACT same number of blocks with identical `index` and `kind` values as the source below.\n\n");

    if chapter_num == total_chapters {
        md.push_str("## Vocabulary Guidance (Final Chapter — 100% German)\n\n");
        md.push_str("Translate everything into natural German. Italicize (`<em>...</em>`) ONLY the first appearance of key newly introduced German nouns/verbs/adjectives from the new-word list below (keep it light and readable — don't italicize every word in the chapter; highlight up to ~25–35 notable newly flipped vocabulary words on their first appearance).\n\n");
    }

    md.push_str(&format!(
        "## Sticky Vocabulary (Already Germanised — plain text, NOT italicized) [{} words in this chapter]\n\n",
        sticky_words.len()
    ));
    if sticky_words.is_empty() {
        md.push_str("*(None yet — this is Chapter 1.)*\n\n");
    } else {
        // Cap displayed sticky list cleanly if huge (Phase 3 has hundreds of words)
        let cap = if phase == "phase-3-german" { 180 } else { 350 };
        for line in sticky_words.iter().take(cap) {
            md.push_str(line);
            md.push('\n');
        }
        if sticky_words.len() > cap {
            md.push_str(&format!(
                "- *...and {} more previously Germanised words (in {}, virtually all everyday English words are already German).*\n",
                sticky_words.len() - cap,
                phase
            ));
        }
        md.push('\n');
    }

    md.push_str(&format!(
        "## Newly Introduced Vocabulary in Chapter {} (italicize `<em>` on FIRST appearance ONLY) [{} words]\n\n",
        chapter_num,
        new_words.len()
    ));
    for line in &new_words {
        md.push_str(line);
        md.push('\n');
    }
    md.push('\n');

    md.push_str("## Required Output JSON Schema\n\n```json\n{\n");
    md.push_str(&format!("  \"chapter\": {},\n", chapter_num));
    md.push_str(&format!("  \"title_de\": \"{}: {}\",\n", ordinal, title));
    md.push_str("  \"blocks\": [\n");
    md.push_str("    { \"index\": 0, \"kind\": \"paragraph\", \"html\": \"...\" }\n");
    md.push_str("  ],\n");
    md.push_str("  \"introduced_words\": [\n");
    md.push_str("    { \"en_lemma\": \"step\", \"de_display\": \"die Stufe\", \"de_forms\": [\"Stufe\", \"Stufen\"], \"context_gloss\": \"stair / ladder step\" }\n");
    md.push_str("  ],\n");
    md.push_str("  \"notes\": \"\"\n");
    md.push_str("}\n```\n\n");

    md.push_str("## Source Chapter Blocks\n\n");
    for b in blocks {
        let idx = b.get("index").and_then(|v| v.as_usize()).unwrap_or(0);
        let kind = b.get("kind").and_then(|v| v.as_str()).unwrap_or("paragraph");
        let html = b.get("html").and_then(|v| v.as_str()).unwrap_or("");
        if kind == "separator" {
            md.push_str(&format!("[{:03}] (separator) ---\n\n", idx));
        } else {
            md.push_str(&format!("[{:03}] ({}) {}\n\n", idx, kind, html));
        }
    }

    let prompts_dir = book_dir.join("work/prompts");
    fs::create_dir_all(&prompts_dir)
        .map_err(|e| format!("failed to create {}: {}", prompts_dir.display(), e))?;
    let out_path = prompts_dir.join(format!("chapter-{:02}.md", chapter_num));
    fs::write(&out_path, &md)
        .map_err(|e| format!("failed to write {}: {}", out_path.display(), e))?;

    Ok(format!(
        "Wrote {} ({} sticky, {} new words, {} blocks)",
        out_path.display(),
        sticky_words.len(),
        new_words.len(),
        blocks.len()
    ))
}

/// Sync newly chosen German mappings from translated chapters back into `work/vocab_plan.json`.
pub fn sync_ledger(book_dir: &Path) -> Result<String, String> {
    let plan_path = book_dir.join("work/vocab_plan.json");
    let plan_raw = fs::read_to_string(&plan_path)
        .map_err(|e| format!("failed to read {}: {}", plan_path.display(), e))?;
    let mut plan = json::parse(&plan_raw).map_err(|e| e.to_string())?;

    let chapters_dir = book_dir.join("work/chapters");
    if !chapters_dir.exists() {
        return Ok("No translated chapters found to sync.".to_string());
    }

    // Collect introduced_words from all chapter-NN.json files in ascending order
    let mut updates: HashMap<String, (String, Vec<String>)> = HashMap::new();
    let mut files: Vec<_> = fs::read_dir(&chapters_dir)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|s| s.to_str())
                .map(|s| s.starts_with("chapter-") && s.ends_with(".json") && !s.ends_with(".report.json"))
                .unwrap_or(false)
        })
        .collect();
    files.sort();

    for path in files {
        let raw = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let doc = json::parse(&raw).map_err(|e| format!("{}: {}", path.display(), e))?;
        if let Some(intro) = doc.get("introduced_words").and_then(|v| v.as_array()) {
            for item in intro {
                let en = item
                    .get("en_lemma")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let de = item
                    .get("de_display")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let forms: Vec<String> = item
                    .get("de_forms")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|x| x.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_default();
                if !en.is_empty() && !de.is_empty() {
                    updates.entry(en).or_insert((de, forms));
                }
            }
        }
    }

    let mut updated_count = 0usize;
    if let Json::Object(ref mut root) = plan {
        if let Some(Json::Array(ref mut vocab)) = root.get_mut("vocab") {
            for entry in vocab.iter_mut() {
                if let Json::Object(ref mut obj) = entry {
                    let en = obj
                        .get("en_lemma")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let cur_de = obj
                        .get("de_display")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    if cur_de.is_empty() {
                        if let Some((de, forms)) = updates.get(&en) {
                            obj.insert("de_display".to_string(), Json::String(de.clone()));
                            let mut all_forms: HashSet<String> = forms.iter().cloned().collect();
                            for part in de.split_whitespace() {
                                let clean = part.trim_matches(|c: char| !c.is_alphabetic());
                                if clean.len() > 2 && !matches!(clean, "der" | "die" | "das" | "ein" | "eine") {
                                    all_forms.insert(clean.to_string());
                                }
                            }
                            let mut fvec: Vec<String> = all_forms.into_iter().collect();
                            fvec.sort();
                            obj.insert(
                                "de_forms".to_string(),
                                Json::Array(fvec.into_iter().map(Json::String).collect()),
                            );
                            updated_count += 1;
                        }
                    }
                }
            }
        }
    }

    fs::write(&plan_path, plan.to_pretty_string())
        .map_err(|e| format!("failed to write {}: {}", plan_path.display(), e))?;

    Ok(format!(
        "Synced {} new German mappings into {}",
        updated_count,
        plan_path.display()
    ))
}
