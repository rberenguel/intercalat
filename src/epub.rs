use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use crate::json;
use crate::xhtml;

struct ZipEntry {
    name: String,
    data: Vec<u8>,
}

/// Pure-Rust ZIP writer (Method 0 STORED, CRC-32 verified).
/// Per EPUB OCF spec, STORED entries are 100% valid, fast on embedded e-readers (BOOX Picco),
/// and guarantee `mimetype` is stored uncompressed as entry #0 with zero extra field.
fn write_zip(path: &Path, entries: &[ZipEntry]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {}", parent.display(), e))?;
    }
    let mut file = File::create(path)
        .map_err(|e| format!("failed to create {}: {}", path.display(), e))?;

    let mut central_dir = Vec::new();
    let mut offset: u32 = 0;

    for entry in entries {
        let name_bytes = entry.name.as_bytes();
        let crc = crc32(&entry.data);
        let size = entry.data.len() as u32;

        // Local file header (30 bytes + name)
        let mut lfh = Vec::with_capacity(30 + name_bytes.len());
        lfh.extend_from_slice(&0x04034b50u32.to_le_bytes()); // signature
        lfh.extend_from_slice(&20u16.to_le_bytes()); // version needed (2.0)
        lfh.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 filename flag
        lfh.extend_from_slice(&0u16.to_le_bytes()); // compression method: 0 = STORED
        lfh.extend_from_slice(&0u16.to_le_bytes()); // mod time
        lfh.extend_from_slice(&0x5821u16.to_le_bytes()); // mod date
        lfh.extend_from_slice(&crc.to_le_bytes());
        lfh.extend_from_slice(&size.to_le_bytes()); // compressed size
        lfh.extend_from_slice(&size.to_le_bytes()); // uncompressed size
        lfh.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        lfh.extend_from_slice(&0u16.to_le_bytes()); // extra len = 0 (critical for EPUB mimetype!)
        lfh.extend_from_slice(name_bytes);

        file.write_all(&lfh).map_err(|e| e.to_string())?;
        file.write_all(&entry.data).map_err(|e| e.to_string())?;

        // Central directory header (46 bytes + name)
        central_dir.extend_from_slice(&0x02014b50u32.to_le_bytes()); // signature
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central_dir.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // method: STORED
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // mod time
        central_dir.extend_from_slice(&0x5821u16.to_le_bytes()); // mod date
        central_dir.extend_from_slice(&crc.to_le_bytes());
        central_dir.extend_from_slice(&size.to_le_bytes());
        central_dir.extend_from_slice(&size.to_le_bytes());
        central_dir.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // extra len
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // comment len
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // disk start
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central_dir.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central_dir.extend_from_slice(&offset.to_le_bytes()); // local header offset
        central_dir.extend_from_slice(name_bytes);

        offset = offset
            .checked_add(lfh.len() as u32 + size)
            .ok_or("ZIP archive exceeds 4GB")?;
    }

    let cd_size = central_dir.len() as u32;
    let cd_offset = offset;
    file.write_all(&central_dir).map_err(|e| e.to_string())?;

    // End of central directory record (22 bytes)
    let mut eocd = Vec::with_capacity(22);
    eocd.extend_from_slice(&0x06054b50u32.to_le_bytes());
    eocd.extend_from_slice(&0u16.to_le_bytes()); // disk number
    eocd.extend_from_slice(&0u16.to_le_bytes()); // cd start disk
    eocd.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    eocd.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    eocd.extend_from_slice(&cd_size.to_le_bytes());
    eocd.extend_from_slice(&cd_offset.to_le_bytes());
    eocd.extend_from_slice(&0u16.to_le_bytes()); // comment len
    file.write_all(&eocd).map_err(|e| e.to_string())?;

    Ok(())
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

/// Build a clean, minimal EPUB 2 + EPUB 3 compatible file tuned for the BOOX Picco (3.97" basic reader).
pub fn build_picco_epub(
    book_dir: &Path,
    output_path: &Path,
    chapter_filter: Option<&[usize]>,
    title_suffix: Option<&str>,
    cover_path: Option<&Path>,
) -> Result<String, String> {
    let book_raw = fs::read_to_string(book_dir.join("work/book.json"))
        .map_err(|e| format!("failed to read work/book.json: {}", e))?;
    let book = json::parse(&book_raw).map_err(|e| e.to_string())?;

    let base_title = book.get("title").and_then(|v| v.as_str()).unwrap_or("Book");
    let author = book.get("author").and_then(|v| v.as_str()).unwrap_or("Unknown");
    let slug = book.get("slug").and_then(|v| v.as_str()).unwrap_or("book");
    let full_title = match title_suffix {
        Some(suf) if !suf.is_empty() => format!("{} ({})", base_title, suf),
        _ => format!("{} (EN -> DE)", base_title),
    };

    let chapters_dir = book_dir.join("work/chapters");
    let src_chapters = book
        .get("chapters")
        .and_then(|v| v.as_array())
        .ok_or("book.json missing chapters")?;

    // Collect rendered XHTML chapters in order
    let mut included: Vec<(usize, String, String)> = Vec::new(); // (num, display_title, xhtml_content)
    for ch in src_chapters {
        let num = ch.get("number").and_then(|v| v.as_usize()).unwrap_or(0);
        if let Some(filter) = chapter_filter {
            if !filter.contains(&num) {
                continue;
            }
        }
        let xhtml_path = chapters_dir.join(format!("chapter-{:02}.xhtml", num));
        if !xhtml_path.exists() {
            if chapter_filter.is_some() {
                return Err(format!(
                    "requested chapter {} has not been validated/rendered yet ({})",
                    num,
                    xhtml_path.display()
                ));
            }
            continue;
        }
        let content = fs::read_to_string(&xhtml_path).map_err(|e| e.to_string())?;

        // Extract title from <title>...</title> in rendered XHTML
        let ch_title = extract_between(&content, "<title>", "</title>")
            .map(|s| xhtml::decode_xml_entities(&s))
            .unwrap_or_else(|| format!("Chapter {}", num));

        included.push((num, ch_title, content));
    }

    if included.is_empty() {
        return Err("no rendered chapters found in work/chapters/ — run validate first".to_string());
    }

    let uid = format!("urn:intercalat:{}:v1", slug);
    let mut entries = Vec::new();

    // 1. mimetype (MUST be first, uncompressed, no trailing newline)
    entries.push(ZipEntry {
        name: "mimetype".to_string(),
        data: b"application/epub+zip".to_vec(),
    });

    // 2. META-INF/container.xml
    let container_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>
"#;
    entries.push(ZipEntry {
        name: "META-INF/container.xml".to_string(),
        data: container_xml.as_bytes().to_vec(),
    });

    // 3. Minimal BOOX Picco CSS
    let style_css = r#"body {
  margin: 0;
  padding: 0;
  line-height: 1.4;
}
h1, h2, h3 {
  text-align: left;
  margin: 1em 0 0.6em 0;
  page-break-after: avoid;
}
p {
  margin: 0;
  text-indent: 1.2em;
}
p.first, .titlepage p, .stats p {
  text-indent: 0;
  margin-top: 0.4em;
}
blockquote {
  margin: 0.8em 1em;
}
hr {
  border: none;
  border-top: 1px solid #888;
  margin: 1.2em 25%;
}
.titlepage {
  margin-top: 2em;
}
.stats {
  margin-top: 1em;
}
.stats ul {
  margin: 0.4em 0 0.6em 1.2em;
  padding: 0;
}
.stats li {
  margin: 0.2em 0;
}
.stats .vocab {
  margin-top: 0.5em;
}
.vocab-table {
  width: 100%;
  border-collapse: collapse;
  margin-top: 0.4em;
}
.vocab-table td {
  vertical-align: top;
  text-align: left;
  padding: 0.2em 0.35em 0.2em 0;
  border-bottom: 1px solid #ccc;
}
.cover {
  margin: 0;
  padding: 0;
  text-align: center;
}
.cover img {
  max-width: 100%;
  max-height: 100%;
}
"#;
    entries.push(ZipEntry {
        name: "OEBPS/style.css".to_string(),
        data: style_css.as_bytes().to_vec(),
    });

    // Optional raster cover (JPEG/PNG — never SVG for BOOX Picco!)
    let mut cover_info: Option<(String, &'static str)> = None; // (href, media_type)
    if let Some(cp) = cover_path {
        let bytes = fs::read(cp)
            .map_err(|e| format!("failed to read cover image {}: {}", cp.display(), e))?;
        let ext = cp
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("jpg")
            .to_ascii_lowercase();
        let (href, media_type) = match ext.as_str() {
            "png" => ("cover.png".to_string(), "image/png"),
            _ => ("cover.jpg".to_string(), "image/jpeg"),
        };
        entries.push(ZipEntry {
            name: format!("OEBPS/{}", href),
            data: bytes,
        });
        let cover_xhtml = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.1//EN" "http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd">
<html xmlns="http://www.w3.org/1999/xhtml" xml:lang="en">
<head>
  <title>Cover</title>
  <link href="style.css" rel="stylesheet" type="text/css"/>
</head>
<body class="cover">
  <div><img src="{href}" alt="{title}"/></div>
</body>
</html>
"#,
            href = href,
            title = xhtml::escape_xml_attr(&full_title),
        );
        entries.push(ZipEntry {
            name: "OEBPS/cover.xhtml".to_string(),
            data: cover_xhtml.as_bytes().to_vec(),
        });
        cover_info = Some((href, media_type));
    }

    // 4. Clean text title page (no SVG!)
    let chapters_note = if included.len() < src_chapters.len() {
        let nums: Vec<String> = included.iter().map(|(n, _, _)| n.to_string()).collect();
        format!(
            "  <p>Preview edition — Chapters {} of {}.</p>\n",
            nums.join(", "),
            src_chapters.len()
        )
    } else {
        format!("  <p>Complete progressive edition ({} chapters).</p>\n", included.len())
    };
    let title_xhtml = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.1//EN" "http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd">
<html xmlns="http://www.w3.org/1999/xhtml" xml:lang="en">
<head>
  <title>{title}</title>
  <link href="style.css" rel="stylesheet" type="text/css"/>
</head>
<body class="titlepage">
  <h1>{title}</h1>
  <p><strong>{author}</strong></p>
  <hr/>
  <p>Progressive English to German vocabulary edition. Newly introduced German words are <em>italicized</em> on their first appearance only, then remain German throughout the book.</p>
{chapters_note}</body>
</html>
"#,
        title = xhtml::escape_xml_text(&full_title),
        author = xhtml::escape_xml_text(author),
        chapters_note = chapters_note,
    );
    entries.push(ZipEntry {
        name: "OEBPS/title.xhtml".to_string(),
        data: title_xhtml.as_bytes().to_vec(),
    });

    // 5. Chapter XHTML files
    for (num, _, content) in &included {
        entries.push(ZipEntry {
            name: format!("OEBPS/chapter-{:02}.xhtml", num),
            data: content.as_bytes().to_vec(),
        });
    }

    // 6. EPUB 2 toc.ncx (essential for basic readers like BOOX Picco!)
    let mut nav_points = String::new();
    nav_points.push_str(
        "    <navPoint id=\"nav-title\" playOrder=\"1\">\n      <navLabel><text>Title</text></navLabel>\n      <content src=\"title.xhtml\"/>\n    </navPoint>\n",
    );
    for (idx, (num, ch_title, _)) in included.iter().enumerate() {
        nav_points.push_str(&format!(
            "    <navPoint id=\"nav-ch-{:02}\" playOrder=\"{}\">\n      <navLabel><text>{}</text></navLabel>\n      <content src=\"chapter-{:02}.xhtml\"/>\n    </navPoint>\n",
            num,
            idx + 2,
            xhtml::escape_xml_text(ch_title),
            num
        ));
    }
    let toc_ncx = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1">
  <head>
    <meta name="dtb:uid" content="{uid}"/>
    <meta name="dtb:depth" content="1"/>
    <meta name="dtb:totalPageCount" content="0"/>
    <meta name="dtb:maxPageNumber" content="0"/>
  </head>
  <docTitle><text>{title}</text></docTitle>
  <navMap>
{nav_points}  </navMap>
</ncx>
"#,
        uid = xhtml::escape_xml_attr(&uid),
        title = xhtml::escape_xml_text(&full_title),
        nav_points = nav_points,
    );
    entries.push(ZipEntry {
        name: "OEBPS/toc.ncx".to_string(),
        data: toc_ncx.as_bytes().to_vec(),
    });

    // 7. EPUB 3 nav.xhtml (hybrid compatibility)
    let mut nav_lis = String::new();
    nav_lis.push_str("      <li><a href=\"title.xhtml\">Title</a></li>\n");
    for (num, ch_title, _) in &included {
        nav_lis.push_str(&format!(
            "      <li><a href=\"chapter-{:02}.xhtml\">{}</a></li>\n",
            num,
            xhtml::escape_xml_text(ch_title)
        ));
    }
    let nav_xhtml = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" xml:lang="de">
<head>
  <title>Contents</title>
  <link href="style.css" rel="stylesheet" type="text/css"/>
</head>
<body>
  <nav epub:type="toc" id="toc">
    <h1>Contents</h1>
    <ol>
{nav_lis}    </ol>
  </nav>
</body>
</html>
"#,
        nav_lis = nav_lis,
    );
    entries.push(ZipEntry {
        name: "OEBPS/nav.xhtml".to_string(),
        data: nav_xhtml.as_bytes().to_vec(),
    });

    // 8. OEBPS/content.opf (EPUB 2.0 + NCX spine — universally accepted by basic readers AND modern apps!)
    let mut manifest_items = String::new();
    let mut spine_items = String::new();
    let mut meta_cover = String::new();
    let mut guide_section = String::new();

    manifest_items.push_str("    <item id=\"ncx\" href=\"toc.ncx\" media-type=\"application/x-dtbncx+xml\"/>\n");
    manifest_items.push_str("    <item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\"/>\n");
    manifest_items.push_str("    <item id=\"style\" href=\"style.css\" media-type=\"text/css\"/>\n");

    if let Some((ref href, media_type)) = cover_info {
        meta_cover.push_str("    <meta name=\"cover\" content=\"cover-image\"/>\n");
        manifest_items.push_str(&format!(
            "    <item id=\"cover-image\" href=\"{}\" media-type=\"{}\"/>\n",
            href, media_type
        ));
        manifest_items.push_str("    <item id=\"cover\" href=\"cover.xhtml\" media-type=\"application/xhtml+xml\"/>\n");
        spine_items.push_str("    <itemref idref=\"cover\" linear=\"yes\"/>\n");
        guide_section.push_str("  <guide>\n    <reference type=\"cover\" title=\"Cover\" href=\"cover.xhtml\"/>\n  </guide>\n");
    }

    manifest_items.push_str("    <item id=\"title\" href=\"title.xhtml\" media-type=\"application/xhtml+xml\"/>\n");
    spine_items.push_str("    <itemref idref=\"title\"/>\n");

    for (num, _, _) in &included {
        manifest_items.push_str(&format!(
            "    <item id=\"ch-{:02}\" href=\"chapter-{:02}.xhtml\" media-type=\"application/xhtml+xml\"/>\n",
            num, num
        ));
        spine_items.push_str(&format!("    <itemref idref=\"ch-{:02}\"/>\n", num));
    }

    let content_opf = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="BookId">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf">
    <dc:title>{title}</dc:title>
    <dc:creator opf:role="aut">{author}</dc:creator>
    <dc:language>de</dc:language>
    <dc:language>en</dc:language>
    <dc:identifier id="BookId">{uid}</dc:identifier>
{meta_cover}  </metadata>
  <manifest>
{manifest_items}  </manifest>
  <spine toc="ncx">
{spine_items}  </spine>
{guide_section}</package>
"#,
        title = xhtml::escape_xml_text(&full_title),
        author = xhtml::escape_xml_text(author),
        uid = xhtml::escape_xml_text(&uid),
        meta_cover = meta_cover,
        manifest_items = manifest_items,
        spine_items = spine_items,
        guide_section = guide_section,
    );
    entries.push(ZipEntry {
        name: "OEBPS/content.opf".to_string(),
        data: content_opf.as_bytes().to_vec(),
    });

    write_zip(output_path, &entries)?;

    let file_size = fs::metadata(output_path).map(|m| m.len()).unwrap_or(0);
    Ok(format!(
        "Built {} ({} chapters, {:.1} KB, EPUB 2.0/Picco-safe)",
        output_path.display(),
        included.len(),
        file_size as f64 / 1024.0
    ))
}

fn extract_between(s: &str, open: &str, close: &str) -> Option<String> {
    let start = s.find(open)? + open.len();
    let end = s[start..].find(close)?;
    Some(s[start..start + end].to_string())
}
