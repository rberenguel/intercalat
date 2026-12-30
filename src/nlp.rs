use std::collections::{HashMap, HashSet};

/// Extract word tokens from plain text (preserving original casing, splitting on punctuation/whitespace).
/// Keeps apostrophe contractions like "didn't" together as one token, strips leading/trailing quotes/apostrophes.
pub fn tokenize_words(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();

    for ch in text.chars() {
        if ch.is_alphabetic() || ch == '\'' || ch == '\u{2019}' {
            cur.push(if ch == '\u{2019}' { '\'' } else { ch });
        } else if !cur.is_empty() {
            let trimmed = cur.trim_matches('\'');
            if !trimmed.is_empty() && trimmed.chars().any(|c| c.is_alphabetic()) {
                tokens.push(trimmed.to_string());
            }
            cur.clear();
        }
    }
    if !cur.is_empty() {
        let trimmed = cur.trim_matches('\'');
        if !trimmed.is_empty() && trimmed.chars().any(|c| c.is_alphabetic()) {
            tokens.push(trimmed.to_string());
        }
    }
    tokens
}

/// Tokenize words while tracking whether each token starts a sentence (or quoted sentence).
pub fn tokenize_words_with_pos(text: &str) -> Vec<(String, bool)> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut at_sentence_start = true;
    let mut cur_started_sentence = true;

    for ch in text.chars() {
        if ch.is_alphabetic() || ch == '\'' || ch == '\u{2019}' {
            if cur.is_empty() {
                cur_started_sentence = at_sentence_start;
            }
            cur.push(if ch == '\u{2019}' { '\'' } else { ch });
        } else {
            if !cur.is_empty() {
                let trimmed = cur.trim_matches('\'');
                if !trimmed.is_empty() && trimmed.chars().any(|c| c.is_alphabetic()) {
                    tokens.push((trimmed.to_string(), cur_started_sentence));
                    at_sentence_start = false;
                }
                cur.clear();
            }
            if matches!(ch, '.' | '!' | '?' | '…' | ':') {
                at_sentence_start = true;
            }
        }
    }
    if !cur.is_empty() {
        let trimmed = cur.trim_matches('\'');
        if !trimmed.is_empty() && trimmed.chars().any(|c| c.is_alphabetic()) {
            tokens.push((trimmed.to_string(), cur_started_sentence));
        }
    }
    tokens
}

/// Normalize an English token to its canonical lemma (lowercase).
pub fn lemmatize_en(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    // Strip possessive 's
    let base = lower.strip_suffix("'s").unwrap_or(&lower);
    // Skip contractions like didn't / won't / i'm as separate lemmas
    if base.contains('\'') {
        return base.to_string();
    }

    if let Some(irr) = irregular_en_lemma(base) {
        return irr.to_string();
    }

    // Don't over-stem very short words
    if base.len() <= 3 {
        return base.to_string();
    }

    // Regular plurals & 3rd-person singular -ies -> -y
    if let Some(stem) = base.strip_suffix("ies") {
        if stem.len() >= 2 {
            return format!("{}y", stem);
        }
    }
    // -ied -> -y
    if let Some(stem) = base.strip_suffix("ied") {
        if stem.len() >= 2 {
            return format!("{}y", stem);
        }
    }
    // -es after s/x/z/ch/sh
    if let Some(stem) = base.strip_suffix("es") {
        if stem.ends_with("ch")
            || stem.ends_with("sh")
            || stem.ends_with('s')
            || stem.ends_with('x')
            || stem.ends_with('z')
        {
            return stem.to_string();
        }
    }
    // Simple trailing -s (avoiding words like glass, grass, business, this, his, was, less, etc.)
    if let Some(stem) = base.strip_suffix('s') {
        if !base.ends_with("ss")
            && !base.ends_with("us")
            && !base.ends_with("is")
            && !base.ends_with("ous")
            && stem.len() >= 3
            && !is_non_plural_s(base)
        {
            return stem.to_string();
        }
    }
    // Regular -ed
    if let Some(stem) = base.strip_suffix("ed") {
        if stem.len() >= 3 && !is_non_past_ed(base) {
            // doubled consonant like stopped -> stop
            let bytes = stem.as_bytes();
            if bytes.len() >= 3
                && bytes[bytes.len() - 1] == bytes[bytes.len() - 2]
                && !matches!(bytes[bytes.len() - 1], b'l' | b's' | b'f' | b'z')
            {
                return stem[..stem.len() - 1].to_string();
            }
            if is_silent_e_stem(stem) {
                return format!("{}e", stem);
            }
            return stem.to_string();
        }
    }
    // Regular -ing
    if let Some(stem) = base.strip_suffix("ing") {
        if stem.len() >= 3 && !is_non_ing_word(base) {
            let bytes = stem.as_bytes();
            if bytes.len() >= 3
                && bytes[bytes.len() - 1] == bytes[bytes.len() - 2]
                && !matches!(bytes[bytes.len() - 1], b'l' | b's' | b'f' | b'z')
            {
                return stem[..stem.len() - 1].to_string();
            }
            if is_silent_e_stem(stem) {
                return format!("{}e", stem);
            }
            return stem.to_string();
        }
    }

    base.to_string()
}

fn is_non_plural_s(w: &str) -> bool {
    matches!(
        w,
        "always"
            | "sometimes"
            | "perhaps"
            | "downstairs"
            | "upstairs"
            | "afterwards"
            | "towards"
            | "besides"
            | "clothes"
            | "news"
            | "politics"
            | "means"
            | "series"
            | "whose"
            | "these"
            | "those"
            | "hers"
            | "ours"
            | "yours"
            | "theirs"
            | "yes"
            | "has"
            | "does"
            | "goes"
    )
}

fn is_non_past_ed(w: &str) -> bool {
    matches!(
        w,
        "red" | "bed" | "fed" | "led" | "shed" | "hundred" | "naked" | "wicked" | "tired" | "dead"
    )
}

fn is_non_ing_word(w: &str) -> bool {
    matches!(
        w,
        "thing"
            | "nothing"
            | "something"
            | "everything"
            | "anything"
            | "morning"
            | "evening"
            | "building"
            | "during"
            | "bring"
            | "ring"
            | "sing"
            | "king"
            | "wing"
            | "spring"
            | "string"
            | "ceiling"
            | "feeling"
            | "meaning"
            | "mining"
            | "clothing"
    )
}

fn is_silent_e_stem(stem: &str) -> bool {
    matches!(
        stem,
        "smil"
            | "liv"
            | "lov"
            | "mov"
            | "clos"
            | "us"
            | "leav"
            | "driv"
            | "writ"
            | "mak"
            | "tak"
            | "giv"
            | "com"
            | "hav"
            | "hop"
            | "car"
            | "star"
            | "glanc"
            | "notic"
            | "decid"
            | "believ"
            | "chang"
            | "continu"
            | "manag"
            | "promis"
            | "refus"
            | "receiv"
            | "excus"
            | "shav"
            | "smok"
            | "waking"
            | "wak"
            | "shak"
            | "lik"
            | "plac"
            | "fac"
            | "rac"
            | "chas"
            | "rais"
            | "paus"
            | "caus"
            | "hid"
            | "rid"
            | "slid"
            | "bit"
            | "wip"
            | "pip"
            | "fir"
            | "hir"
            | "tir"
            | "wir"
            | "sav"
            | "wav"
            | "grav"
            | "serv"
            | "carv"
            | "curv"
            | "observ"
            | "deserv"
            | "suppos"
            | "expos"
            | "arrang"
            | "exchang"
            | "judg"
            | "dodg"
            | "nudg"
            | "charg"
            | "emerg"
            | "urg"
            | "forgiv"
    )
}

fn irregular_en_lemma(w: &str) -> Option<&'static str> {
    let m = match w {
        "men" => "man",
        "women" => "woman",
        "children" => "child",
        "feet" => "foot",
        "teeth" => "tooth",
        "people" => "people",
        "mice" => "mouse",
        "lives" => "life",
        "wives" => "wife",
        "knives" => "knife",
        "wolves" => "wolf",
        "thieves" => "thief",
        "halves" => "half",
        "leaves" => "leaf",
        "policemen" => "policeman",
        "gunmen" => "gunman",
        "guardsmen" => "guardsman",
        "seamen" => "seaman",
        "am" | "is" | "are" | "was" | "were" | "been" | "being" => "be",
        "has" | "had" | "having" => "have",
        "does" | "did" | "done" | "doing" => "do",
        "said" | "says" | "saying" => "say",
        "went" | "gone" | "goes" | "going" => "go",
        "came" | "coming" => "come",
        "saw" | "seen" | "seeing" => "see",
        "knew" | "known" | "knowing" => "know",
        "got" | "gotten" | "getting" => "get",
        "gave" | "given" | "giving" => "give",
        "found" | "finding" => "find",
        "thought" | "thinking" => "think",
        "told" | "telling" => "tell",
        "took" | "taken" | "taking" => "take",
        "made" | "making" => "make",
        "heard" | "hearing" => "hear",
        "felt" | "feeling" => "feel",
        "left" | "leaving" => "leave",
        "kept" | "keeping" => "keep",
        "brought" | "bringing" => "bring",
        "began" | "begun" | "beginning" => "begin",
        "wrote" | "written" | "writing" => "write",
        "sat" | "sitting" => "sit",
        "stood" | "standing" => "stand",
        "lost" | "losing" => "lose",
        "paid" | "paying" => "pay",
        "met" | "meeting" => "meet",
        "ran" | "running" => "run",
        "spoke" | "spoken" | "speaking" => "speak",
        "read" | "reading" => "read",
        "spent" | "spending" => "spend",
        "grew" | "grown" | "growing" => "grow",
        "won" | "winning" => "win",
        "sent" | "sending" => "send",
        "built" | "building" => "build",
        "fell" | "fallen" | "falling" => "fall",
        "cut" | "cutting" => "cut",
        "drove" | "driven" | "driving" => "drive",
        "bought" | "buying" => "buy",
        "held" | "holding" => "hold",
        "sold" | "selling" => "sell",
        "fought" | "fighting" => "fight",
        "caught" | "catching" => "catch",
        "taught" | "teaching" => "teach",
        "drank" | "drunk" | "drinking" => "drink",
        "ate" | "eaten" | "eating" => "eat",
        "slept" | "sleeping" => "sleep",
        "wore" | "worn" | "wearing" => "wear",
        "threw" | "thrown" | "throwing" => "throw",
        "drew" | "drawn" | "drawing" => "draw",
        "broke" | "broken" | "breaking" => "break",
        "chose" | "chosen" | "choosing" => "choose",
        "hung" | "hanging" => "hang",
        "struck" | "striking" => "strike",
        "shot" => "shot", // keep distinct (can be noun or verb!)
        "shook" | "shaken" | "shaking" => "shake",
        "rode" | "ridden" | "riding" => "ride",
        "hid" | "hidden" | "hiding" => "hide",
        "understood" => "understand",
        "forgot" | "forgotten" => "forget",
        "dug" | "digging" => "dig",
        "tore" | "torn" | "tearing" => "tear",
        "rang" | "rung" | "ringing" => "ring",
        "bled" | "bleeding" => "bleed",
        "stuck" | "sticking" => "stick",
        "lay" | "lain" | "lying" => "lie",
        "meant" => "mean",
        "better" | "best" => "good",
        "worse" | "worst" => "bad",
        "bigger" | "biggest" => "big",
        "older" | "oldest" => "old",
        "younger" | "youngest" => "young",
        "longer" | "longest" => "long",
        "shorter" | "shortest" => "short",
        "larger" | "largest" => "large",
        "smaller" | "smallest" => "small",
        "stronger" | "strongest" => "strong",
        "faster" | "fastest" => "fast",
        "louder" | "loudest" => "loud",
        _ => return None,
    };
    Some(m)
}

/// Words that should NOT be scheduled as standalone sticky vocabulary entries
/// (pronouns/articles/auxiliaries are handled by grammatical phase rules rather than
/// isolated lemma flips, or are too ambiguous to flag mechanically).
pub fn is_excluded_from_auto_schedule(lemma: &str) -> bool {
    matches!(
        lemma,
        "the"
            | "a"
            | "an"
            | "of"
            | "to"
            | "in"
            | "on"
            | "at"
            | "by"
            | "for"
            | "as"
            | "it"
            | "its"
            | "i"
            | "me"
            | "my"
            | "myself"
            | "you"
            | "your"
            | "yourself"
            | "he"
            | "him"
            | "his"
            | "himself"
            | "she"
            | "her"
            | "hers"
            | "herself"
            | "we"
            | "us"
            | "our"
            | "they"
            | "them"
            | "their"
            | "this"
            | "that"
            | "these"
            | "those"
            | "who"
            | "whom"
            | "whose"
            | "which"
            | "what"
            | "where"
            | "how"
            | "why"
            | "be"
            | "have"
            | "do"
            | "will"
            | "would"
            | "shall"
            | "should"
            | "could"
            | "can"
            | "may"
            | "might"
            | "must"
            | "out"
            | "up"
            | "down"
            | "off"
            | "into"
            | "onto"
            | "from"
            | "about"
            | "than"
            | "so"
            | "all"
            | "any"
            | "some"
            | "each"
            | "every"
            | "both"
            | "such"
            | "just"
            | "well"
            | "like"
            | "get"
            | "got"
            | "mr"
            | "mrs"
            | "ms"
            | "dr"
            | "st"
            | "em"
            | "oh"
            | "ah"
            | "uh"
            | "eh"
            | "yeah"
            | "huh"
    )
}

/// Detect likely proper nouns across a book: tokens that appear capitalized mid-sentence
/// far more often than lowercase.
pub fn detect_proper_nouns(paragraphs: &[String]) -> HashSet<String> {
    let mut mid_cap: HashMap<String, usize> = HashMap::new();
    let mut any_lower: HashMap<String, usize> = HashMap::new();

    for p in paragraphs {
        let mut at_sentence_start = true;
        let mut cur = String::new();
        let chars: Vec<char> = p.chars().collect();
        for (idx, &ch) in chars.iter().enumerate() {
            if ch.is_alphabetic() || ch == '\'' || ch == '\u{2019}' {
                cur.push(if ch == '\u{2019}' { '\'' } else { ch });
            } else {
                if !cur.is_empty() {
                    let trimmed = cur.trim_matches('\'');
                    if !trimmed.is_empty() {
                        let first = trimmed.chars().next().unwrap();
                        let lower = trimmed.to_ascii_lowercase();
                        if first.is_uppercase() {
                            if !at_sentence_start && trimmed != "I" {
                                *mid_cap.entry(lower).or_insert(0) += 1;
                            }
                        } else {
                            *any_lower.entry(lower).or_insert(0) += 1;
                        }
                        at_sentence_start = false;
                    }
                    cur.clear();
                }
                if matches!(ch, '.' | '!' | '?' | '…') {
                    // Check if abbreviation like Mr.
                    let prev_char = idx.checked_sub(1).and_then(|j| chars.get(j)).copied();
                    if prev_char != Some('r') {
                        at_sentence_start = true;
                    }
                }
            }
        }
        if !cur.is_empty() {
            let trimmed = cur.trim_matches('\'');
            if !trimmed.is_empty() {
                let first = trimmed.chars().next().unwrap();
                let lower = trimmed.to_ascii_lowercase();
                if first.is_uppercase() {
                    if !at_sentence_start && trimmed != "I" {
                        *mid_cap.entry(lower).or_insert(0) += 1;
                    }
                } else {
                    *any_lower.entry(lower).or_insert(0) += 1;
                }
            }
        }
    }

    let mut proper = HashSet::new();
    for (w, cap_count) in mid_cap {
        let low_count = any_lower.get(&w).copied().unwrap_or(0);
        if cap_count >= 1 && cap_count > low_count * 2 {
            proper.insert(w);
        }
    }
    proper
}

/// Core German function words, articles, pronouns, auxiliaries, and common inflections
/// used for accurate token-level German percentage scoring.
pub fn is_known_german_word(raw: &str, extra_de_forms: &HashSet<String>) -> bool {
    let lower = raw.to_lowercase();
    if extra_de_forms.contains(&lower) {
        return true;
    }
    // Strong orthographic signal: German umlauts or ß
    if lower.contains('ä') || lower.contains('ö') || lower.contains('ü') || lower.contains('ß') {
        return true;
    }
    matches!(
        lower.as_str(),
        "der"
            | "die"
            | "das"
            | "den"
            | "dem"
            | "des"
            | "ein"
            | "eine"
            | "einen"
            | "einem"
            | "einer"
            | "eines"
            | "kein"
            | "keine"
            | "keinen"
            | "keinem"
            | "keiner"
            | "keines"
            | "ich"
            | "du"
            | "er"
            | "sie"
            | "es"
            | "wir"
            | "ihr"
            | "mich"
            | "mir"
            | "dich"
            | "dir"
            | "ihn"
            | "ihm"
            | "uns"
            | "euch"
            | "ihnen"
            | "sich"
            | "mein"
            | "meine"
            | "meinen"
            | "meinem"
            | "meiner"
            | "meines"
            | "dein"
            | "deine"
            | "deinen"
            | "deinem"
            | "deiner"
            | "sein"
            | "seine"
            | "seinen"
            | "seinem"
            | "seiner"
            | "seines"
            | "ihre"
            | "ihren"
            | "ihrem"
            | "ihrer"
            | "unser"
            | "unsere"
            | "unseren"
            | "unserem"
            | "dieser"
            | "diese"
            | "dieses"
            | "diesen"
            | "diesem"
            | "jener"
            | "jene"
            | "jenes"
            | "welcher"
            | "welche"
            | "welches"
            | "welchen"
            | "und"
            | "oder"
            | "aber"
            | "denn"
            | "doch"
            | "sondern"
            | "nicht"
            | "nie"
            | "niemals"
            | "nichts"
            | "niemand"
            | "jemand"
            | "etwas"
            | "alles"
            | "alle"
            | "allem"
            | "allen"
            | "aller"
            | "mit"
            | "ohne"
            | "von"
            | "vom"
            | "zu"
            | "zum"
            | "zur"
            | "bei"
            | "beim"
            | "nach"
            | "vor"
            | "aus"
            | "auf"
            | "aufs"
            | "ins"
            | "im"
            | "am"
            | "ans"
            | "ums"
            | "durch"
            | "gegen"
            | "hinter"
            | "neben"
            | "unter"
            | "zwischen"
            | "bis"
            | "seit"
            | "um"
            | "ab"
            | "an"
            | "als"
            | "wie"
            | "wenn"
            | "weil"
            | "dass"
            | "ob"
            | "obwohl"
            | "bevor"
            | "nachdem"
            | "hier"
            | "dort"
            | "da"
            | "jetzt"
            | "dann"
            | "danach"
            | "damit"
            | "dabei"
            | "dazu"
            | "daran"
            | "darauf"
            | "davon"
            | "dafür"
            | "immer"
            | "noch"
            | "schon"
            | "bereits"
            | "wieder"
            | "auch"
            | "sehr"
            | "nur"
            | "erst"
            | "mal"
            | "einmal"
            | "vielleicht"
            | "wohl"
            | "etwa"
            | "ganz"
            | "gar"
            | "genug"
            | "fast"
            | "kaum"
            | "bald"
            | "sofort"
            | "gleich"
            | "heute"
            | "gestern"
            | "morgen"
            | "ja"
            | "nein"
            | "nun"
            | "bin"
            | "bist"
            | "ist"
            | "sind"
            | "seid"
            | "war"
            | "warst"
            | "waren"
            | "wart"
            | "gewesen"
            | "habe"
            | "hast"
            | "hat"
            | "haben"
            | "habt"
            | "hatte"
            | "hattest"
            | "hatten"
            | "gehabt"
            | "werde"
            | "wirst"
            | "wird"
            | "werden"
            | "wurde"
            | "wurden"
            | "geworden"
            | "kann"
            | "kannst"
            | "konnte"
            | "konnten"
            | "muss"
            | "musst"
            | "musste"
            | "mussten"
            | "will"
            | "willst"
            | "wollen"
            | "wollte"
            | "wollten"
            | "soll"
            | "sollst"
            | "sollen"
            | "sollte"
            | "sollten"
            | "darf"
            | "durfte"
            | "mag"
            | "mochte"
            | "sagte"
            | "sagten"
            | "sagt"
            | "sagen"
            | "fragte"
            | "fragten"
            | "fragen"
            | "ging"
            | "gingen"
            | "gehen"
            | "kam"
            | "kamen"
            | "kommen"
            | "sah"
            | "sahen"
            | "sehen"
            | "stand"
            | "standen"
            | "stehen"
            | "nahm"
            | "nahmen"
            | "nehmen"
            | "gab"
            | "gaben"
            | "geben"
            | "machte"
            | "machten"
            | "machen"
            | "wusste"
            | "wussten"
            | "wissen"
            | "dachte"
            | "dachten"
            | "denken"
            | "blieb"
            | "blieben"
            | "bleiben"
            | "rief"
            | "riefen"
            | "hielt"
            | "hielten"
            | "fand"
            | "fanden"
            | "finden"
            | "ließ"
            | "lassen"
            | "mehr"
            | "viel"
            | "viele"
            | "vielen"
            | "wenig"
            | "wenige"
            | "andere"
            | "anderen"
            | "anderer"
            | "anderes"
            | "zwei"
            | "drei"
            | "vier"
            | "sechs"
            | "sieben"
            | "acht"
            | "neun"
            | "zehn"
            | "zwanzig"
            | "vierzig"
            | "hundert"
            | "tausend"
            | "eins"
            | "wer"
            | "wen"
            | "wem"
            | "wo"
            | "wohin"
            | "woher"
            | "wann"
            | "warum"
            | "was"
            | "weg"
            | "her"
            | "hin"
            | "raus"
            | "rein"
            | "zurück"
            | "zusammen"
            | "allein"
            | "alleine"
            | "oben"
            | "unten"
            | "drinnen"
            | "herum"
            | "weiter"
            | "selbst"
            | "sogar"
            | "eigentlich"
            | "wirklich"
            | "genau"
            | "gerade"
            | "einfach"
            | "ziemlich"
            | "irgendwie"
            | "irgendwo"
            | "irgendetwas"
            | "überhaupt"
    )
}

/// Common English stopwords / function words (to avoid misclassifying remaining English words as German).
pub fn is_common_english_word(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    if lower.contains('\'') {
        return true;
    }
    matches!(
        lower.as_str(),
        "the"
            | "a"
            | "an"
            | "and"
            | "but"
            | "or"
            | "not"
            | "no"
            | "yes"
            | "of"
            | "to"
            | "in"
            | "on"
            | "at"
            | "by"
            | "for"
            | "with"
            | "without"
            | "from"
            | "into"
            | "onto"
            | "out"
            | "up"
            | "down"
            | "off"
            | "over"
            | "under"
            | "about"
            | "after"
            | "before"
            | "between"
            | "through"
            | "against"
            | "around"
            | "until"
            | "while"
            | "because"
            | "if"
            | "when"
            | "where"
            | "how"
            | "why"
            | "who"
            | "whom"
            | "whose"
            | "which"
            | "what"
            | "that"
            | "this"
            | "these"
            | "those"
            | "i"
            | "me"
            | "my"
            | "myself"
            | "you"
            | "your"
            | "yourself"
            | "he"
            | "him"
            | "his"
            | "himself"
            | "she"
            | "her"
            | "hers"
            | "herself"
            | "it"
            | "its"
            | "itself"
            | "we"
            | "us"
            | "our"
            | "ourselves"
            | "they"
            | "them"
            | "their"
            | "themselves"
            | "is"
            | "am"
            | "are"
            | "was"
            | "were"
            | "be"
            | "been"
            | "being"
            | "have"
            | "has"
            | "had"
            | "having"
            | "do"
            | "does"
            | "did"
            | "done"
            | "doing"
            | "will"
            | "would"
            | "shall"
            | "should"
            | "can"
            | "could"
            | "may"
            | "might"
            | "must"
            | "there"
            | "here"
            | "then"
            | "than"
            | "now"
            | "so"
            | "as"
            | "all"
            | "any"
            | "some"
            | "each"
            | "every"
            | "both"
            | "few"
            | "more"
            | "most"
            | "other"
            | "such"
            | "only"
            | "own"
            | "same"
            | "too"
            | "very"
            | "just"
            | "still"
            | "also"
            | "even"
            | "back"
            | "well"
            | "like"
            | "said"
            | "asked"
            | "told"
            | "went"
            | "came"
            | "looked"
            | "got"
            | "get"
            | "going"
            | "one"
            | "two"
            | "three"
            | "four"
            | "five"
            | "something"
            | "anything"
            | "nothing"
            | "everything"
            | "someone"
            | "anyone"
            | "nobody"
            | "everybody"
            | "everyone"
            | "never"
            | "always"
            | "again"
            | "already"
            | "almost"
            | "enough"
            | "away"
            | "together"
            | "maybe"
            | "perhaps"
            | "really"
            | "probably"
            | "used"
            | "little"
            | "much"
            | "many"
    )
}
