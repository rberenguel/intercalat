import json
import os
import subprocess
import xml.etree.ElementTree as ET
import zipfile

book_dir = args.get("book_dir", "books/red-harvest")
resume = args.get("resume", True)
cover_path = args.get("cover", f"{book_dir}/work/cover.jpg")
output_epub = args.get("output", f"{book_dir}/dist/{os.path.basename(book_dir)}-de.epub")

cli = "./target/release/intercalat"


def run_cli(*cli_args):
    res = subprocess.run(
        [cli, *cli_args],
        capture_output=True,
        text=True,
    )
    return res.returncode, (res.stdout or "").strip(), (res.stderr or "").strip()


with open(f"{book_dir}/work/book.json", "r", encoding="utf-8") as f:
    book_meta = json.load(f)
total_chapters = int(book_meta["total_chapters"])

start_ch = int(args.get("start_chapter", 1))
end_ch = int(args.get("end_chapter", total_chapters))

with open(f"{book_dir}/work/vocab_plan.json", "r", encoding="utf-8") as f:
    plan_meta = json.load(f)
chapter_phases = {
    int(c["chapter"]): c["phase"] for c in plan_meta.get("chapter_plans", [])
}

current_phase = None
results = []

for ch in range(start_ch, end_ch + 1):
    ch_phase = chapter_phases.get(ch, "phase-1-weave")
    if ch_phase != current_phase:
        current_phase = ch_phase
        phase(f"Translate ({ch_phase})")

    report_path = f"{book_dir}/work/chapters/chapter-{ch:02d}.report.json"
    xhtml_path = f"{book_dir}/work/chapters/chapter-{ch:02d}.xhtml"

    if resume and os.path.exists(report_path) and os.path.exists(xhtml_path):
        with open(report_path, "r", encoding="utf-8") as rf:
            rep = json.load(rf)
        if rep.get("passed"):
            log(
                f"Ch {ch:02d} [skip/resume]: {rep.get('german_token_pct')}% DE | "
                f"+{rep.get('new_words_count')} new words"
            )
            results.append(rep)
            continue

    # 1. Generate fresh prompt with all locked sticky words from chapters 1..(ch-1)
    rc, out, err = run_cli("prompt", "--book", book_dir, "--chapter", str(ch))
    if rc != 0:
        raise RuntimeError(f"prompt failed for ch {ch}: {err or out}")

    prompt_path = f"{book_dir}/work/prompts/chapter-{ch:02d}.md"
    chapter_json_path = f"{book_dir}/work/chapters/chapter-{ch:02d}.json"

    standing_instructions = (
        f"You are translating Chapter {ch} of {total_chapters} into a progressive "
        f"English-to-German edition following our recipes.\n\n"
        f"STRICT SCOPE (BLACK-BOX RULE):\n"
        f"- ONLY read `recipes/TRANSLATION_STYLE.md` and `{prompt_path}`.\n"
        f"- NEVER read `src/`, `vocab_plan.json`, `book.json`, `data/`, or other chapters.\n"
        f"- Treat `{cli}` strictly as a black-box validator.\n\n"
        f"TASK:\n"
        f"1. Read `recipes/TRANSLATION_STYLE.md` and the ENTIRE `{prompt_path}` (all blocks).\n"
        f"2. Translate every block 1:1 matching index and kind, obeying the chapter's phase, "
        f"sticky vocabulary (plain unitalicized German), newly introduced vocabulary "
        f"(wrapped in `<em>...</em>` on VERY FIRST appearance ONLY, with NO inline English translations), "
        f"article/possessive flipping, pronoun flipping (Ch 2+), staged prepositions "
        f"(keep English preposition before brand-new italicized nouns unless preposition is already sticky; "
        f"flip preposition with already-known nouns), and BOOX Picco inline HTML safety.\n"
        f"3. Write valid JSON to `{chapter_json_path}` matching the schema in the prompt.\n"
        f"4. Run `{cli} validate --book {book_dir} --chapter {ch}` and fix any reported errors "
        f"or genuine sticky-word regressions until it passes cleanly.\n"
        f"5. Call `finish` with the exact validation output line."
    )

    tr = agent(
        standing_instructions,
        role=f"Ch {ch:02d} Flash Translator",
        model="flash",
    )

    schema = {"type": "string"}
    summary = await tr(
        f"Translate Chapter {ch} now, validate it cleanly, and finish with the validation summary line.",
        schema,
    )

    # 2. Deterministically verify validation; allow up to 2 targeted repair turns if needed
    for attempt in range(3):
        rc, val_out, val_err = run_cli("validate", "--book", book_dir, "--chapter", str(ch))
        if rc == 0:
            break
        if attempt == 2:
            del tr
            raise RuntimeError(f"Ch {ch:02d} failed validation after repairs:\n{val_err or val_out}")
        log(f"Ch {ch:02d} repair attempt {attempt + 1}: {val_err or val_out}")
        summary = await tr(
            f"Validation failed with:\n{val_err or val_out}\n\n"
            f"Fix `{chapter_json_path}`, re-run `{cli} validate --book {book_dir} --chapter {ch}`, "
            f"and call `finish` with the passing summary line.",
            schema,
        )

    del tr

    # 3. Lock newly chosen German mappings into vocab_plan.json BEFORE next chapter
    rc, sync_out, sync_err = run_cli("sync-ledger", "--book", book_dir)
    if rc != 0:
        raise RuntimeError(f"sync-ledger failed after ch {ch}: {sync_err or sync_out}")

    with open(report_path, "r", encoding="utf-8") as rf:
        rep = json.load(rf)
    results.append(rep)
    log(
        f"Ch {ch:02d} [{rep.get('phase')}]: PASS | {rep.get('german_token_pct')}% DE | "
        f"+{rep.get('new_words_count')} new (cum ~{rep.get('cumulative_vocab_count')}) | "
        f"warnings={len(rep.get('warnings', []))} | {sync_out}"
    )

# 4. Package final BOOX Picco EPUB with cover
phase("Package & Verify EPUB")
build_args = ["build-epub", "--book", book_dir, "--output", output_epub]
if cover_path and os.path.exists(cover_path):
    build_args.extend(["--cover", cover_path])

rc, build_out, build_err = run_cli(*build_args)
if rc != 0:
    raise RuntimeError(f"build-epub failed: {build_err or build_out}")
log(build_out)

# 5. Verify ZIP & XML integrity
with zipfile.ZipFile(output_epub, "r") as z:
    infos = z.infolist()
    assert infos[0].filename == "mimetype", "mimetype must be first ZIP entry"
    assert infos[0].compress_type == zipfile.ZIP_STORED, "mimetype must be stored uncompressed"
    assert z.read("mimetype") == b"application/epub+zip", "invalid mimetype contents"
    assert z.testzip() is None, "CRC check failed"
    xml_count = 0
    for info in infos:
        if info.filename.endswith((".xml", ".opf", ".ncx", ".xhtml")):
            ET.fromstring(z.read(info.filename))
            xml_count += 1
    log(f"EPUB integrity check PASS: {len(infos)} total files, {xml_count} XML/XHTML files verified")

print(f"DONE: {len(results)} chapters completed -> {output_epub}")
