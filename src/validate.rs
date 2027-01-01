use std::collections::HashSet;
use std::fs;
use std::path::Path;

use crate::json::{self, Json};
use crate::nlp;
use crate::xhtml;

#[allow(dead_code)]
pub struct ValidationResult {
    pub passed: bool,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub new_words_count: usize,
    pub cumulative_words_count: usize,
    pub german_token_pct: f64,
    pub total_tokens: usize,
    pub german_tokens: usize,
    pub phase: String,
    pub summary_line: String,
}

/// Validate a translated chapter JSON, compute stats, write `.report.json`, and render Picco-safe `.xhtml`.
pub fn validate_chapter(
    book_dir: &Path,
    chapter_num: usize,
    vocab_format: &str,
) -> Result<ValidationResult, String> {
    let book_raw = fs::read_to_string(book_dir.join("work/book.json"))
        .map_err(|e| format!("failed to read work/book.json: {}", e))?;
    let plan_raw = fs::read_to_string(book_dir.join("work/vocab_plan.json"))
        .map_err(|e| format!("failed to read work/vocab_plan.json: {}", e))?;
    let tr_path = book_dir.join(format!("work/chapters/chapter-{:02}.json", chapter_num));
    let tr_raw = fs::read_to_string(&tr_path)
        .map_err(|e| format!("failed to read {}: {}", tr_path.display(), e))?;

    let book = json::parse(&book_raw).map_err(|e| e.to_string())?;
    let plan = json::parse(&plan_raw).map_err(|e| e.to_string())?;
    let tr = json::parse(&tr_raw).map_err(|e| format!("{}: {}", tr_path.display(), e))?;

    let src_ch = book
        .get("chapters")
        .and_then(|v| v.as_array())
        .and_then(|arr| {
            arr.iter()
                .find(|c| c.get("number").and_then(|v| v.as_usize()) == Some(chapter_num))
        })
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
        .unwrap_or("phase-1-weave")
        .to_string();
    let total_chapters = plan
        .get("total_chapters")
        .and_then(|v| v.as_usize())
        .unwrap_or(1);

    let src_blocks = src_ch
        .get("blocks")
        .and_then(|v| v.as_array())
        .ok_or("source chapter missing blocks")?;
    let tr_blocks = tr
        .get("blocks")
        .and_then(|v| v.as_array())
        .ok_or("translated chapter missing blocks")?;

    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    // 1. Structural 1:1 check
    if src_blocks.len() != tr_blocks.len() {
        errors.push(format!(
            "block count mismatch: source has {}, translation has {}",
            src_blocks.len(),
            tr_blocks.len()
        ));
    }

    // Build sets from vocab_plan.json
    let proper_nouns: HashSet<String> = plan
        .get("proper_nouns")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_ascii_lowercase()))
                .collect()
        })
        .unwrap_or_default();

    let vocab = plan
        .get("vocab")
        .and_then(|v| v.as_array())
        .ok_or("vocab_plan missing vocab")?;

    let mut sticky_en_lemmas: HashSet<String> = HashSet::new();
    let mut known_de_forms: HashSet<String> = HashSet::new();
    let mut planned_cum_words = 0usize;

    for v in vocab {
        let intro = v.get("intro_chapter").and_then(|n| n.as_usize()).unwrap_or(999);
        let en = v.get("en_lemma").and_then(|s| s.as_str()).unwrap_or("");
        let pos = v.get("pos").and_then(|s| s.as_str()).unwrap_or("");
        let note = v.get("note").and_then(|s| s.as_str()).unwrap_or("");
        if intro <= chapter_num {
            planned_cum_words += 1;
            // For strict sticky regression checks, track unambiguous Tier 1/2 lemmas
            // (homonyms with notes like "noun sense only" are checked as warnings rather than hard errors)
            let is_ambiguous = !note.is_empty()
                || matches!(
                    en,
                    "no" | "still"
                        | "pretty"
                        | "last"
                        | "right"
                        | "back"
                        | "light"
                        | "bar"
                        | "tie"
                        | "fire"
                        | "lie"
                        | "shot"
                        | "mine"
                        | "strike"
                        | "paper"
                        | "watch"
                        | "phone"
                        | "street"
                        | "hotel"
                        | "bank"
                        | "open"
                        | "little"
                        | "like"
                        | "well"
                        | "part"
                        | "side"
                        | "end"
                        | "way"
                        | "place"
                        | "time"
                        | "man"
                        | "old"
                        | "new"
                        | "first"
                        | "second"
                        | "third"
                );
            if intro < chapter_num && !is_ambiguous && pos != "auto" {
                sticky_en_lemmas.insert(en.to_string());
            }
        }
        if let Some(forms) = v.get("de_forms").and_then(|a| a.as_array()) {
            for f in forms {
                if let Some(s) = f.as_str() {
                    for part in s.split_whitespace() {
                        known_de_forms.insert(part.to_lowercase());
                    }
                }
            }
        }
        if let Some(disp) = v.get("de_display").and_then(|s| s.as_str()) {
            for part in disp.split_whitespace() {
                let clean = part.trim_matches(|c: char| !c.is_alphabetic());
                if !clean.is_empty() {
                    known_de_forms.insert(clean.to_lowercase());
                }
            }
        }
    }

    // Also collect introduced_words from this translated chapter
    let mut introduced_display: Vec<String> = Vec::new();
    let mut introduced_entries: Vec<(String, String)> = Vec::new(); // (de_display, context_gloss or en_lemma)
    if let Some(intro_arr) = tr.get("introduced_words").and_then(|v| v.as_array()) {
        for item in intro_arr {
            if let Some(de) = item.get("de_display").and_then(|v| v.as_str()) {
                let trimmed = de.trim();
                let gloss = item
                    .get("context_gloss")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .or_else(|| {
                        item.get("en_lemma")
                            .and_then(|v| v.as_str())
                            .map(|s| s.trim())
                            .filter(|s| !s.is_empty())
                    })
                    .unwrap_or("")
                    .to_string();
                if !trimmed.is_empty() && !introduced_display.iter().any(|x| x == trimmed) {
                    introduced_display.push(trimmed.to_string());
                    introduced_entries.push((trimmed.to_string(), gloss));
                }
                for part in trimmed.split_whitespace() {
                    let clean = part.trim_matches(|c: char| !c.is_alphabetic());
                    if !clean.is_empty() {
                        known_de_forms.insert(clean.to_lowercase());
                    }
                }
            }
            if let Some(forms) = item.get("de_forms").and_then(|v| v.as_array()) {
                for f in forms {
                    if let Some(s) = f.as_str() {
                        for part in s.split_whitespace() {
                            known_de_forms.insert(part.to_lowercase());
                        }
                    }
                }
            }
        }
    }

    // Collect source English tokens (lowercase) to distinguish new German tokens vs retained English tokens
    let mut src_en_tokens: HashSet<String> = HashSet::new();
    for sb in src_blocks {
        if let Some(t) = sb.get("text").and_then(|v| v.as_str()) {
            for w in nlp::tokenize_words(t) {
                src_en_tokens.insert(w.to_ascii_lowercase());
            }
        }
    }

    let mut total_scored_tokens = 0usize;
    let mut german_tokens = 0usize;
    let mut sticky_regressions: HashSet<String> = HashSet::new();
    let mut para_idx = 0usize;

    for (i, tb) in tr_blocks.iter().enumerate() {
        let kind = tb.get("kind").and_then(|v| v.as_str()).unwrap_or("");
        let html = tb.get("html").and_then(|v| v.as_str()).unwrap_or("");

        if let Some(sb) = src_blocks.get(i) {
            let src_kind = sb.get("kind").and_then(|v| v.as_str()).unwrap_or("");
            if src_kind != kind {
                errors.push(format!(
                    "block {} kind mismatch: expected '{}', got '{}'",
                    i, src_kind, kind
                ));
            }
        }

        if kind == "separator" {
            continue;
        }

        // Validate Picco inline HTML safety
        for html_err in xhtml::validate_picco_inline_html(html) {
            errors.push(format!("block {}: {}", i, html_err));
        }

        let plain = xhtml::clean_text(&xhtml::strip_tags(html));

        // Chapter 1 opening paragraphs 0 & 1 must stay clean English
        if chapter_num == 1 && para_idx < 2 {
            if let Some(sb) = src_blocks.get(i) {
                let src_plain = sb.get("text").and_then(|v| v.as_str()).unwrap_or("");
                if plain != src_plain {
                    warnings.push(format!(
                        "Chapter 1 opening paragraph {} differs slightly from unmodified English source",
                        para_idx + 1
                    ));
                }
            }
            // Count tokens as English (not German) for accurate chapter-wide %
            for tok in nlp::tokenize_words(&plain) {
                let lower = tok.to_ascii_lowercase();
                if !proper_nouns.contains(&lower) {
                    total_scored_tokens += 1;
                }
            }
            para_idx += 1;
            continue;
        }
        para_idx += 1;

        // Classify each token in this block (tracking true sentence starts so mid-paragraph English sentences aren't miscounted as German nouns)
        let tokens = nlp::tokenize_words_with_pos(&plain);
        for (ti, (tok, is_sent_start)) in tokens.iter().enumerate() {
            let lower = tok.to_ascii_lowercase();
            // Neutral proper nouns from source are excluded from EN/DE ratio
            if proper_nouns.contains(&lower) && !known_de_forms.contains(&lower) {
                continue;
            }
            total_scored_tokens += 1;

            let is_mid_cap_noun = !*is_sent_start
                && tok.chars().next().map(|c| c.is_uppercase()).unwrap_or(false)
                && tok != "I"
                && !proper_nouns.contains(&lower)
                && !nlp::is_common_english_word(tok);

            let is_de = if nlp::is_known_german_word(tok, &known_de_forms) {
                // Guard against identical EN/DE cognates like "in", "man", "hat", "war", "was", "will", "arm", "hand", "name", "ring"
                // when they are lowercase English words in Phase 1/2
                let cognate_ambiguous = matches!(
                    lower.as_str(),
                    "in" | "an" | "am" | "was" | "war" | "will" | "hat" | "so" | "man" | "arm" | "hand" | "name" | "ring" | "gold" | "wind" | "bar" | "hotel" | "bank" | "restaurant" | "plan" | "chance" | "person" | "glass"
                );
                if cognate_ambiguous && !is_mid_cap_noun {
                    if phase == "phase-3-german" {
                        true
                    } else {
                        let prev_de = ti
                            .checked_sub(1)
                            .and_then(|j| tokens.get(j))
                            .map(|(w, _)| nlp::is_known_german_word(w, &known_de_forms) && !nlp::is_common_english_word(w))
                            .unwrap_or(false);
                        let next_de = tokens
                            .get(ti + 1)
                            .map(|(w, next_ss)| {
                                let wl = w.to_lowercase();
                                (nlp::is_known_german_word(w, &known_de_forms) && !nlp::is_common_english_word(w))
                                    || (!*next_ss && w.chars().next().map(|c| c.is_uppercase()).unwrap_or(false) && !proper_nouns.contains(&wl) && !nlp::is_common_english_word(w))
                            })
                            .unwrap_or(false);
                        prev_de && next_de
                    }
                } else {
                    true
                }
            } else if is_mid_cap_noun {
                // Capitalized mid-sentence German noun (not an English proper noun)
                true
            } else if !src_en_tokens.contains(&lower) && !nlp::is_common_english_word(tok) {
                // New word not present in English source and not an English stopword -> German!
                true
            } else {
                false
            };

            if is_de {
                german_tokens += 1;
            } else {
                // Check sticky-word regression
                let lemma = nlp::lemmatize_en(tok);
                if sticky_en_lemmas.contains(&lemma) && src_en_tokens.contains(&lower) {
                    sticky_regressions.insert(lemma);
                }
            }
        }
    }

    if !sticky_regressions.is_empty() {
        let mut regs: Vec<String> = sticky_regressions.into_iter().collect();
        regs.sort();
        warnings.push(format!(
            "possible sticky-word regressions (check context/sense): {}",
            regs.join(", ")
        ));
    }

    let german_pct = if total_scored_tokens > 0 {
        (german_tokens as f64 / total_scored_tokens as f64) * 100.0
    } else {
        0.0
    };

    if chapter_num == total_chapters && german_pct < 92.0 {
        warnings.push(format!(
            "final chapter is only {:.1}% German (target is ~100% natural German)",
            german_pct
        ));
    }

    let new_words_count = introduced_display.len();
    let passed = errors.is_empty();

    // Write report JSON
    let report_doc = json::obj(vec![
        ("chapter", Json::Number(chapter_num as f64)),
        ("passed", Json::Bool(passed)),
        ("phase", Json::String(phase.clone())),
        ("new_words_count", Json::Number(new_words_count as f64)),
        ("cumulative_vocab_count", Json::Number(planned_cum_words as f64)),
        ("total_scored_tokens", Json::Number(total_scored_tokens as f64)),
        ("german_tokens", Json::Number(german_tokens as f64)),
        (
            "german_token_pct",
            Json::Number((german_pct * 10.0).round() / 10.0),
        ),
        (
            "introduced_words",
            Json::Array(introduced_display.iter().cloned().map(Json::String).collect()),
        ),
        (
            "errors",
            Json::Array(errors.iter().cloned().map(Json::String).collect()),
        ),
        (
            "warnings",
            Json::Array(warnings.iter().cloned().map(Json::String).collect()),
        ),
    ]);

    let report_path = book_dir.join(format!("work/chapters/chapter-{:02}.report.json", chapter_num));
    fs::write(&report_path, report_doc.to_pretty_string())
        .map_err(|e| format!("failed to write {}: {}", report_path.display(), e))?;

    // Render Picco-safe XHTML if valid
    if passed {
        let ordinal = src_ch.get("ordinal").and_then(|v| v.as_str()).unwrap_or("");
        let default_title = src_ch.get("title").and_then(|v| v.as_str()).unwrap_or("");
        let title_de = tr
            .get("title_de")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(default_title);

        let rendered = render_picco_chapter_xhtml(
            chapter_num,
            ordinal,
            title_de,
            tr_blocks,
            &phase,
            new_words_count,
            planned_cum_words,
            german_pct,
            &introduced_entries,
            vocab_format,
        );
        let xhtml_path = book_dir.join(format!("work/chapters/chapter-{:02}.xhtml", chapter_num));
        fs::write(&xhtml_path, rendered)
            .map_err(|e| format!("failed to write {}: {}", xhtml_path.display(), e))?;
    }

    let summary_line = format!(
        "Ch {:02} [{}]: {} | {:.1}% DE ({}/{} tokens) | +{} new words (cum ~{}) | {} errors, {} warnings",
        chapter_num,
        phase,
        if passed { "PASS" } else { "FAIL" },
        german_pct,
        german_tokens,
        total_scored_tokens,
        new_words_count,
        planned_cum_words,
        errors.len(),
        warnings.len()
    );

    Ok(ValidationResult {
        passed,
        errors,
        warnings,
        new_words_count,
        cumulative_words_count: planned_cum_words,
        german_token_pct: german_pct,
        total_tokens: total_scored_tokens,
        german_tokens,
        phase,
        summary_line,
    })
}

fn phase_label(phase: &str) -> &'static str {
    match phase {
        "phase-1-weave" => "Phase 1 (Word & Noun-Phrase Weave)",
        "phase-2-clauses" => "Phase 2 (Clause & Dialogue Weave)",
        _ => "Phase 3 (German Prose)",
    }
}

#[allow(clippy::too_many_arguments)]
fn render_picco_chapter_xhtml(
    chapter_num: usize,
    ordinal: &str,
    title_de: &str,
    blocks: &[Json],
    phase: &str,
    new_words_count: usize,
    cumulative_words: usize,
    german_pct: f64,
    introduced_entries: &[(String, String)],
    vocab_format: &str,
) -> String {
    let mut out = String::new();
    let heading_text = if title_de.starts_with(ordinal) {
        title_de.to_string()
    } else if !ordinal.is_empty() {
        format!("{}: {}", ordinal, title_de)
    } else {
        title_de.to_string()
    };

    out.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
    out.push_str("<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\" \"http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd\">\n");
    out.push_str("<html xmlns=\"http://www.w3.org/1999/xhtml\" xml:lang=\"de\">\n");
    out.push_str("<head>\n");
    out.push_str(&format!(
        "  <title>{}</title>\n",
        xhtml::escape_xml_text(&heading_text)
    ));
    out.push_str("  <link href=\"style.css\" rel=\"stylesheet\" type=\"text/css\"/>\n");
    out.push_str("</head>\n");
    out.push_str("<body>\n");
    out.push_str(&format!(
        "  <h2 id=\"chapter-{:02}\">{}</h2>\n",
        chapter_num,
        xhtml::escape_xml_text(&heading_text)
    ));

    let mut first_after_break = true;
    for b in blocks {
        let kind = b.get("kind").and_then(|v| v.as_str()).unwrap_or("paragraph");
        let html = b.get("html").and_then(|v| v.as_str()).unwrap_or("");
        match kind {
            "separator" => {
                out.push_str("  <hr/>\n");
                first_after_break = true;
            }
            "blockquote" => {
                out.push_str(&format!("  <blockquote><p>{}</p></blockquote>\n", html));
                first_after_break = true;
            }
            _ => {
                if first_after_break {
                    out.push_str(&format!("  <p class=\"first\">{}</p>\n", html));
                    first_after_break = false;
                } else {
                    out.push_str(&format!("  <p>{}</p>\n", html));
                }
            }
        }
    }

    // Compact BOOX Picco-friendly end-of-chapter stats (no tables, short single-column lines)
    out.push_str("  <hr/>\n");
    out.push_str("  <div class=\"stats\">\n");
    out.push_str(&format!(
        "    <h3>Kapitel {} — Fortschritt</h3>\n",
        chapter_num
    ));
    out.push_str("    <ul>\n");
    out.push_str(&format!(
        "      <li><strong>Deutsch in diesem Kapitel:</strong> {:.1}%</li>\n",
        german_pct
    ));
    out.push_str(&format!(
        "      <li><strong>Neue Wörter:</strong> +{}</li>\n",
        new_words_count
    ));
    out.push_str(&format!(
        "      <li><strong>Gesamt-Wortschatz:</strong> ~{} Wörter</li>\n",
        cumulative_words
    ));
    out.push_str(&format!(
        "      <li><strong>Stufe:</strong> {}</li>\n",
        xhtml::escape_xml_text(phase_label(phase))
    ));
    out.push_str("    </ul>\n");

    if !introduced_entries.is_empty() {
        out.push_str("    <h3>Neue Wörter</h3>\n");
        if vocab_format == "list" {
            out.push_str("    <ul class=\"vocab\">\n");
            for (de, gloss) in introduced_entries {
                if gloss.is_empty() {
                    out.push_str(&format!(
                        "      <li><strong>{}</strong></li>\n",
                        xhtml::escape_xml_text(de)
                    ));
                } else {
                    out.push_str(&format!(
                        "      <li><strong>{}</strong> ({})</li>\n",
                        xhtml::escape_xml_text(de),
                        xhtml::escape_xml_text(gloss)
                    ));
                }
            }
            out.push_str("    </ul>\n");
        } else {
            out.push_str("    <table class=\"vocab-table\">\n");
            out.push_str("      <tbody>\n");
            for (de, gloss) in introduced_entries {
                out.push_str(&format!(
                    "        <tr><td><strong>{}</strong></td><td>{}</td></tr>\n",
                    xhtml::escape_xml_text(de),
                    xhtml::escape_xml_text(gloss)
                ));
            }
            out.push_str("      </tbody>\n");
            out.push_str("    </table>\n");
        }
    }

    out.push_str("  </div>\n");
    out.push_str("</body>\n");
    out.push_str("</html>\n");
    out
}
