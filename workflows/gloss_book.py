import json
import os
import re
import subprocess
import xml.etree.ElementTree as ET
import zipfile

# Annotate existing translated chapters in-place with true in-context `context_gloss`
# using one fresh Flash agent per chapter (parallelized in small batches).
# Never modifies translated prose (`blocks`) — only populates `context_gloss` on
# `introduced_words`, re-runs `intercalat validate` to re-render XHTML, and rebuilds EPUB.

book_dirs = args.get("book_dirs")
if not book_dirs:
    book_dirs = [args.get("book_dir", "books/red-harvest")]
batch_size = int(args.get("batch_size", 5))
resume = bool(args.get("resume", True))

cli = "./target/release/intercalat"


def run_cli(*cli_args):
    res = subprocess.run([cli, *cli_args], capture_output=True, text=True)
    return res.returncode, (res.stdout or "").strip(), (res.stderr or "").strip()


def strip_tags(html):
    return re.sub(r"<[^>]+>", "", html)


def find_context_snippet(item, src_blocks_by_idx, tr_blocks):
    forms = [f for f in item.get("de_forms", []) if isinstance(f, str) and f.strip()]
    de_disp = (item.get("de_display") or "").strip()
    if de_disp:
        # Also try stripping leading article for matching
        parts = de_disp.split()
        if len(parts) >= 2 and parts[0].lower() in {"der", "die", "das", "ein", "eine", "sich"}:
            forms.append(" ".join(parts[1:]))
        forms.append(de_disp)

    # Sort longer forms first so exact matches win
    forms = sorted(set(forms), key=len, reverse=True)
    patterns = [re.compile(r"\b" + re.escape(f) + r"\b", re.IGNORECASE) for f in forms if f]

    # Prefer the block where the word is italicized (first appearance!)
    em_re = re.compile(r"<em>([^<]+)</em>")
    for b in tr_blocks:
        if b.get("kind") == "separator":
            continue
        html = b.get("html", "")
        idx = b.get("index")
        for m in em_re.finditer(html):
            em_text = m.group(1)
            if any(p.search(em_text) for p in patterns):
                return (
                    src_blocks_by_idx.get(idx, "")[:450],
                    strip_tags(html)[:450],
                )

    # Fallback: first occurrence anywhere in translated chapter
    for b in tr_blocks:
        if b.get("kind") == "separator":
            continue
        plain_de = strip_tags(b.get("html", ""))
        idx = b.get("index")
        if any(p.search(plain_de) for p in patterns):
            return (
                src_blocks_by_idx.get(idx, "")[:450],
                plain_de[:450],
            )

    # Second fallback: search English lemma in source blocks
    en_lem = (item.get("en_lemma") or "").strip()
    if en_lem:
        en_pat = re.compile(r"\b" + re.escape(en_lem), re.IGNORECASE)
        for b in tr_blocks:
            idx = b.get("index")
            en_txt = src_blocks_by_idx.get(idx, "")
            if en_pat.search(en_txt):
                return en_txt[:450], strip_tags(b.get("html", ""))[:450]

    return "", ""


gloss_schema = {
    "type": "array",
    "items": {
        "type": "object",
        "properties": {
            "index": {"type": "integer"},
            "context_gloss": {"type": "string"},
        },
        "required": ["index", "context_gloss"],
    },
}


async def gloss_chapter(book_dir, slug, ch_num, src_chapter):
    ch_path = f"{book_dir}/work/chapters/chapter-{ch_num:02d}.json"
    with open(ch_path, "r", encoding="utf-8") as f:
        tr_doc = json.load(f)

    intro = tr_doc.get("introduced_words", [])
    if not intro:
        return f"{slug} Ch {ch_num:02d}: no introduced_words"

    if resume and all(isinstance(w.get("context_gloss"), str) and w["context_gloss"].strip() for w in intro):
        rc, out, err = run_cli("validate", "--book", book_dir, "--chapter", str(ch_num))
        if rc != 0:
            raise RuntimeError(f"validate failed for {slug} ch {ch_num}: {err or out}")
        return f"{slug} Ch {ch_num:02d}: resumed & re-rendered ({len(intro)} words)"

    src_blocks_by_idx = {
        b["index"]: b.get("text", "") for b in src_chapter.get("blocks", [])
    }
    tr_blocks = tr_doc.get("blocks", [])

    items_payload = []
    for idx, item in enumerate(intro):
        en_snip, de_snip = find_context_snippet(item, src_blocks_by_idx, tr_blocks)
        items_payload.append(
            {
                "index": idx,
                "en_lemma": item.get("en_lemma", ""),
                "de_display": item.get("de_display", ""),
                "en_context": en_snip,
                "de_context": de_snip,
            }
        )

    prompt = (
        f"You are annotating the end-of-chapter vocabulary glossary for `{slug}` Chapter {ch_num}.\n"
        f"DO NOT use any tools to read or write files — everything you need is right below. "
        f"Just compute the exact in-context English gloss for every item and call `finish` with the JSON array.\n\n"
        f"RULES FOR `context_gloss`:\n"
        f"- Give the EXACT English meaning that the German word replaced in the provided `en_context` / `de_context`.\n"
        f"- Keep each gloss crisp and scannable (1 to 5 words, lowercase unless proper noun).\n"
        f"- Disambiguate polysemous or subtle words with a brief clarifier in context! Examples:\n"
        f"  * `der Schritt` replacing a step on stairs/ladder -> `ladder step` or `stair step` (vs `footstep`)\n"
        f"  * `die Karte` replacing a union card -> `membership card` (vs `business card` or `playing card`)\n"
        f"  * `die Bank` replacing a financial institution -> `bank (financial)` (vs `bench`)\n"
        f"  * `das Geschäft` replacing personal affairs -> `business / affair` (vs `shop`)\n"
        f"  * `der Schuss` replacing gunfire -> `gunshot`\n"
        f"  * `heiß` replacing stolen goods (`hot stuff`) -> `hot / stolen`\n"
        f"  * For straightforward unambiguous words (`und` -> `and`, `das Haus` -> `house`, `rot` -> `red`), keep it clean and concise (`and`, `house`, `red`).\n"
        f"- Return ONE entry for EVERY `index` from `0` to `{len(items_payload) - 1}`.\n\n"
        f"ITEMS:\n"
        f"{json.dumps(items_payload, ensure_ascii=False, indent=2)}"
    )

    result = await agent(
        prompt,
        schema=gloss_schema,
        role=f"{slug} Ch {ch_num:02d} Glosser",
        model="flash",
    )

    by_idx = {int(r["index"]): str(r["context_gloss"]).strip() for r in result}
    filled = 0
    for idx, item in enumerate(intro):
        g = by_idx.get(idx, "").strip()
        if not g:
            g = str(item.get("en_lemma", "")).strip()
        item["context_gloss"] = g
        filled += 1

    with open(ch_path, "w", encoding="utf-8") as f:
        json.dump(tr_doc, f, ensure_ascii=False, indent=2)
        f.write("\n")

    rc, out, err = run_cli("validate", "--book", book_dir, "--chapter", str(ch_num))
    if rc != 0:
        raise RuntimeError(f"validate failed for {slug} ch {ch_num}: {err or out}")
    return f"{slug} Ch {ch_num:02d}: glossed {filled} words & re-rendered"


for book_dir in book_dirs:
    slug = os.path.basename(book_dir.rstrip("/"))
    phase(f"Gloss {slug}")

    with open(f"{book_dir}/work/book.json", "r", encoding="utf-8") as f:
        book_doc = json.load(f)
    src_by_ch = {int(c["number"]): c for c in book_doc["chapters"]}
    ch_nums = sorted(src_by_ch.keys())

    # Process in parallel batches of `batch_size` fresh Flash agents
    for start in range(0, len(ch_nums), batch_size):
        batch = ch_nums[start : start + batch_size]
        msgs = await parallel(
            batch,
            lambda ch: gloss_chapter(book_dir, slug, ch, src_by_ch[ch]),
        )
        for m in msgs:
            log(m)

    # Rebuild EPUB with cover & verify integrity
    phase(f"Rebuild {slug} EPUB")
    cover_path = f"{book_dir}/work/cover.jpg"
    output_epub = f"{book_dir}/dist/{slug}-de.epub"
    build_args = ["build-epub", "--book", book_dir, "--output", output_epub]
    if os.path.exists(cover_path):
        build_args.extend(["--cover", cover_path])

    rc, build_out, build_err = run_cli(*build_args)
    if rc != 0:
        raise RuntimeError(f"build-epub failed for {slug}: {build_err or build_out}")
    log(build_out)

    with zipfile.ZipFile(output_epub, "r") as z:
        infos = z.infolist()
        assert infos[0].filename == "mimetype" and infos[0].compress_type == zipfile.ZIP_STORED
        assert z.read("mimetype") == b"application/epub+zip"
        assert z.testzip() is None
        xml_count = 0
        for info in infos:
            if info.filename.endswith((".xml", ".opf", ".ncx", ".xhtml")):
                ET.fromstring(z.read(info.filename))
                xml_count += 1
        log(f"{slug} EPUB integrity check PASS: {len(infos)} files, {xml_count} XML/XHTML verified")

print("DONE: updated in-context glosses & rebuilt EPUBs for " + ", ".join(book_dirs))
