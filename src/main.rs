mod epub;
mod json;
mod ledger;
mod nlp;
mod validate;
mod xhtml;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

use json::Json;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help" | "help") {
        print_usage();
        return;
    }

    let res = match args[0].as_str() {
        "ingest" => cmd_ingest(&args[1..]),
        "ingest-epub" => cmd_ingest_epub(&args[1..]),
        "plan" => cmd_plan(&args[1..]),
        "prompt" => cmd_prompt(&args[1..]),
        "validate" => cmd_validate(&args[1..]),
        "sync-ledger" => cmd_sync_ledger(&args[1..]),
        "build-epub" => cmd_build_epub(&args[1..]),
        "status" => cmd_status(&args[1..]),
        other => Err(format!("unknown subcommand '{}'", other)),
    };

    match res {
        Ok(msg) => {
            if !msg.is_empty() {
                println!("{}", msg);
            }
        }
        Err(e) => {
            eprintln!("error: {}", e);
            process::exit(1);
        }
    }
}

fn print_usage() {
    println!(
        r#"intercalat — Progressive English -> German Book Pipeline (BOOX Picco Edition)

USAGE:
  intercalat ingest --book <dir>
  intercalat ingest-epub --epub <file.epub> --book <dir>
  intercalat plan --book <dir> [--seed data/a1_core_vocab.tsv] [--ramp fast|gradual|slow]
  intercalat prompt --book <dir> (--chapter <N> | --chapters <1,2,3> | --all)
  intercalat validate --book <dir> (--chapter <N> | --all) [--vocab-format table|list]
  intercalat sync-ledger --book <dir>
  intercalat build-epub --book <dir> --output <file.epub> [--chapters <1,2,3>] [--suffix "Preview"] [--cover <cover.jpg>]
  intercalat status --book <dir>
"#
    );
}

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].clone())
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn require_book(args: &[String]) -> Result<PathBuf, String> {
    arg_value(args, "--book")
        .map(PathBuf::from)
        .ok_or_else(|| "missing required --book <dir>".to_string())
}

fn parse_chapter_list(s: &str) -> Result<Vec<usize>, String> {
    let mut out = Vec::new();
    for part in s.split(',') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        let n: usize = p
            .parse()
            .map_err(|_| format!("invalid chapter number '{}'", p))?;
        out.push(n);
    }
    Ok(out)
}

fn cmd_ingest(args: &[String]) -> Result<String, String> {
    let book_dir = require_book(args)?;
    let slug = book_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("book")
        .to_string();

    let epub_root = book_dir.join("source/src/epub");
    let opf_path = epub_root.join("content.opf");
    let meta = xhtml::parse_opf(&opf_path, &slug)?;

    let mut chapters = Vec::new();
    let mut total_words = 0usize;

    for (idx, rel_href) in meta.source_chapters.iter().enumerate() {
        let ch_path = epub_root.join(rel_href);
        let parsed = xhtml::parse_chapter_xhtml(&ch_path, idx + 1)?;
        total_words += parsed.word_count;
        chapters.push(parsed);
    }

    let work_dir = book_dir.join("work");
    fs::create_dir_all(&work_dir).map_err(|e| e.to_string())?;

    let chapters_json = Json::Array(
        chapters
            .iter()
            .map(|c| {
                let blocks_json = Json::Array(
                    c.blocks
                        .iter()
                        .map(|b| {
                            json::obj(vec![
                                ("index", Json::Number(b.index as f64)),
                                ("kind", Json::String(b.kind.clone())),
                                ("text", Json::String(b.text.clone())),
                                ("html", Json::String(b.html.clone())),
                            ])
                        })
                        .collect(),
                );
                json::obj(vec![
                    ("number", Json::Number(c.number as f64)),
                    ("ordinal", Json::String(c.ordinal.clone())),
                    ("title", Json::String(c.title.clone())),
                    ("source_file", Json::String(c.source_file.clone())),
                    ("word_count", Json::Number(c.word_count as f64)),
                    ("blocks", blocks_json),
                ])
            })
            .collect(),
    );

    let book_doc = json::obj(vec![
        ("slug", Json::String(meta.slug)),
        ("title", Json::String(meta.title.clone())),
        ("author", Json::String(meta.author.clone())),
        ("total_chapters", Json::Number(chapters.len() as f64)),
        ("total_words", Json::Number(total_words as f64)),
        ("chapters", chapters_json),
    ]);

    let out_path = work_dir.join("book.json");
    fs::write(&out_path, book_doc.to_pretty_string()).map_err(|e| e.to_string())?;

    Ok(format!(
        "Ingested '{}' by {} -> {} ({} chapters, {} words)",
        meta.title,
        meta.author,
        out_path.display(),
        chapters.len(),
        total_words
    ))
}

fn cmd_ingest_epub(args: &[String]) -> Result<String, String> {
    let book_dir = require_book(args)?;
    let epub_path = arg_value(args, "--epub")
        .map(PathBuf::from)
        .ok_or_else(|| "missing required --epub <file.epub>".to_string())?;
    let slug = book_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("book")
        .to_string();

    let source_dir = book_dir.join("source");
    fs::create_dir_all(&source_dir).map_err(|e| e.to_string())?;

    // Unpack EPUB using unzip (or python3 zipfile fallback)
    let status = process::Command::new("unzip")
        .args(["-q", "-o"])
        .arg(&epub_path)
        .arg("-d")
        .arg(&source_dir)
        .status();
    let unpacked = match status {
        Ok(s) if s.success() => true,
        _ => process::Command::new("python3")
            .args(["-m", "zipfile", "-e"])
            .arg(&epub_path)
            .arg(&source_dir)
            .status()
            .map(|s| s.success())
            .unwrap_or(false),
    };
    if !unpacked {
        return Err(format!("failed to unpack {}", epub_path.display()));
    }

    let meta = xhtml::parse_generic_epub_source(&source_dir, &slug)?;
    let mut chapters = Vec::new();
    let mut total_words = 0usize;

    for (idx, rel_href) in meta.source_chapters.iter().enumerate() {
        let ch_path = meta.opf_dir.join(rel_href);
        let parsed = xhtml::parse_chapter_xhtml(&ch_path, idx + 1)?;
        if parsed.word_count == 0 {
            continue;
        }
        total_words += parsed.word_count;
        chapters.push(parsed);
    }

    // Re-number sequentially after dropping any empty pages
    for (i, ch) in chapters.iter_mut().enumerate() {
        ch.number = i + 1;
        if ch.ordinal.chars().all(|c| c.is_ascii_digit()) {
            ch.ordinal = (i + 1).to_string();
        }
    }

    let work_dir = book_dir.join("work");
    fs::create_dir_all(&work_dir).map_err(|e| e.to_string())?;

    // Copy existing raster cover if present
    let mut cover_note = "no raster cover found".to_string();
    if let Some(ref cov) = meta.cover_image {
        let ext = cov.extension().and_then(|s| s.to_str()).unwrap_or("jpg");
        let dest = work_dir.join(format!("source-cover.{}", ext));
        fs::copy(cov, &dest).map_err(|e| e.to_string())?;
        cover_note = format!("extracted existing cover -> {}", dest.display());
    }

    let chapters_json = Json::Array(
        chapters
            .iter()
            .map(|c| {
                let blocks_json = Json::Array(
                    c.blocks
                        .iter()
                        .map(|b| {
                            json::obj(vec![
                                ("index", Json::Number(b.index as f64)),
                                ("kind", Json::String(b.kind.clone())),
                                ("text", Json::String(b.text.clone())),
                                ("html", Json::String(b.html.clone())),
                            ])
                        })
                        .collect(),
                );
                json::obj(vec![
                    ("number", Json::Number(c.number as f64)),
                    ("ordinal", Json::String(c.ordinal.clone())),
                    ("title", Json::String(c.title.clone())),
                    ("source_file", Json::String(c.source_file.clone())),
                    ("word_count", Json::Number(c.word_count as f64)),
                    ("blocks", blocks_json),
                ])
            })
            .collect(),
    );

    let book_doc = json::obj(vec![
        ("slug", Json::String(meta.slug)),
        ("title", Json::String(meta.title.clone())),
        ("author", Json::String(meta.author.clone())),
        ("total_chapters", Json::Number(chapters.len() as f64)),
        ("total_words", Json::Number(total_words as f64)),
        ("chapters", chapters_json),
    ]);

    let out_path = work_dir.join("book.json");
    fs::write(&out_path, book_doc.to_pretty_string()).map_err(|e| e.to_string())?;

    let mut summary = format!(
        "Ingested EPUB '{}' by {} -> {} ({} chapters, {} words; {})\n",
        meta.title,
        meta.author,
        out_path.display(),
        chapters.len(),
        total_words,
        cover_note
    );
    for c in &chapters {
        summary.push_str(&format!(
            "  Ch {:02}: {} ({} words, {} blocks)\n",
            c.number,
            c.title,
            c.word_count,
            c.blocks.len()
        ));
    }
    Ok(summary)
}

fn cmd_plan(args: &[String]) -> Result<String, String> {
    let book_dir = require_book(args)?;
    let seed_path = arg_value(args, "--seed")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("data/a1_core_vocab.tsv"));
    let ramp = arg_value(args, "--ramp").unwrap_or_else(|| "fast".to_string());
    ledger::build_vocab_plan(&book_dir, &seed_path, &ramp)
}

fn cmd_prompt(args: &[String]) -> Result<String, String> {
    let book_dir = require_book(args)?;
    let targets = resolve_chapters(&book_dir, args)?;
    let mut lines = Vec::new();
    for ch in targets {
        lines.push(ledger::generate_chapter_prompt(&book_dir, ch)?);
    }
    Ok(lines.join("\n"))
}

fn cmd_validate(args: &[String]) -> Result<String, String> {
    let book_dir = require_book(args)?;
    let targets = resolve_chapters(&book_dir, args)?;
    let vocab_format = arg_value(args, "--vocab-format").unwrap_or_else(|| "table".to_string());
    let mut lines = Vec::new();
    let mut any_failed = false;

    for ch in targets {
        let tr_path = book_dir.join(format!("work/chapters/chapter-{:02}.json", ch));
        if !tr_path.exists() && has_flag(args, "--all") {
            continue;
        }
        let res = validate::validate_chapter(&book_dir, ch, &vocab_format)?;
        lines.push(res.summary_line);
        for err in &res.errors {
            lines.push(format!("  ERROR: {}", err));
        }
        for warn in &res.warnings {
            lines.push(format!("  WARN:  {}", warn));
        }
        if !res.passed {
            any_failed = true;
        }
    }

    if any_failed {
        Err(lines.join("\n"))
    } else {
        Ok(lines.join("\n"))
    }
}

fn cmd_sync_ledger(args: &[String]) -> Result<String, String> {
    let book_dir = require_book(args)?;
    ledger::sync_ledger(&book_dir)
}

fn cmd_build_epub(args: &[String]) -> Result<String, String> {
    let book_dir = require_book(args)?;
    let output_path = arg_value(args, "--output")
        .map(PathBuf::from)
        .ok_or_else(|| "missing required --output <file.epub>".to_string())?;
    let filter = match arg_value(args, "--chapters") {
        Some(s) => Some(parse_chapter_list(&s)?),
        None => None,
    };
    let suffix = arg_value(args, "--suffix");
    let cover = arg_value(args, "--cover").map(PathBuf::from);
    epub::build_picco_epub(
        &book_dir,
        &output_path,
        filter.as_deref(),
        suffix.as_deref(),
        cover.as_deref(),
    )
}

fn cmd_status(args: &[String]) -> Result<String, String> {
    let book_dir = require_book(args)?;
    let plan_raw = fs::read_to_string(book_dir.join("work/vocab_plan.json"))
        .map_err(|e| format!("failed to read work/vocab_plan.json: {}", e))?;
    let plan = json::parse(&plan_raw).map_err(|e| e.to_string())?;
    let total = plan
        .get("total_chapters")
        .and_then(|v| v.as_usize())
        .unwrap_or(0);

    let mut out = format!("Status for {} ({} chapters):\n", book_dir.display(), total);
    let mut done = 0usize;
    for ch in 1..=total {
        let rep_path = book_dir.join(format!("work/chapters/chapter-{:02}.report.json", ch));
        if rep_path.exists() {
            let raw = fs::read_to_string(&rep_path).map_err(|e| e.to_string())?;
            if let Ok(rep) = json::parse(&raw) {
                let passed = rep.get("passed").and_then(|v| v.as_bool()).unwrap_or(false);
                let pct = rep.get("german_token_pct").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let nw = rep.get("new_words_count").and_then(|v| v.as_usize()).unwrap_or(0);
                let phase = rep.get("phase").and_then(|v| v.as_str()).unwrap_or("");
                if passed {
                    done += 1;
                }
                out.push_str(&format!(
                    "  Ch {:02}: {:4} | {:15} | {:5.1}% DE | +{:3} new words\n",
                    ch,
                    if passed { "DONE" } else { "FAIL" },
                    phase,
                    pct,
                    nw
                ));
            }
        } else {
            out.push_str(&format!("  Ch {:02}: pending\n", ch));
        }
    }
    out.push_str(&format!("Completed: {}/{}\n", done, total));
    Ok(out)
}

fn resolve_chapters(book_dir: &Path, args: &[String]) -> Result<Vec<usize>, String> {
    if let Some(ch_s) = arg_value(args, "--chapter") {
        let n: usize = ch_s
            .parse()
            .map_err(|_| format!("invalid --chapter '{}'", ch_s))?;
        return Ok(vec![n]);
    }
    if let Some(list_s) = arg_value(args, "--chapters") {
        return parse_chapter_list(&list_s);
    }
    if has_flag(args, "--all") {
        let raw = fs::read_to_string(book_dir.join("work/book.json"))
            .map_err(|e| format!("failed to read work/book.json: {}", e))?;
        let book = json::parse(&raw).map_err(|e| e.to_string())?;
        let total = book
            .get("total_chapters")
            .and_then(|v| v.as_usize())
            .unwrap_or(0);
        return Ok((1..=total).collect());
    }
    Err("specify --chapter <N>, --chapters <1,2,3>, or --all".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_roundtrip_unicode() {
        let orig = json::obj(vec![
            ("word", Json::String("die Straße — „hässlich“".to_string())),
            ("count", Json::Number(42.0)),
            ("ok", Json::Bool(true)),
        ]);
        let s = orig.to_pretty_string();
        let parsed = json::parse(&s).expect("parse");
        assert_eq!(orig, parsed);
    }

    #[test]
    fn picco_html_validator() {
        assert!(xhtml::validate_picco_inline_html("I saw <em>die Stadt</em>.").is_empty());
        assert!(!xhtml::validate_picco_inline_html("I saw <em>die Stadt </em>.").is_empty());
        assert!(!xhtml::validate_picco_inline_html("<span>bad</span>").is_empty());
        assert!(!xhtml::validate_picco_inline_html("<em>unclosed").is_empty());
    }

    #[test]
    fn lemmatizer_basic() {
        assert_eq!(nlp::lemmatize_en("cities"), "city");
        assert_eq!(nlp::lemmatize_en("stopped"), "stop");
        assert_eq!(nlp::lemmatize_en("smiled"), "smile");
        assert_eq!(nlp::lemmatize_en("policemen"), "policeman");
    }
}
