use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct BookMetadata {
    pub title: String,
    pub author: String,
    pub slug: String,
    pub source_chapters: Vec<String>,
    pub opf_dir: PathBuf,
    pub cover_image: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct TextBlock {
    pub index: usize,
    pub kind: String, // "paragraph" | "separator" | "blockquote"
    pub text: String, // plain text for analysis
    pub html: String, // minimal safe inline html (<em>/<strong>)
}

#[derive(Debug, Clone)]
pub struct ParsedChapter {
    pub number: usize,
    pub ordinal: String,
    pub title: String,
    pub source_file: String,
    pub blocks: Vec<TextBlock>,
    pub word_count: usize,
}

/// Extract basic metadata and chapter spine order from Standard Ebooks `content.opf`.
pub fn parse_opf(opf_path: &Path, slug: &str) -> Result<BookMetadata, String> {
    let raw = fs::read_to_string(opf_path)
        .map_err(|e| format!("failed to read {}: {}", opf_path.display(), e))?;

    let title = extract_tag_text(&raw, "dc:title").unwrap_or_else(|| slug.to_string());
    let author = extract_tag_text(&raw, "dc:creator").unwrap_or_else(|| "Unknown".to_string());

    // Find all manifest items matching text/chapter-*.xhtml in order of appearance, or numeric order
    let mut chapters = Vec::new();
    let mut rest = raw.as_str();
    while let Some(pos) = rest.find("href=\"text/chapter-") {
        rest = &rest[pos + 6..];
        if let Some(end) = rest.find('"') {
            let href = &rest[..end];
            if href.ends_with(".xhtml") && !chapters.iter().any(|c| c == href) {
                chapters.push(href.to_string());
            }
            rest = &rest[end + 1..];
        } else {
            break;
        }
    }

    // Sort by chapter number just in case manifest order differs
    chapters.sort_by_key(|h| extract_chapter_num(h));

    if chapters.is_empty() {
        return Err(format!("no chapter-*.xhtml entries found in {}", opf_path.display()));
    }

    Ok(BookMetadata {
        title: clean_text(&title),
        author: clean_text(&author),
        slug: slug.to_string(),
        source_chapters: chapters,
        opf_dir: opf_path.parent().unwrap_or_else(|| Path::new(".")).to_path_buf(),
        cover_image: None,
    })
}

/// Locate the OPF path from `META-INF/container.xml` and parse any standard/commercial DRM-free EPUB.
pub fn parse_generic_epub_source(source_dir: &Path, slug: &str) -> Result<BookMetadata, String> {
    let container_path = source_dir.join("META-INF/container.xml");
    let container = fs::read_to_string(&container_path)
        .map_err(|e| format!("failed to read {}: {}", container_path.display(), e))?;

    let opf_rel = extract_attr(&container, "full-path")
        .ok_or("META-INF/container.xml missing full-path attribute")?;
    let opf_path = source_dir.join(&opf_rel);
    let opf_dir = opf_path.parent().unwrap_or(source_dir).to_path_buf();

    let raw = fs::read_to_string(&opf_path)
        .map_err(|e| format!("failed to read {}: {}", opf_path.display(), e))?;

    let title = extract_tag_text(&raw, "dc:title").unwrap_or_else(|| slug.to_string());
    let author = extract_tag_text(&raw, "dc:creator").unwrap_or_else(|| "Unknown".to_string());

    // Parse <manifest> items: id -> (href, media_type, is_cover_prop)
    let mut manifest: HashMap<String, (String, String)> = HashMap::new();
    let mut cover_id: Option<String> = None;

    // Check <meta name="cover" content="..."/> (both attribute orderings)
    let mut rest = raw.as_str();
    while let Some(pos) = rest.find("<meta ") {
        let after = &rest[pos..];
        let Some(gt) = after.find('>') else { break };
        let tag = &after[..=gt];
        if extract_attr(tag, "name").as_deref() == Some("cover") {
            if let Some(cid) = extract_attr(tag, "content") {
                cover_id = Some(cid);
            }
        }
        rest = &after[gt + 1..];
    }

    rest = raw.as_str();
    while let Some(pos) = rest.find("<item ") {
        let after = &rest[pos..];
        let Some(gt) = after.find('>') else { break };
        let tag = &after[..=gt];
        if let (Some(id), Some(href)) = (extract_attr(tag, "id"), extract_attr(tag, "href")) {
            let mt = extract_attr(tag, "media-type").unwrap_or_default();
            if extract_attr(tag, "properties")
                .map(|p| p.contains("cover-image"))
                .unwrap_or(false)
            {
                cover_id = Some(id.clone());
            }
            manifest.insert(id, (percent_decode(&href), mt));
        }
        rest = &after[gt + 1..];
    }

    let cover_image = cover_id
        .and_then(|cid| manifest.get(&cid))
        .filter(|(_, mt)| mt == "image/jpeg" || mt == "image/png")
        .map(|(href, _)| opf_dir.join(href))
        .filter(|p| p.exists());

    // Parse <spine> itemrefs in exact reading order
    let mut chapters = Vec::new();
    let spine_slice = match raw.find("<spine") {
        Some(s) => {
            let after = &raw[s..];
            let end = after.find("</spine>").unwrap_or(after.len());
            &after[..end]
        }
        None => "",
    };

    rest = spine_slice;
    while let Some(pos) = rest.find("<itemref ") {
        let after = &rest[pos..];
        let Some(gt) = after.find('>') else { break };
        let tag = &after[..=gt];
        if let Some(idref) = extract_attr(tag, "idref") {
            if let Some((href, mt)) = manifest.get(&idref) {
                if mt.contains("html") && !is_front_or_back_matter(href) {
                    chapters.push(href.clone());
                }
            }
        }
        rest = &after[gt + 1..];
    }

    if chapters.is_empty() {
        return Err(format!("no narrative chapter HTML files found in {}", opf_path.display()));
    }

    Ok(BookMetadata {
        title: clean_text(&title),
        author: clean_text(&author),
        slug: slug.to_string(),
        source_chapters: chapters,
        opf_dir,
        cover_image,
    })
}

fn is_front_or_back_matter(href: &str) -> bool {
    let lower = href.to_ascii_lowercase();
    let fname = lower.rsplit('/').next().unwrap_or(&lower);
    let skip_tokens = [
        "cover",
        "titlepage",
        "halftitle",
        "toc",
        "nav",
        "copyright",
        "colophon",
        "backmatter",
        "frontmatter",
        "imprint",
        "dedication",
        "uncopyright",
        "acknowledg",
        "about",
        "alsoby",
        "also_by",
        "praise",
        "blurb",
        "adcard",
    ];
    skip_tokens.iter().any(|tok| fname.contains(tok))
}

fn extract_attr(tag: &str, attr: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let needle = format!("{}={}", attr, quote);
        if let Some(pos) = tag.find(&needle) {
            let after = &tag[pos + needle.len()..];
            if let Some(end) = after.find(quote) {
                return Some(decode_xml_entities(&after[..end]));
            }
        }
    }
    None
}

fn percent_decode(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

fn extract_chapter_num(href: &str) -> usize {
    let digits: String = href.chars().filter(|c| c.is_ascii_digit()).collect();
    digits.parse().unwrap_or(0)
}

fn extract_tag_text(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{}", tag);
    let start = xml.find(&open)?;
    let after_open = &xml[start..];
    let gt = after_open.find('>')?;
    let content = &after_open[gt + 1..];
    let close = format!("</{}>", tag);
    let end = content.find(&close)?;
    Some(decode_xml_entities(&content[..end]).trim().to_string())
}

/// Parse a Standard Ebooks chapter XHTML file into clean, Picco-ready blocks.
pub fn parse_chapter_xhtml(path: &Path, number: usize) -> Result<ParsedChapter, String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("failed to read {}: {}", path.display(), e))?;

    let head_title = extract_tag_text(&raw, "title").unwrap_or_else(|| format!("Chapter {}", number));

    // Extract body content
    let body = match raw.find("<body") {
        Some(pos) => {
            let after = &raw[pos..];
            let gt = after.find('>').ok_or("malformed <body>")?;
            let inner = &after[gt + 1..];
            let end = inner.find("</body>").unwrap_or(inner.len());
            &inner[..end]
        }
        None => raw.as_str(),
    };

    let mut ordinal = String::new();
    let mut chapter_title = head_title.clone();

    // Parse optional <hgroup>
    let mut scan_from = 0usize;
    if let Some(hg_start) = body.find("<hgroup") {
        if let Some(hg_end_rel) = body[hg_start..].find("</hgroup>") {
            let hg = &body[hg_start..hg_start + hg_end_rel + "</hgroup>".len()];
            if let Some(h2) = extract_tag_text(hg, "h2") {
                ordinal = clean_text(&strip_tags(&h2));
            }
            if let Some(pt) = extract_tag_text(hg, "p") {
                chapter_title = clean_text(&strip_tags(&pt));
            }
            scan_from = hg_start + hg_end_rel + "</hgroup>".len();
        }
    } else if let Some((h_start, h_end, h_tag)) = find_first_heading(body) {
        let h_chunk = &body[h_start..h_end];
        let heading_clean = clean_text(&strip_tags(h_chunk));
        if !heading_clean.is_empty() {
            // If heading is just a Roman/Arabic numeral, use as ordinal; otherwise as chapter title
            let is_pure_ordinal = heading_clean
                .chars()
                .all(|c| matches!(c, 'I' | 'V' | 'X' | 'L' | 'C' | '0'..='9'));
            if is_pure_ordinal {
                ordinal = heading_clean;
            } else {
                chapter_title = heading_clean;
            }
        }
        let _ = h_tag;
        scan_from = h_end;
    }

    if ordinal.is_empty() {
        ordinal = number.to_string();
    }

    let mut blocks = Vec::new();
    let mut cursor = scan_from;
    let bytes = body.as_bytes();

    while cursor < bytes.len() {
        // Find next block tag: <p, <hr, <blockquote
        let rest = &body[cursor..];
        let next_p = find_tag_start(rest, "p");
        let next_hr = find_tag_start(rest, "hr");
        let next_bq = find_tag_start(rest, "blockquote");

        let mut candidates: Vec<(usize, &str)> = Vec::new();
        if let Some(i) = next_p {
            candidates.push((i, "p"));
        }
        if let Some(i) = next_hr {
            candidates.push((i, "hr"));
        }
        if let Some(i) = next_bq {
            candidates.push((i, "blockquote"));
        }
        candidates.sort_by_key(|(i, _)| *i);

        let Some((rel_pos, tag)) = candidates.first().copied() else {
            break;
        };

        let abs_pos = cursor + rel_pos;
        match tag {
            "hr" => {
                if let Some(gt) = body[abs_pos..].find('>') {
                    blocks.push(TextBlock {
                        index: blocks.len(),
                        kind: "separator".to_string(),
                        text: String::new(),
                        html: String::new(),
                    });
                    cursor = abs_pos + gt + 1;
                } else {
                    break;
                }
            }
            "p" => {
                if let Some(gt) = body[abs_pos..].find('>') {
                    let inner_start = abs_pos + gt + 1;
                    if let Some(close_rel) = body[inner_start..].find("</p>") {
                        let raw_inner = &body[inner_start..inner_start + close_rel];
                        let safe_html = sanitize_inline_html(raw_inner);
                        let plain = clean_text(&strip_tags(&safe_html));
                        if !plain.is_empty() {
                            blocks.push(TextBlock {
                                index: blocks.len(),
                                kind: "paragraph".to_string(),
                                text: plain,
                                html: safe_html,
                            });
                        }
                        cursor = inner_start + close_rel + "</p>".len();
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
            "blockquote" => {
                if let Some(gt) = body[abs_pos..].find('>') {
                    let inner_start = abs_pos + gt + 1;
                    if let Some(close_rel) = body[inner_start..].find("</blockquote>") {
                        let raw_inner = &body[inner_start..inner_start + close_rel];
                        // Collect inner <p>s or raw text
                        let safe_html = sanitize_inline_html(raw_inner);
                        let plain = clean_text(&strip_tags(&safe_html));
                        if !plain.is_empty() {
                            blocks.push(TextBlock {
                                index: blocks.len(),
                                kind: "blockquote".to_string(),
                                text: plain,
                                html: safe_html,
                            });
                        }
                        cursor = inner_start + close_rel + "</blockquote>".len();
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
            _ => break,
        }
    }

    let word_count = blocks
        .iter()
        .map(|b| b.text.split_whitespace().count())
        .sum();

    Ok(ParsedChapter {
        number,
        ordinal,
        title: chapter_title,
        source_file: path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string(),
        blocks,
        word_count,
    })
}

fn find_first_heading(body: &str) -> Option<(usize, usize, &'static str)> {
    let mut best: Option<(usize, usize, &'static str)> = None;
    for tag in ["h1", "h2", "h3"] {
        if let Some(start) = find_tag_start(body, tag) {
            let close = format!("</{}>", tag);
            if let Some(end_rel) = body[start..].find(&close) {
                let end = start + end_rel + close.len();
                if best.map(|(b, _, _)| start < b).unwrap_or(true) {
                    best = Some((start, end, tag));
                }
            }
        }
    }
    best
}

fn find_tag_start(s: &str, tag: &str) -> Option<usize> {
    let needle = format!("<{}", tag);
    let mut offset = 0;
    while let Some(pos) = s[offset..].find(&needle) {
        let abs = offset + pos;
        let after = s.as_bytes().get(abs + needle.len()).copied();
        if matches!(after, Some(b'>' | b' ' | b'\t' | b'\n' | b'\r' | b'/')) {
            return Some(abs);
        }
        offset = abs + needle.len();
    }
    None
}

/// Convert Standard Ebooks inline markup into Picco-safe minimal HTML (`<em>`, `<strong>`, plain UTF-8).
pub fn sanitize_inline_html(raw: &str) -> String {
    let mut out = String::new();
    let mut i = 0;
    let bytes = raw.as_bytes();

    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(gt_rel) = raw[i..].find('>') {
                let tag_body = raw[i + 1..i + gt_rel].trim();
                let is_close = tag_body.starts_with('/');
                let name = tag_body
                    .trim_start_matches('/')
                    .split(|c: char| c.is_whitespace() || c == '/')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();

                match (is_close, name.as_str()) {
                    (false, "em" | "i") => out.push_str("<em>"),
                    (true, "em" | "i") => out.push_str("</em>"),
                    (false, "strong" | "b") => out.push_str("<strong>"),
                    (true, "strong" | "b") => out.push_str("</strong>"),
                    (false, "br") => out.push(' '),
                    (true, "p") => out.push(' '),
                    _ => {} // strip <abbr>, <span>, etc., keeping inner text
                }
                i += gt_rel + 1;
                continue;
            }
        }
        let next_lt = raw[i..].find('<').map(|p| i + p).unwrap_or(bytes.len());
        let text_chunk = decode_xml_entities(&raw[i..next_lt]);
        let cleaned = normalize_picco_typography(&text_chunk);
        out.push_str(&escape_xml_text(&cleaned));
        i = next_lt;
    }

    collapse_spaces_preserving_tags(&out)
}

/// Strip Standard Ebooks invisible joiners / hair spaces that cause orphan-punctuation bugs on Picco.
pub fn normalize_picco_typography(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\u{2060}' | '\u{FEFF}' | '\u{200A}' | '\u{2009}' => {} // word joiner, BOM, hair/thin space
            '\u{00A0}' => out.push(' '), // NBSP -> regular space for safer narrow-screen reflow
            '\t' | '\n' | '\r' => out.push(' '),
            _ => out.push(ch),
        }
    }
    out
}

pub fn clean_text(s: &str) -> String {
    let norm = normalize_picco_typography(s);
    norm.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn collapse_spaces_preserving_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = false;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    out.trim().to_string()
}

pub fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    decode_xml_entities(&out)
}

pub fn decode_xml_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let bytes = s.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(semi) = s[i..].find(';') {
                let ent = &s[i + 1..i + semi];
                let decoded = match ent {
                    "amp" => Some("&".to_string()),
                    "lt" => Some("<".to_string()),
                    "gt" => Some(">".to_string()),
                    "quot" => Some("\"".to_string()),
                    "apos" => Some("'".to_string()),
                    "nbsp" => Some(" ".to_string()),
                    "mdash" => Some("—".to_string()),
                    "ndash" => Some("–".to_string()),
                    "hellip" => Some("…".to_string()),
                    "ldquo" => Some("“".to_string()),
                    "rdquo" => Some("”".to_string()),
                    "lsquo" => Some("‘".to_string()),
                    "rsquo" => Some("’".to_string()),
                    _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                        u32::from_str_radix(&ent[2..], 16)
                            .ok()
                            .and_then(char::from_u32)
                            .map(|c| c.to_string())
                    }
                    _ if ent.starts_with('#') => ent[1..]
                        .parse::<u32>()
                        .ok()
                        .and_then(char::from_u32)
                        .map(|c| c.to_string()),
                    _ => None,
                };
                if let Some(d) = decoded {
                    out.push_str(&d);
                    i += semi + 1;
                    continue;
                }
            }
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn escape_xml_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn escape_xml_attr(s: &str) -> String {
    escape_xml_text(s).replace('"', "&quot;")
}

/// Validate that inline HTML contains only Picco-whitelisted tags (`<em>`, `<strong>`),
/// is balanced, and has no stray spaces inside tags.
pub fn validate_picco_inline_html(html: &str) -> Vec<String> {
    let mut errors = Vec::new();
    let mut stack: Vec<String> = Vec::new();
    let mut i = 0;
    let bytes = html.as_bytes();

    while i < bytes.len() {
        if bytes[i] == b'<' {
            let Some(gt_rel) = html[i..].find('>') else {
                errors.push("unclosed '<' tag".to_string());
                break;
            };
            let inner = &html[i + 1..i + gt_rel];
            if inner.is_empty() {
                errors.push("empty '<>' tag".to_string());
            } else if let Some(name) = inner.strip_prefix('/') {
                if !matches!(name, "em" | "strong") {
                    errors.push(format!("forbidden closing tag </{}>", name));
                } else if stack.last().map(|s| s.as_str()) != Some(name) {
                    errors.push(format!("mismatched closing tag </{}>", name));
                } else {
                    stack.pop();
                }
            } else if matches!(inner, "em" | "strong") {
                stack.push(inner.to_string());
            } else {
                errors.push(format!("forbidden tag <{}> (only <em> and <strong> allowed)", inner));
            }
            i += gt_rel + 1;
        } else if bytes[i] == b'&' {
            // Check valid XML entity
            let rest = &html[i..];
            let valid = rest.starts_with("&amp;")
                || rest.starts_with("&lt;")
                || rest.starts_with("&gt;")
                || rest.starts_with("&quot;")
                || rest.starts_with("&apos;")
                || rest.starts_with("&#");
            if !valid {
                errors.push("unescaped '&' or HTML named entity (use raw UTF-8 or &amp;)".to_string());
            }
            i += 1;
        } else {
            i += 1;
        }
    }

    if !stack.is_empty() {
        errors.push(format!("unclosed tag(s): {:?}", stack));
    }

    if html.contains("<em> ") || html.contains(" </em>") {
        errors.push("leading or trailing space inside <em>...</em>".to_string());
    }

    errors
}
