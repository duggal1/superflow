use crate::storage::R;
#[path = "faithful.rs"]
mod faithful;
use regex::{Regex, RegexBuilder};
use std::{
    collections::{BTreeMap, HashMap},
    sync::OnceLock,
};
pub fn basic(raw: &str, dictionary: &[(String, String)]) -> R<String> {
    let protected = Regex::new(PROTECTED).map_err(crate::storage::err)?;
    let mut out = String::new();
    let mut last = 0;
    let normalize = |part: &str| -> R<String> {
        let mut text = part.to_owned();
        for (from, to) in dictionary {
            let re = Regex::new(&format!(r"(?i)\b{}\b", regex::escape(from)))
                .map_err(crate::storage::err)?;
            let base = text.clone();
            text = re
                .replace_all(&text, |c: &regex::Captures| {
                    if preceded_by_hyphen_ident(&base, c.get(0).unwrap().start()) {
                        c[0].to_owned()
                    } else {
                        to.clone()
                    }
                })
                .into_owned();
        }
        let text = apply_catalog(&text)?;
        let text = spoken_identifiers(&text);
        Ok(normalize_quantities(&text))
    };
    for m in protected.find_iter(raw) {
        out.push_str(&normalize(&raw[last..m.start()])?);
        out.push_str(m.as_str());
        last = m.end()
    }
    out.push_str(&normalize(&raw[last..])?);
    Ok(out.trim().to_owned())
}
/// True when the match at `start` is the tail of a hyphenated identifier such
/// as `src-tauri`, where a `\b` catalog/dictionary hit would mangle the name.
fn preceded_by_hyphen_ident(s: &str, start: usize) -> bool {
    let b = s.as_bytes();
    start >= 2 && b[start - 1] == b'-' && (b[start - 2] as char).is_ascii_alphanumeric()
}
/// Spoken identifier forms ASR emits as separate words: "normalization dot rs"
/// and "foo underscore bar". The right-hand side of `dot` must be a known file
/// extension or TLD, so prose ("the dot product", "three dot five") is untouched.
fn spoken_identifiers(text: &str) -> String {
    static DOT: OnceLock<Regex> = OnceLock::new();
    static UNDERSCORE: OnceLock<Regex> = OnceLock::new();
    let dot = DOT.get_or_init(|| {
        Regex::new(r"(?i)\b([A-Za-z][A-Za-z0-9_-]*)\s+dot\s+(rs|tsx|ts|jsx|js|mjs|cjs|json|toml|yaml|yml|md|txt|html|css|scss|py|swift|cpp|hpp|gguf|onnx|png|jpg|jpeg|svg|ico|lock|pdf|csv|log|sh|zsh|com|org|net|io|dev)\b").unwrap()
    });
    let text = dot
        .replace_all(text, |c: &regex::Captures| format!("{}.{}", &c[1], &c[2]))
        .into_owned();
    let under = UNDERSCORE.get_or_init(|| {
        Regex::new(r"(?i)\b([A-Za-z][A-Za-z0-9_]*)\s+underscore\s+([A-Za-z][A-Za-z0-9_]*)\b")
            .unwrap()
    });
    // Repeat for chains: "a underscore b underscore c".
    let mut text = text;
    for _ in 0..3 {
        let next = under
            .replace_all(&text, |c: &regex::Captures| format!("{}_{}", &c[1], &c[2]))
            .into_owned();
        if next == text {
            break;
        }
        text = next;
    }
    text
}
fn cardinal(phrase: &str) -> Option<String> {
    let words = phrase
        .split(|c: char| c.is_whitespace() || c == '-')
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>();
    let unit = |w: &str| {
        [
            "zero",
            "one",
            "two",
            "three",
            "four",
            "five",
            "six",
            "seven",
            "eight",
            "nine",
            "ten",
            "eleven",
            "twelve",
            "thirteen",
            "fourteen",
            "fifteen",
            "sixteen",
            "seventeen",
            "eighteen",
            "nineteen",
        ]
        .iter()
        .position(|x| *x == w)
        .map(|x| x as u64)
    };
    let tens = |w: &str| {
        [
            "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
        ]
        .iter()
        .position(|x| *x == w)
        .map(|x| 20 + 10 * x as u64)
    };
    let (mut total, mut current, mut previous_scale, mut kind) = (0u64, 0u64, u64::MAX, 0u8);
    for (i, w) in words.iter().enumerate() {
        if *w == "point" {
            if kind == 0 {
                return None;
            }
            let mut digits = String::new();
            for word in &words[i + 1..] {
                let n = if *word == "oh" { 0 } else { unit(word)? };
                if n > 9 {
                    return None;
                }
                digits.push(char::from(b'0' + n as u8))
            }
            return (!digits.is_empty()).then(|| format!("{}.{}", total + current, digits));
        }
        if *w == "and" {
            if ![3, 4].contains(&kind) || i + 1 == words.len() {
                return None;
            }
            continue;
        }
        if let Some(n) = unit(w) {
            if kind == 1 || kind == 5 || (kind == 2 && (n == 0 || n >= 10)) {
                return None;
            }
            current += n;
            kind = if n >= 10 { 5 } else { 1 };
            continue;
        }
        if let Some(n) = tens(w) {
            if ![0, 3, 4].contains(&kind) {
                return None;
            }
            current += n;
            kind = 2;
            continue;
        }
        if *w == "hundred" {
            if ![1, 5].contains(&kind) || current == 0 || current >= 100 {
                return None;
            }
            current *= 100;
            kind = 3;
            continue;
        }
        let scale = match *w {
            "thousand" => 1000,
            "lakh" => 100000,
            "million" => 1000000,
            "crore" => 10000000,
            "billion" => 1000000000,
            "trillion" => 1000000000000,
            _ => return None,
        };
        if current == 0 || scale >= previous_scale {
            return None;
        }
        total = total.checked_add(current.checked_mul(scale)?)?;
        current = 0;
        kind = 4;
        previous_scale = scale;
    }
    (kind != 0).then(|| (total + current).to_string())
}
const PROTECTED: &str = r"(?s)[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+[.][a-zA-Z]{2,}|\x60{3}.*?\x60{3}|\x60[^\x60\n]*\x60|https?://[^\s]+|(?:~/|/)[^\s]+";
const NUM_WORD: &str = r"(?:zero|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety|hundred|thousand|lakh|million|crore|billion|trillion|and|point|oh)";
const NUM_START: &str = r"(?:zero|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety)";
const UNIT_WORDS: &str = "frames per second|fps|gigabytes?|megabytes?|kilobytes?|terabytes?|gb|mb|kb|tb|milliseconds?|ms|seconds?|minutes?|hours?|days?|weeks?|months?|years?|percent|per cent|dollars?|euros?|rupees?|kilograms?|kilos?|kilometers?|meters?|centimeters?|millimeters?|liters?|litres?|pounds?|miles?|feet|inches|inch|degrees?|watts?|volts?|gigahertz|ghz|mhz";
fn unit_text(n: &str, u: &str) -> String {
    match u {
        "dollar" | "dollars" => format!("${n}"),
        "euro" | "euros" => format!("€{n}"),
        "rupee" | "rupees" => format!("₹{n}"),
        "percent" | "per cent" => format!("{n}%"),
        "fps" | "frames per second" => format!("{n} FPS"),
        "gigabyte" | "gigabytes" | "gb" => format!("{n} GB"),
        "megabyte" | "megabytes" | "mb" => format!("{n} MB"),
        "kilobyte" | "kilobytes" | "kb" => format!("{n} KB"),
        "terabyte" | "terabytes" | "tb" => format!("{n} TB"),
        "ghz" | "gigahertz" => format!("{n} GHz"),
        "mhz" => format!("{n} MHz"),
        _ => format!("{n} {u}"),
    }
}
fn ordinal_value(phrase: &str) -> Option<String> {
    // Composite ordinals only ("twenty first" -> "21st"): a lone "first" or
    // "second" is ordinary prose and stays. Stem + final-word value, except
    // hundredth/thousandth which multiply the stem.
    let words: Vec<&str> = phrase
        .split(|c: char| c.is_whitespace() || c == '-')
        .filter(|w| !w.is_empty())
        .collect();
    if words.len() < 2 {
        return None;
    }
    let last = words[words.len() - 1].to_lowercase();
    let base: u64 = match last.as_str() {
        "first" => 1,
        "second" => 2,
        "third" => 3,
        "fourth" => 4,
        "fifth" => 5,
        "sixth" => 6,
        "seventh" => 7,
        "eighth" => 8,
        "ninth" => 9,
        "tenth" => 10,
        "eleventh" => 11,
        "twelfth" => 12,
        "thirteenth" => 13,
        "fourteenth" => 14,
        "fifteenth" => 15,
        "sixteenth" => 16,
        "seventeenth" => 17,
        "eighteenth" => 18,
        "nineteenth" => 19,
        "twentieth" => 20,
        "thirtieth" => 30,
        "fortieth" => 40,
        "fiftieth" => 50,
        "sixtieth" => 60,
        "seventieth" => 70,
        "eightieth" => 80,
        "ninetieth" => 90,
        "hundredth" => 100,
        "thousandth" => 1000,
        _ => return None,
    };
    let stem = cardinal(&words[..words.len() - 1].join(" ").to_lowercase())?
        .parse::<u64>()
        .ok()?;
    let total = if base >= 100 {
        stem * base
    } else {
        stem + base
    };
    let suffix = match total % 100 {
        11..=13 => "th",
        _ => match total % 10 {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        },
    };
    Some(format!("{total}{suffix}"))
}
fn normalize_quantities(text: &str) -> String {
    static Q: OnceLock<Regex> = OnceLock::new();
    static V: OnceLock<Regex> = OnceLock::new();
    static AN: OnceLock<Regex> = OnceLock::new();
    static MINUS: OnceLock<Regex> = OnceLock::new();
    static BETWEEN: OnceLock<Regex> = OnceLock::new();
    static DECIMAL: OnceLock<Regex> = OnceLock::new();
    static ORDINAL: OnceLock<Regex> = OnceLock::new();
    static DIGITS: OnceLock<Regex> = OnceLock::new();
    const N: &str = NUM_WORD;
    const START: &str = NUM_START;
    let pattern = || format!(r"{START}(?:[ -]+{N}){{0,18}}");
    let v=V.get_or_init(||Regex::new(&format!(r"(?i)\b(Next\.js|GPT|version|Python|Node\.js|React|iOS|macOS|Rust)\s+({START}(?:[ -](?:one|two|three|four|five|six|seven|eight|nine))?(?: point(?: (?:zero|oh|one|two|three|four|five|six|seven|eight|nine))+)?)\b")).unwrap());
    let text = v
        .replace_all(text, |c: &regex::Captures| {
            match cardinal(&c[2].to_lowercase()) {
                Some(n) => format!(
                    "{}{}{n}",
                    &c[1],
                    if c[1].eq_ignore_ascii_case("GPT") {
                        "-"
                    } else {
                        " "
                    }
                ),
                None => c[0].to_owned(),
            }
        })
        .into_owned();
    let text = text.as_str();
    // "minus five degrees" must run before the general quantity pass, which
    // would otherwise convert "five degrees" and strand the "minus".
    let minus = MINUS.get_or_init(|| {
        Regex::new(&format!(
            r"(?i)\b(?:minus|negative)\s+({})\s+({UNIT_WORDS})\b",
            pattern()
        ))
        .unwrap()
    });
    let text = minus
        .replace_all(text, |c: &regex::Captures| {
            let Some(n) = cardinal(&c[1].to_lowercase()) else {
                return c[0].to_owned();
            };
            format!("-{}", unit_text(&n, &c[2].to_lowercase()))
        })
        .into_owned();
    let text = text.as_str();
    let q = Q.get_or_init(|| {
        Regex::new(&format!(
            r"(?i)\b({})(?:\s+to\s+({}))?\s+({UNIT_WORDS})\b",
            pattern(),
            pattern()
        ))
        .unwrap()
    });
    let text = q
        .replace_all(text, |c: &regex::Captures| {
            // "one or two years" is an idiom; never render "one or 2 years".
            let before = text[..c.get(0).unwrap().start()].trim_end().to_lowercase();
            if let Some(head) = before.strip_suffix(" or")
                && head
                    .rsplit(' ')
                    .next()
                    .is_some_and(|w| cardinal(w).is_some_and(|n| n.len() == 1))
            {
                return c[0].to_owned();
            }
            let Some(n) = cardinal(&c[1].to_lowercase()) else {
                return c[0].to_owned();
            };
            let n = if let Some(end) = c.get(2) {
                let Some(end) = cardinal(&end.as_str().to_lowercase()) else {
                    return c[0].to_owned();
                };
                format!("{n}–{end}")
            } else {
                n
            };
            unit_text(&n, &c[3].to_lowercase())
        })
        .into_owned();
    // "a hundred milliseconds", "an hour" quantities: leading article + scale.
    let an = AN.get_or_init(|| {
        Regex::new(&format!(
            r"(?i)\b(?:a|an)\s+((?:hundred|thousand|lakh|million|crore|billion|trillion)(?:[ -]+{N}){{0,17}})\s+({UNIT_WORDS})\b"
        ))
        .unwrap()
    });
    let text = an
        .replace_all(&text, |c: &regex::Captures| {
            let Some(n) = cardinal(&format!("one {}", c[1].to_lowercase())) else {
                return c[0].to_owned();
            };
            unit_text(&n, &c[2].to_lowercase())
        })
        .into_owned();
    // "between twenty and thirty milliseconds"
    let between = BETWEEN.get_or_init(|| {
        Regex::new(&format!(
            r"(?i)\bbetween\s+({})(?:\s+and\s+({}))\s+({UNIT_WORDS})\b",
            pattern(),
            pattern()
        ))
        .unwrap()
    });
    let text = between
        .replace_all(&text, |c: &regex::Captures| {
            let (Some(a), Some(b)) = (
                cardinal(&c[1].to_lowercase()),
                cardinal(&c[2].to_lowercase()),
            ) else {
                return c[0].to_owned();
            };
            unit_text(&format!("{a}–{b}"), &c[3].to_lowercase())
        })
        .into_owned();
    // Bare decimals: a number phrase containing point/dot ("sixteen point
    // five") is numeric by construction; prose has no other reading.
    let decimal = DECIMAL.get_or_init(|| {
        Regex::new(&format!(r"(?i)\b({START}(?:[ -]+(?:{N}|dot)){{0,18}})\b")).unwrap()
    });
    let text = decimal
        .replace_all(&text, |c: &regex::Captures| {
            let phrase = c[1].to_lowercase().replace(" dot ", " point ");
            if !phrase.contains(" point") && !phrase.ends_with("point") {
                return c[0].to_owned();
            }
            match cardinal(&phrase) {
                Some(n) if n.contains('.') => n,
                _ => c[0].to_owned(),
            }
        })
        .into_owned();
    // Composite ordinals ("twenty first" -> "21st"). The phrase alphabet is
    // number words plus ordinal words; ordinal_value validates the tail.
    let ordinal = ORDINAL.get_or_init(|| {
        Regex::new(&format!(
            r"(?i)\b({START}(?:[ -]+(?:{N}|first|second|third|fourth|fifth|sixth|seventh|eighth|ninth|tenth|eleventh|twelfth|thirteenth|fourteenth|fifteenth|sixteenth|seventeenth|eighteenth|nineteenth|twentieth|thirtieth|fortieth|fiftieth|sixtieth|seventieth|eightieth|ninetieth|hundredth|thousandth)){{0,17}})\b"
        ))
        .unwrap()
    });
    let text = ordinal
        .replace_all(&text, |c: &regex::Captures| {
            ordinal_value(&c[1].to_lowercase()).unwrap_or_else(|| c[0].to_owned())
        })
        .into_owned();
    // Digit inputs OpenWhispr already produced: canonical unit symbols/casing
    // ("50 percent" -> "50%", "120 fps" -> "120 FPS", "15 dollars" -> "$15").
    // The prefix group keeps an existing currency symbol from doubling.
    let digits = DIGITS.get_or_init(|| {
        Regex::new(r"(?i)(^|[^\d$€₹])(\d+(?:\.\d+)?)\s+(per cent|percent|frames per second|fps|gigabytes?|megabytes?|kilobytes?|terabytes?|gb|mb|kb|tb|gigahertz|ghz|mhz|dollars?|euros?|rupees?)\b").unwrap()
    });
    digits
        .replace_all(&text, |c: &regex::Captures| {
            format!("{}{}", &c[1], unit_text(&c[2], &c[3].to_lowercase()))
        })
        .into_owned()
}
fn apply_catalog(text: &str) -> R<String> {
    type Catalog = (Regex, HashMap<String, String>);
    static LEX: OnceLock<R<Catalog>> = OnceLock::new();
    let (re, map) = LEX
        .get_or_init(|| {
            let pairs: Vec<(String, String)> =
                serde_json::from_str(include_str!("vocab.json")).map_err(crate::storage::err)?;
            let map: HashMap<String, String> = pairs.into_iter().collect();
            let mut keys = map.keys().collect::<Vec<_>>();
            keys.sort_by_key(|s| std::cmp::Reverse(s.len()));
            let alternatives = keys
                .iter()
                .map(|s| regex::escape(s))
                .collect::<Vec<_>>()
                .join("|");
            let re = RegexBuilder::new(&format!(r"\b(?:{})\b", alternatives))
                .case_insensitive(true)
                .size_limit(32 * 1024 * 1024)
                .build()
                .map_err(crate::storage::err)?;
            Ok((re, map))
        })
        .as_ref()
        .map_err(Clone::clone)?;
    let protected = Regex::new(PROTECTED).map_err(crate::storage::err)?;
    let replace = |s: &str| {
        re.replace_all(s, |c: &regex::Captures| {
            if preceded_by_hyphen_ident(s, c.get(0).unwrap().start()) {
                return c[0].to_owned();
            }
            map.get(&c[0].to_lowercase())
                .cloned()
                .unwrap_or_else(|| c[0].to_owned())
        })
        .into_owned()
    };
    let mut out = String::new();
    let mut last = 0;
    for m in protected.find_iter(text) {
        out.push_str(&replace(&text[last..m.start()]));
        out.push_str(m.as_str());
        last = m.end()
    }
    out.push_str(&replace(&text[last..]));
    Ok(out)
}
/// Deterministic final formatting. Intent-preserving by construction: it only
/// changes whitespace, punctuation spacing, sentence-initial capitalization,
/// the standalone pronoun, and a missing terminal period. Protected spans
/// (code, URLs, paths) pass through byte-for-byte, and nothing is capitalized
/// when the token looks like an identifier, domain, camelCase name, acronym
/// with inner capitals, or a known abbreviation's continuation.
pub fn format(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let spans: Vec<(usize, usize)> = Regex::new(PROTECTED)
        .map(|re| re.find_iter(&text).map(|m| (m.start(), m.end())).collect())
        .unwrap_or_default();
    let in_span = |pos: usize| spans.iter().any(|&(s, e)| s <= pos && pos < e);
    // Previous word (letters and dots) ending at `end`, lowercased; used to
    // keep "e.g. the" and "Dr. smith" from being treated as new sentences.
    let prev_word = |s: &str, end: usize| -> String {
        s[..end]
            .chars()
            .rev()
            .take_while(|c| c.is_alphabetic() || *c == '.')
            .collect::<String>()
            .chars()
            .rev()
            .collect::<String>()
            .to_lowercase()
            .trim_matches('.')
            .to_owned()
    };
    let abbrev_no_cap = |w: &str| {
        matches!(
            w,
            "e.g" | "i.e" | "etc" | "vs" | "approx" | "dept" | "fig" | "no" | "vol" | "pp"
        ) || w.len() == 1
    };
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut out = String::new();
    let mut cap_next = true;
    let mut i = 0;
    while i < chars.len() {
        let (pos, c) = chars[i];
        if in_span(pos) {
            out.push(c);
            cap_next = false;
            i += 1;
            continue;
        }
        // List marker at a line start: keep it, capitalize what follows.
        if (out.is_empty() || out.ends_with('\n'))
            && (c.is_ascii_digit() || matches!(c, '-' | '*' | '+'))
        {
            let mut j = i;
            let mut marker = String::new();
            if c.is_ascii_digit() {
                while j < chars.len() && chars[j].1.is_ascii_digit() {
                    marker.push(chars[j].1);
                    j += 1;
                }
                if j < chars.len() && matches!(chars[j].1, '.' | ')') {
                    marker.push(chars[j].1);
                    j += 1;
                } else {
                    marker.clear();
                }
            } else {
                marker.push(c);
                j += 1;
            }
            if !marker.is_empty()
                && j < chars.len()
                && chars[j].1 == ' '
                && chars.get(j + 1).is_some_and(|&(_, n)| !n.is_whitespace())
            {
                out.push_str(&marker);
                out.push(' ');
                cap_next = true;
                i = j + 1;
                continue;
            }
        }
        match c {
            '\n' => {
                while out.ends_with(' ') {
                    out.pop();
                }
                if !out.is_empty() {
                    out.push('\n');
                }
                cap_next = true;
            }
            ' ' | '\t' => {
                let next = chars.get(i + 1).map(|&(_, n)| n);
                let punct_next = matches!(next, Some(',' | '.' | '!' | '?' | ';' | ':'));
                if !out.is_empty() && !out.ends_with([' ', '\n']) && !punct_next {
                    out.push(' ');
                }
            }
            '.' | '!' | '?' => {
                out.push(c);
                // A boundary needs following whitespace; without it this is a
                // decimal, domain, or filename ("example.com" must not become
                // "example.Com").
                let boundary = chars.get(i + 1).is_none_or(|&(_, n)| n.is_whitespace());
                // An ellipsis run never clears the flag: "...and" still
                // starts a sentence at the first letter.
                let in_ellipsis = c == '.'
                    && (chars.get(i + 1).is_some_and(|&(_, n)| n == '.')
                        || (i > 0 && chars[i - 1].1 == '.'));
                if !boundary && !in_ellipsis {
                    cap_next = false;
                } else if c == '.' && boundary {
                    // The word before the dot decides: a single letter or a
                    // known abbreviation is not a sentence end.
                    let before = prev_word(&out, out.len() - 1);
                    cap_next = !abbrev_no_cap(&before);
                } else {
                    cap_next = true;
                }
            }
            '0'..='9' => {
                out.push(c);
                cap_next = false;
            }
            _ if c.is_alphabetic() => {
                // Lookahead token: up to the next whitespace.
                let mut tok = String::new();
                let mut j = i;
                while j < chars.len() && !chars[j].1.is_whitespace() {
                    tok.push(chars[j].1);
                    j += 1;
                }
                let mut emit = c;
                let next = chars.get(i + 1).map(|&(_, n)| n);
                // Standalone pronoun anywhere: `i`, `i'm`, `i'll`, ...
                let standalone_i = c == 'i'
                    && (i == 0 || !chars[i - 1].1.is_alphanumeric())
                    && match next {
                        None => true,
                        Some(n) if n.is_whitespace() => true,
                        Some(n) if matches!(n, ',' | '.' | '!' | '?' | ';' | ':') => n != '.',
                        Some('\'') | Some('’') => matches!(
                            chars.get(i + 2).map(|&(_, n)| n),
                            Some('m') | Some('d') | Some('s') | Some('l') | Some('r')
                        ),
                        _ => false,
                    };
                if standalone_i {
                    emit = 'I';
                } else if cap_next && c.is_lowercase() {
                    let inner_upper = tok.chars().skip(1).any(|x| x.is_uppercase());
                    let identifierish = tok.trim_end_matches('.').contains(['.', '_', '(', '`'])
                        || tok.chars().any(|x| x.is_ascii_digit());
                    let title_abbrev = ["dr", "mr", "mrs", "ms", "prof", "sr", "jr", "e.g", "i.e"]
                        .contains(&tok.trim_end_matches('.').to_lowercase().as_str());
                    if !inner_upper && (!identifierish || title_abbrev) {
                        if let Some(u) = c.to_uppercase().next() {
                            emit = u;
                        }
                    }
                }
                out.push(emit);
                cap_next = false;
            }
            _ => out.push(c),
        }
        i += 1;
    }
    let mut out = out.trim_end().to_owned();
    // Terminal period for prose that ends mid-sentence. Skipped for lists,
    // and when the final token is a path, URL, code span, or filename —
    // appending there would corrupt the protected literal.
    if out.chars().last().is_some_and(|c| c.is_alphanumeric()) {
        let last = out.split_whitespace().last().unwrap_or("");
        let has_list = out.lines().any(|l| {
            Regex::new(r"^\s*(?:\d+[.)]|[-*+])\s").is_ok_and(|_| {
                let t = l.trim_start();
                let num = t.chars().take_while(|c| c.is_ascii_digit()).count();
                (num > 0
                    && matches!(t.chars().nth(num), Some('.' | ')'))
                    && t.chars().nth(num + 1) == Some(' '))
                    || (matches!(t.chars().next(), Some('-' | '*' | '+'))
                        && t.chars().nth(1) == Some(' '))
            })
        });
        let fileish = last.contains(['/', '`'])
            || last.rsplit('.').next().is_some_and(|ext| {
                (1..=8).contains(&ext.len())
                    && ext.chars().all(|c| c.is_ascii_alphabetic())
                    && last.contains('.')
            });
        if !has_list && !fileish {
            out.push('.');
        }
    }
    paragraphs(out)
}

/// Break long prose at complete sentences only. Never reflow an existing
/// layout or split a quoted literal, identifier, URL or code sample.
pub fn paragraphs(text: String) -> String {
    if text.contains(['\n', '`', '"', '“', '”']) || text.contains("://") {
        return text;
    }
    let total = text.split(' ').count();
    if total < 55 {
        return text;
    }
    let mut out = String::with_capacity(text.len());
    let mut start = 0;
    let mut cursor = 0;
    let mut words = 0;
    let mut tokens = text.split(' ').peekable();
    for index in 1..=total {
        let Some(word) = tokens.next() else { break };
        cursor += word.len() + 1;
        words += 1;
        if words < 28 || total - index < 15 || !word.ends_with(['.', '!', '?']) {
            continue;
        }
        if word.contains(['/', '_'])
            || word.trim_end_matches('.').contains('.')
            || word.trim_end_matches('.').chars().count() < 2
            || matches!(
                word.to_ascii_lowercase().as_str(),
                "mr." | "ms." | "mrs." | "dr." | "prof." | "vs." | "etc." | "no." | "st." | "fig."
            )
            || !tokens
                .peek()
                .and_then(|w| w.chars().next())
                .is_some_and(char::is_uppercase)
        {
            continue;
        }
        let end = cursor - 1;
        out.push_str(&text[start..end]);
        out.push_str("\n\n");
        start = end + 1;
        words = 0;
    }
    if start == 0 {
        return text;
    }
    out.push_str(&text[start..]);
    out
}

#[cfg(test)]
pub fn inspect(input: &str, output: &str) -> R<String> {
    let output = format(output);
    if output.is_empty() {
        return Err("OpenWhispr returned no text".into());
    }
    if output.contains("<|im_") || output.contains("<think>") {
        return Err("OpenWhispr returned template markers".into());
    }
    let literal=Regex::new(r"(?s)\x60{3}.*?\x60{3}|\x60[^\x60\n]*\x60|https?://[^\s]+|(?:~/|/)[^\s]+|\b[A-Za-z_][A-Za-z0-9_]*\.[A-Za-z0-9_.]+\b|\d+(?:\.\d+)*").map_err(crate::storage::err)?;
    let list = Regex::new(r"(?m)^\s*\d{1,3}[.)]\s+").map_err(crate::storage::err)?;
    let count = |s: &str| {
        let s = list.replace_all(s, "");
        let mut counts = BTreeMap::new();
        for m in literal.find_iter(&s) {
            *counts.entry(m.as_str().to_owned()).or_insert(0usize) += 1
        }
        counts
    };
    if count(input) != count(&output) {
        return Err("Cleanup changed protected quantities, paths, code or identifiers".into());
    }
    let negation = Regex::new(r"(?i)\b(?:no|not|never|cannot|without|neither|nor)\b|n['’]t\b")
        .map_err(crate::storage::err)?;
    if negation.find_iter(input).count() != negation.find_iter(&output).count() {
        return Err("Cleanup changed negation; original retained".into());
    }
    let word_count = input.split_whitespace().count();
    if word_count > 12 && output.split_whitespace().count() * 2 < word_count {
        return Err("Cleanup unexpectedly truncated the dictation".into());
    }
    let mut previous = "";
    for line in output.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if line == previous && line.len() > 16 {
            return Err("Cleanup repeated a line".into());
        }
        previous = line;
    }
    Ok(output)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idempotent_lists() {
        let x = "1. Next.js 16.5\n2. 120 FPS";
        assert_eq!(format(&format(x)), x);
        assert_eq!(inspect(x, x).unwrap(), x);
        assert!(inspect(x, "1. Next.js 16.4").is_err());
    }
    #[test]
    fn numbers_are_contextual() {
        assert_eq!(
            normalize_quantities("twenty five milliseconds and six gigabytes"),
            "25 milliseconds and 6 GB"
        );
        assert_eq!(
            normalize_quantities("twenty to thirty milliseconds"),
            "20–30 milliseconds"
        );
        assert_eq!(normalize_quantities("I have one thing"), "I have one thing");
        assert_eq!(normalize_quantities("fifteen dollars"), "$15");
    }
    #[test]
    fn literals() {
        let x = basic(
            "Use next js sixteen point five and one hundred twenty fps",
            &[],
        )
        .unwrap();
        assert_eq!(x, "Use Next.js 16.5 and 120 FPS");
        assert_eq!(basic(&x, &[]).unwrap(), x);
    }
}

#[cfg(test)]
mod group_tests {
    use super::*;
    #[test]
    fn nonoverlapping_groups() {
        let sentence = "This is a complete sentence with words. ";
        let s = sentence.repeat(170);
        let groups = cleanup_groups_by(&s, 1800, str::len).unwrap();
        assert!(groups.len() > 1);
        assert_eq!(groups.join(" "), s.trim());
        assert!(cleanup_groups_by(&"x".repeat(2300), 1800, str::len).is_err());
    }
}

#[cfg(test)]
mod integrity_tests {
    use super::*;
    #[test]
    fn rejects_changed_code_paths_and_negation() {
        assert!(
            inspect(
                "Do not run `rm -i` in /tmp/test",
                "Run `rm -i` in /tmp/test"
            )
            .is_err()
        );
        assert!(inspect("Use `foo()`", "Use `bar()`").is_err());
        assert!(inspect("Open /tmp/a", "Open /tmp/b").is_err());
        assert_eq!(
            inspect("Don't deploy", "Do not deploy.").unwrap(),
            "Do not deploy."
        );
    }
}

pub fn filler_only(text: &str) -> bool {
    let mut words = text
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .peekable();
    words.peek().is_some()
        && words.all(|w| {
            matches!(
                w.to_ascii_lowercase().as_str(),
                "um" | "uh" | "erm" | "er" | "hmm" | "ah" | "mm"
            )
        })
        && !text.chars().any(|c| c.is_numeric())
}
/// Resolve explicit dictation commands before editing. Keep ordinary mentions
/// ("a new line of business") and literals untouched.
pub fn dictated_layout(input: &str) -> Option<String> {
    static COMMAND: OnceLock<Regex> = OnceLock::new();
    let re = COMMAND.get_or_init(|| {
        Regex::new(&format!(
            r"(?i){PROTECTED}|(?:^|[.!?:,]\s+)(bullet point|new paragraph|new line)\b[,:.]?\s+"
        ))
        .unwrap()
    });
    let mut out = String::new();
    let mut last = 0;
    for c in re.captures_iter(input) {
        let Some(command) = c.get(1) else { continue };
        let prefix = input[last..command.start()].trim_end();
        let suffix = &input[c.get(0)?.end()..];
        if suffix.trim().is_empty() || suffix.to_ascii_lowercase().starts_with("of ") {
            continue;
        }
        let bullet = command.as_str().eq_ignore_ascii_case("bullet point");
        if prefix.is_empty() && !bullet {
            continue;
        }
        out.push_str(prefix.trim_end_matches(','));
        if !out.is_empty() {
            out.push('\n');
            if command.as_str().eq_ignore_ascii_case("new paragraph") {
                out.push('\n');
            }
        }
        if bullet {
            out.push_str("- ");
        }
        last = c.get(0)?.end();
    }
    if last == 0 {
        return None;
    }
    out.push_str(&input[last..]);
    Some(out)
}

/// Preserve the spelling of dictated addresses before the editor sees them.
pub fn spoken_addresses(text: &str) -> std::borrow::Cow<'_, str> {
    static SPOKEN: OnceLock<Regex> = OnceLock::new();
    let re = SPOKEN.get_or_init(|| Regex::new(&format!(
        r"(?i){PROTECTED}|\b([a-z0-9_%+-]+(?: dot [a-z0-9_%+-]+)*) at ([a-z0-9-]+(?: dot [a-z0-9-]+)* dot (?:com|net|org|edu|gov|io|dev|ai|co|in|uk))\b"
    )).unwrap());
    re.replace_all(text, |c: &regex::Captures| {
        if c.get(1).is_none() {
            return c[0].to_owned();
        }
        format!(
            "{}@{}",
            c[1].to_lowercase().replace(" dot ", "."),
            c[2].to_lowercase().replace(" dot ", ".")
        )
    })
}

fn email_pattern() -> &'static Regex {
    static EMAIL: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    EMAIL.get_or_init(|| Regex::new(r"(?i)[a-z0-9._%+-]+@[a-z0-9.-]+[.][a-z]{2,}").unwrap())
}

pub fn restore_single_address(input: &str, mut output: String) -> String {
    let mut before = email_pattern().find_iter(input);
    let mut after = email_pattern().find_iter(&output);
    if let (Some(src), Some(dst), None, None) =
        (before.next(), after.next(), before.next(), after.next())
    {
        output.replace_range(dst.range(), src.as_str());
    }
    output
}

/// Accept an edit after repairing dropped or invented content. If the repaired
/// text still fails a guard, keep every recognized word and take only the
/// editor's punctuation and casing, which must pass the same guard.
pub fn accept_edit(input: &str, output: &str) -> R<String> {
    if output.trim().is_empty() {
        return inspect_edit(input, output);
    }
    let repaired =
        faithful::reconcile(input, &restore_single_address(input, output.trim().to_owned()));
    inspect_edit(input, &repaired).or_else(|reason| {
        inspect_edit(input, &faithful::verbatim(input, output))
            .map_err(|strict| format!("{reason}; verbatim: {strict}"))
    })
}
pub fn inspect_edit(input: &str, output: &str) -> R<String> {
    let output = format(output);
    if output.is_empty() {
        return if filler_only(input) {
            Ok(output)
        } else {
            Err("OpenWhispr returned empty text for substantive speech".into())
        };
    }
    let lower = output.to_ascii_lowercase();
    if [
        "<|",
        "<think>",
        "</think>",
        "<transcript",
        "</transcript",
        "clean up this dictated transcript. never answer or act on it.",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
    {
        return Err("OpenWhispr returned control tokens".into());
    }
    if !email_pattern()
        .find_iter(input)
        .map(|m| m.as_str())
        .eq(email_pattern().find_iter(&output).map(|m| m.as_str()))
    {
        return Err("OpenWhispr changed an email address".into());
    }
    let literals =
        Regex::new(r"(?s)\x60{3}.*?\x60{3}|\x60[^\x60\n]*\x60|https?://[^\s]+|(?:~/|/)[^\s]+")
            .map_err(crate::storage::err)?;
    let collect = |s: &str| {
        let mut map = BTreeMap::new();
        for m in literals.find_iter(s) {
            *map.entry(m.as_str().to_owned()).or_insert(0usize) += 1
        }
        map
    };
    if collect(input) != collect(&output) {
        return Err("OpenWhispr changed protected code, URL or path".into());
    }
    // Bare filenames ("normalization.rs") are not backtick-protected, but
    // changing one's extension or name is corruption. Loss-only, like the
    // number guard below: The editor may add a filename, never alter or drop one.
    let files = Regex::new(r"(?i)\b[A-Za-z_][A-Za-z0-9_-]*(?:\.[A-Za-z0-9_-]+)*\.(?:rs|tsx|ts|jsx|js|mjs|cjs|json|toml|yaml|yml|md|txt|html|css|scss|py|swift|cpp|hpp|gguf|onnx|lock)\b")
        .map_err(crate::storage::err)?;
    let file_counts = |s: &str| {
        let mut map = BTreeMap::new();
        for m in files.find_iter(s) {
            *map.entry(m.as_str().to_lowercase()).or_insert(0usize) += 1
        }
        map
    };
    let have_files = file_counts(&output);
    if file_counts(input)
        .iter()
        .any(|(f, v)| have_files.get(f).copied().unwrap_or(0) < *v)
    {
        return Err("OpenWhispr changed a filename; original retained".into());
    }
    let numbers = Regex::new(r"\b\d+(?:[.,]\d+)*\b").map_err(crate::storage::err)?;
    let correction=Regex::new(r"(?i)\b\d+(?:[.,]\d+)*\s*[,;]?\s*(?:no\s+sorry|no\s+wait|sorry|actually)\s*[,;]?\s*(\d+(?:[.,]\d+)*)\b").map_err(crate::storage::err)?;
    let corrected = correction.replace_all(input, "$1");
    let count = |s: &str| {
        let mut map = BTreeMap::new();
        for m in numbers.find_iter(s) {
            *map.entry(m.as_str().replace(',', "")).or_insert(0usize) += 1
        }
        map
    };
    static MARKER: OnceLock<Regex> = OnceLock::new();
    let marker = MARKER.get_or_init(|| Regex::new(r"(?m)^[ \t]*\d{1,2}[.)][ \t]+").unwrap());
    let actual = if marker.find_iter(&output).count() >= 2 {
        count(&marker.replace_all(&output, ""))
    } else {
        count(&output)
    };
    let mut permitted = count(input);
    for (value, n) in spoken_numbers(input, false) {
        *permitted.entry(value).or_default() += n;
    }
    // "eight fifty" is how people say 850; cardinal() reads it as two values.
    static HUNDREDS: OnceLock<Regex> = OnceLock::new();
    let hundreds = HUNDREDS.get_or_init(|| Regex::new(
        r"(?i)\b(one|two|three|four|five|six|seven|eight|nine|1[0-9]|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty)\s+((?:twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety)(?:[ -](?:one|two|three|four|five|six|seven|eight|nine))?)\b"
    ).unwrap());
    for pair in hundreds.captures_iter(input) {
        if let (Some(h), Some(r)) = (
            cardinal(&pair[1].to_lowercase()),
            cardinal(&pair[2].to_lowercase()),
        ) {
            *permitted.entry(format!("{h}{r}")).or_default() += 1;
        }
    }
    // A clock phrase is two numbers, not a single cardinal. Permit only
    // the exact clock value actually present in the edited output.
    static CLOCK: OnceLock<Regex> = OnceLock::new();
    let clock = CLOCK.get_or_init(|| Regex::new(
        r"(?i)\b(one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve)\s+(oh [a-z]+|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|(?:twenty|thirty|forty|fifty)(?:[ -](?:one|two|three|four|five|six|seven|eight|nine))?)\b"
    ).unwrap());
    for pair in clock.captures_iter(input) {
        let minutes = pair[2].to_ascii_lowercase();
        if let (Some(h), Some(m)) = (
            cardinal(&pair[1].to_lowercase()),
            cardinal(minutes.trim_start_matches("oh ")),
        ) {
            let mm = format!("{m:0>2}");
            if output.contains(&format!("{h}:{mm}")) {
                *permitted.entry(h).or_default() += 1;
                *permitted.entry(mm).or_default() += 1;
            }
        }
    }
    if actual
        .iter()
        .any(|(value, n)| permitted.get(value).copied().unwrap_or_default() < *n)
    {
        return Err("OpenWhispr introduced a numeric value".into());
    }
    if count(&corrected)
        .iter()
        .any(|(n, v)| actual.get(n).copied().unwrap_or(0) < *v)
    {
        return Err("OpenWhispr removed a protected numeric value".into());
    }
    // ASR spells numbers out; The editor may turn them into digits or keep the words,
    // but must not drop or change them.
    let spoken = spoken_numbers(input, true);
    if !spoken.is_empty() {
        let mut have = actual.clone();
        for (n, v) in spoken_numbers(&output, false) {
            *have.entry(n).or_insert(0) += v
        }
        if spoken
            .iter()
            .any(|(n, v)| have.get(n).copied().unwrap_or(0) < *v)
        {
            return Err("OpenWhispr changed a spoken number; original retained".into());
        }
    }
    let retract =
        Regex::new(r"(?i)\bno\s+(?:sorry|wait|actually)\b").map_err(crate::storage::err)?;
    let neg = Regex::new(r"(?i)\b(?:no|not|never|cannot|without|neither|nor)\b|n['’]t\b")
        .map_err(crate::storage::err)?;
    let input_negations = neg
        .find_iter(&faithful::collapse_negations(&retract.replace_all(input, "")))
        .count();
    let output_negations = neg
        .find_iter(&faithful::collapse_negations(
            &retract.replace_all(&output, ""),
        ))
        .count();
    if input_negations != output_negations {
        return Err("OpenWhispr changed negation; original retained".into());
    }
    let words = input.split_whitespace().count();
    if words > 12 && output.split_whitespace().count() * 2 < words {
        return Err("OpenWhispr unexpectedly truncated the dictation".into());
    }
    if words > 12 && output.split_whitespace().count() > words * 2 {
        return Err("OpenWhispr unexpectedly expanded the dictation".into());
    }
    // Greedy repetition loops can stay inside every bound above while saying
    // almost nothing new (measured on real dictation at dup-4gram 0.65-0.99):
    // reject when repeated 4-grams dominate a substantive output.
    let ws: Vec<String> = output
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .filter(|w| !w.is_empty())
        .collect();
    if ws.len() >= 20 {
        let mut grams: BTreeMap<Vec<String>, usize> = BTreeMap::new();
        for g in ws.windows(4) {
            *grams.entry(g.to_vec()).or_insert(0) += 1
        }
        let total = ws.len() - 3;
        let dup: usize = grams.values().map(|c| c.saturating_sub(1)).sum();
        if total > 0 && dup * 100 > total * 35 {
            return Err("OpenWhispr repeated itself; original retained".into());
        }
    }
    Ok(output)
}
#[cfg(test)]
mod editor_contract_tests {
    use super::*;
    #[test]
    fn long_prose_breaks_only_between_sentences() {
        let prose = "This is a complete sentence with ten ordinary words here. ".repeat(6);
        let result = format(prose.trim());
        assert_eq!(result.matches("\n\n").count(), 1);
        assert_eq!(result.replace("\n\n", " "), prose.trim());
        assert_eq!(format(&result), result);
        let code = format!("`{}`", prose.trim());
        assert_eq!(format(&code), code);
    }
    #[test]
    fn explicit_layout_preserves_content_and_spacing() {
        for (input, expected) in [
            (
                "Tasks: bullet point ship it. Bullet point run tests.",
                "Tasks:\n- Ship it.\n- Run tests.",
            ),
            (
                "Bullet point check logs, bullet point deploy",
                "- Check logs\n- Deploy",
            ),
            (
                "Hi. New paragraph thanks. New line alex.",
                "Hi.\n\nThanks.\nAlex.",
            ),
        ] {
            assert_eq!(format(&dictated_layout(input).unwrap()), expected);
        }
        for text in [
            "Use a new line of credit.",
            "Explain bullet point syntax.",
            "`x. New line y`",
            "New line of products.",
        ] {
            assert_eq!(dictated_layout(text), None);
        }
    }
    #[test]
    fn restores_only_unambiguous_addresses() {
        let input = "email a@example.org";
        assert_eq!(
            restore_single_address(input, "Email a@example.com.".into()),
            "Email a@example.org."
        );
        assert!(
            inspect_edit(
                input,
                &restore_single_address(input, "Email a@example.org and b@example.org.".into())
            )
            .is_err()
        );
    }
    #[test]
    fn spoken_email_preserves_domain_and_protected_spans() {
        assert_eq!(
            spoken_addresses("send to jane dot doe at example dot org"),
            "send to jane.doe@example.org"
        );
        assert_eq!(spoken_addresses("meet at noon"), "meet at noon");
        assert_eq!(
            spoken_addresses("`foo at example dot org`"),
            "`foo at example dot org`"
        );
        assert_eq!(
            basic("jane@example.org", &[("jane".into(), "Jo".into())]).unwrap(),
            "jane@example.org"
        );
    }
    #[test]
    fn spoken_clock_must_match() {
        assert!(inspect_edit("Meet at three thirty tomorrow", "Meet at 3:30 tomorrow.").is_ok());
        assert!(inspect_edit("Meet at three thirty tomorrow", "Meet at 3:45 tomorrow.").is_err());
    }
    #[test]
    fn rejects_invented_numbers_changed_email_and_template_leaks() {
        assert!(inspect_edit("Send the report", "Send the report by 5.").is_err());
        assert!(inspect_edit("Email me@work.com", "Email them@work.com.").is_err());
        assert!(inspect_edit("Hello", "<transcript>Hello</transcript>").is_err());
        assert!(inspect_edit("Email me@work.com", "Email me@work.com.").is_ok());
    }
    #[test]
    fn filler_is_not_an_error() {
        assert_eq!(inspect_edit("um uh", "").unwrap(), "");
        assert!(inspect_edit("send the report", "").is_err());
    }
    #[test]
    fn spoken_numbers_and_corrections() {
        assert_eq!(
            inspect_edit(
                "the answer is forty two no sorry forty three",
                "The answer is 43."
            )
            .unwrap(),
            "The answer is 43."
        );
        assert!(inspect_edit("the answer is 42", "The answer is 43.").is_err());
        assert!(inspect_edit("do not run it", "Run it.").is_err());
        assert_eq!(
            inspect_edit("use 42 no sorry 43", "Use 43.").unwrap(),
            "Use 43."
        );
    }
    #[test]
    fn immutable_paths() {
        assert!(inspect_edit("Open /tmp/a", "Open /tmp/b").is_err());
    }
    #[test]
    fn expansion_loop_rejected() {
        let input =
            "please send the quarterly report to the finance team before the meeting starts today";
        assert!(inspect_edit(input,"Please send the quarterly report to the finance team before the meeting starts today. Please send the quarterly report to the finance team before the meeting starts today. Please send the quarterly report to the finance team before the meeting starts today.").is_err());
        assert!(inspect_edit(input,"Please send the quarterly report to the finance team before today's meeting starts.").is_ok());
    }
    #[test]
    fn repetition_loop_rejected_within_expansion_limit() {
        // Degenerate greedy loops can stay inside the 2x expansion bound (measured
        // on real dictation: repeated segments, dup-4gram ratio 0.65-0.99) and
        // previously passed every guard. A legit repeated short phrase must not.
        let input = "please remind me to call the finance team about the quarterly budget review meeting tomorrow morning at nine";
        let seg = "please remind me to call";
        let output = (0..5).map(|_| seg).collect::<Vec<_>>().join(" ");
        assert!(inspect_edit(input, &output).is_err());
        let legit = "Please remember that I will call you tomorrow morning and after lunch I will call you tomorrow afternoon before the meeting ends.";
        assert!(inspect_edit(legit, legit).is_ok());
    }
}

/// Split text into cleanup groups of at most `max_units` (per `measure`, e.g. OpenWhispr
/// tokens). Groups are balanced (k = ceil(total/max) roughly equal parts, so no
/// tiny tail), cut at the strongest boundary in reach (sentence end > clause
/// then space), never inside a protected literal, and never overlap or drop text:
/// `groups.join(" ") == input.trim()` modulo boundary whitespace.
pub fn cleanup_groups_by(
    input: &str,
    max_units: usize,
    measure: impl Fn(&str) -> usize,
) -> R<Vec<&str>> {
    const MAX_GROUPS: usize = 48;
    let input = input.trim();
    if input.is_empty() {
        return Err("No text to clean".into());
    }
    let protected = Regex::new(PROTECTED).map_err(crate::storage::err)?;
    let spans: Vec<(usize, usize)> = protected
        .find_iter(input)
        .map(|m| (m.start(), m.end()))
        .collect();
    // Candidate cut = byte index of a whitespace char; strength from the char before.
    let mut cuts: Vec<(usize, u8)> = Vec::new();
    for (i, c) in input.char_indices() {
        if !c.is_whitespace() || i == 0 || spans.iter().any(|&(s, e)| s < i && i < e) {
            continue;
        }
        let prev = input[..i].chars().next_back().unwrap_or(' ');
        if prev.is_whitespace() {
            continue;
        }
        let strength = match prev {
            '.' | '?' | '!' => 3,
            ',' | ';' | ':' => 2,
            _ => 1,
        };
        cuts.push((i, strength));
    }
    let mut groups = Vec::new();
    let mut start = 0usize;
    loop {
        let rest = input[start..].trim_start();
        let start_abs = input.len() - rest.len();
        let total = measure(rest);
        if total <= max_units {
            if !rest.is_empty() {
                groups.push(rest);
            }
            break;
        }
        let parts = total.div_ceil(max_units.max(1));
        let target = total.div_ceil(parts);
        let fits = |end: usize| measure(&input[start_abs..end]) <= max_units;
        let mine: Vec<(usize, u8)> = cuts
            .iter()
            .copied()
            .filter(|&(i, _)| i > start_abs)
            .collect();
        // Largest cut that still fits the bound (binary search: measure is monotone).
        let (mut lo, mut hi) = (0usize, mine.len());
        while lo < hi {
            let mid = (lo + hi) / 2;
            if fits(mine[mid].0) {
                lo = mid + 1
            } else {
                hi = mid
            }
        }
        if lo == 0 {
            return Err("Long dictation has no safe cleanup boundary".into());
        }
        let reach = &mine[..lo];
        // Prefer cuts near the balanced target: search the window [target*0.6, max]
        // for the strongest boundary, latest-first among equals near the target.
        let lowest = (target * 6) / 10;
        let mut best: Option<(usize, u8, usize)> = None;
        for &(i, st) in reach.iter().rev() {
            let units = measure(&input[start_abs..i]);
            if units < lowest {
                break;
            }
            let dist = units.abs_diff(target);
            let better = match best {
                None => true,
                Some((_, bs, bd)) => st > bs || (st == bs && dist < bd),
            };
            if better {
                best = Some((i, st, dist));
            }
        }
        let cut = best.map(|b| b.0).unwrap_or(reach[lo - 1].0);
        groups.push(input[start_abs..cut].trim_end());
        start = cut;
        if groups.len() >= MAX_GROUPS {
            return Err("Dictation exceeds cleanup group limit".into());
        }
    }
    Ok(groups)
}
/// Join cleaned groups with one space. ASR text carries no paragraph breaks;
/// cleanup groups are an internal split, so they must not invent paragraphs.
pub fn join_groups(parts: &[String]) -> String {
    parts
        .iter()
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
/// Text kept for one group: the guarded OpenWhispr output, or, when OpenWhispr failed or its
/// output was rejected, that group's own raw ASR text (never dropped, never
/// cleaned by a different group's output).
pub fn group_text(raw: &str, cleaned: R<String>) -> String {
    match cleaned {
        Ok(text) => text,
        Err(_) => raw.trim().to_owned(),
    }
}

/// Values of spoken number phrases ("twenty five" -> "25"). With `protect_only`,
/// keeps only phrases worth guarding: value >= 10 or multi-word, not followed
/// by an ordinal word ("twenty first"), and not retracted by a spoken
/// correction ("forty two no sorry forty three" keeps only 43).
fn spoken_numbers(s: &str, protect_only: bool) -> BTreeMap<String, usize> {
    static P: OnceLock<Regex> = OnceLock::new();
    static RETRACT: OnceLock<Regex> = OnceLock::new();
    let p =
        P.get_or_init(|| Regex::new(&format!(r"(?i)\b{NUM_START}(?:[ -]+{NUM_WORD})*\b")).unwrap());
    let retract = RETRACT.get_or_init(|| {
        Regex::new(r"(?i)^[\s,;]*(?:no\s+sorry|no\s+wait|sorry|actually|i\s+mean)[\s,;]*$").unwrap()
    });
    let found: Vec<_> = p.find_iter(s).collect();
    let mut out = BTreeMap::new();
    for (i, m) in found.iter().enumerate() {
        let mut words: Vec<&str> = m
            .as_str()
            .split(|c: char| c.is_whitespace() || c == '-')
            .filter(|w| !w.is_empty())
            .collect();
        while words
            .last()
            .is_some_and(|w| ["and", "point", "oh"].contains(&w.to_lowercase().as_str()))
        {
            words.pop();
        }
        let Some(value) = cardinal(&words.join(" ").to_lowercase()) else {
            continue;
        };
        if protect_only {
            let next = s[m.end()..]
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_lowercase();
            let next = next.trim_matches(|c: char| !c.is_alphanumeric());
            let ordinal = next.ends_with("th") || ["first", "second", "third"].contains(&next);
            let retracted = found
                .get(i + 1)
                .is_some_and(|n| retract.is_match(&s[m.end()..n.start()]));
            let small = words.len() < 2 && value.parse::<f64>().is_ok_and(|v| v < 10.);
            if ordinal || retracted || small {
                continue;
            }
        }
        *out.entry(value).or_insert(0usize) += 1
    }
    out
}

#[cfg(test)]
mod format_quality_tests {
    use super::*;
    fn fin(s: &str) -> String {
        format(&basic(s, &[]).unwrap())
    }
    #[test]
    fn punctuation_and_sentence_boundaries() {
        let cases = [
            ("hello world", "Hello world."),
            ("hello world. this is next", "Hello world. This is next."),
            (
                "already done! another one? yes indeed",
                "Already done! Another one? Yes indeed.",
            ),
            ("hello  world , again .", "Hello world, again."),
            (
                "dr. smith went home. then he left",
                "Dr. Smith went home. Then he left.",
            ),
            (
                "use e.g. the json format. i.e. structured",
                "Use e.g. the JSON format. I.e. structured.",
            ),
            ("...and then we left", "...And then we left."),
            ("\"quoted start\" she said", "\"Quoted start\" she said."),
            ("3 blind mice ran away", "3 blind mice ran away."),
            (
                "i think i'm ready. i will go",
                "I think I'm ready. I will go.",
            ),
            ("iPhone tips and API keys", "iPhone tips and API keys."),
            ("format() the output now", "format() the output now."),
            ("open /tmp/test/path.rs", "Open /tmp/test/path.rs"),
            (
                "check normalization.rs please",
                "Check normalization.rs please.",
            ),
            (
                "visit example.com or example.org today",
                "Visit example.com or example.org today.",
            ),
            (
                "see https://example.com/a?b=1 now",
                "See https://example.com/a?b=1 now.",
            ),
            ("", ""),
            ("um", "Um."),
        ];
        for (input, want) in cases {
            assert_eq!(fin(input), want, "input: {input:?}");
            assert_eq!(fin(&fin(input)), want, "idempotence: {input:?}");
        }
    }
    #[test]
    fn lists_are_preserved_not_punctuated() {
        let cases = [
            (
                "1. first item\n2. second item",
                "1. First item\n2. Second item",
            ),
            ("- bullet one\n- bullet two", "- Bullet one\n- Bullet two"),
            ("1. Next.js 16.5\n2. 120 FPS", "1. Next.js 16.5\n2. 120 FPS"),
        ];
        for (input, want) in cases {
            assert_eq!(fin(input), want, "input: {input:?}");
            assert_eq!(fin(&fin(input)), want, "idempotence: {input:?}");
        }
    }
    #[test]
    fn numbers_in_context() {
        let cases = [
            (
                "the value is sixteen point five units",
                "the value is 16.5 units",
            ),
            ("it is three dot five wide", "it is 3.5 wide"),
            ("a hundred milliseconds passed", "100 milliseconds passed"),
            ("a thousand dollars", "$1000"),
            (
                "between twenty and thirty milliseconds",
                "20–30 milliseconds",
            ),
            ("minus five degrees outside", "-5 degrees outside"),
            ("twenty five degrees", "25 degrees"),
            ("she is twenty five years old", "she is 25 years old"),
            ("two days ago", "2 days ago"),
            ("it dies in one or two years", "it dies in one or two years"),
            (
                "the result is 50 percent and 120 fps and 15 dollars",
                "the result is 50% and 120 FPS and $15",
            ),
            ("the twenty first item", "the 21st item"),
            ("one hundred twenty third", "123rd"),
            ("twenty to thirty milliseconds", "20–30 milliseconds"),
            ("fifteen dollars", "$15"),
            ("i have one thing", "i have one thing"),
            ("first open the file", "first open the file"),
            ("one of the two options", "one of the two options"),
            (
                "in twenty twenty six we shipped",
                "in twenty twenty six we shipped",
            ),
        ];
        for (input, want) in cases {
            assert_eq!(basic(input, &[]).unwrap(), want, "input: {input:?}");
            let once = fin(input);
            assert_eq!(fin(&once), once, "idempotence: {input:?}");
        }
    }
    #[test]
    fn spoken_identifiers_and_paths() {
        let cases = [
            (
                "open the normalization dot rs file",
                "open the normalization.rs file",
            ),
            ("visit example dot com", "visit example.com"),
            ("the dot product of matrices", "the dot product of matrices"),
            ("rename foo underscore bar to baz", "rename foo_bar to baz"),
            ("a underscore b underscore c", "a_b_c"),
            ("the src-tauri folder", "the src-tauri folder"),
            ("the tauri app", "the Tauri app"),
            (
                "run `cargo test` in /home/user now",
                "run `cargo test` in /home/user now",
            ),
            (
                "check `next js` and next js here",
                "check `next js` and Next.js here",
            ),
        ];
        for (input, want) in cases {
            assert_eq!(basic(input, &[]).unwrap(), want, "input: {input:?}");
        }
        // Hyphen guard is in the catalog path only on segments; /home/user is
        // protected wholesale and stays exact.
        assert_eq!(
            basic("open /tmp/next js/path", &[]).unwrap(),
            "open /tmp/next js/path"
        );
    }
    #[test]
    fn technical_names_from_vocab() {
        let pairs = [
            ("ui", "UI"),
            ("ux", "UX"),
            ("ios", "iOS"),
            ("macos", "macOS"),
            ("linux", "Linux"),
            ("usb", "USB"),
            ("deno", "Deno"),
            ("babel", "Babel"),
            ("vue", "Vue"),
            ("jenkins", "Jenkins"),
            ("opengl", "OpenGL"),
            ("open gl", "OpenGL"),
            ("ssl", "SSL"),
            ("tls", "TLS"),
            ("vpn", "VPN"),
            ("wifi", "Wi-Fi"),
            ("wi fi", "Wi-Fi"),
            ("bluetooth", "Bluetooth"),
            ("ascii", "ASCII"),
            ("unicode", "Unicode"),
            ("utf8", "UTF-8"),
            ("utf 8", "UTF-8"),
            ("base64", "Base64"),
            ("md5", "MD5"),
            ("sha256", "SHA-256"),
            ("ram", "RAM"),
            ("ssd", "SSD"),
            ("nvme", "NVMe"),
            ("http2", "HTTP/2"),
            ("azure", "Azure"),
            ("git", "Git"),
            ("safari", "Safari"),
            ("firefox", "Firefox"),
            ("python", "Python"),
            ("claude", "Claude"),
            ("gemini", "Gemini"),
        ];
        for (spoken, want) in pairs {
            let input = format!("the {spoken} thing");
            assert_eq!(
                basic(&input, &[]).unwrap(),
                format!("the {want} thing"),
                "input: {input:?}"
            );
        }
        // Ambiguous everyday words are deliberately not catalog entries.
        for input in ["go home and rest", "a notion of metal", "the prettier one"] {
            assert_eq!(basic(input, &[]).unwrap(), input, "input: {input:?}");
        }
    }
    #[test]
    fn negation_survives_full_pipeline() {
        for input in [
            "do not deploy on friday",
            "never run that command",
            "cannot open the file without permission",
            "neither option works nor does the other",
            "don't remove the file in /home/user",
        ] {
            let out = fin(input);
            let neg = |s: &str| {
                Regex::new(r"(?i)\b(?:no|not|never|cannot|without|neither|nor)\b|n't\b")
                    .unwrap()
                    .find_iter(s)
                    .count()
            };
            assert_eq!(neg(&out), neg(input), "input: {input:?} output: {out:?}");
        }
    }
    #[test]
    fn accepted_edits_apply_corrections_and_keep_negation() {
        for (raw, edited, want) in [
            (
                "the answer is forty two no sorry forty three",
                "The answer is 43.",
                "The answer is 43.",
            ),
            (
                "do not deploy this change",
                "Do not deploy this change.",
                "Do not deploy this change.",
            ),
            (
                "do not deploy this change",
                "Deploy this change.",
                "Do not deploy this change.",
            ),
        ] {
            assert_eq!(accept_edit(raw, edited).unwrap(), want, "{raw}");
        }
        assert!(!accept_edit("the answer is forty two no sorry forty three", "The answer is 44.")
            .is_ok_and(|t| t.contains("44")));
    }
    #[test]
    fn guard_adversarial_cases() {
        // Filename changed or dropped: rejected. Added by OpenWhispr: allowed.
        assert!(inspect_edit("open normalization.rs now", "Open normalization.txt now.").is_err());
        assert!(inspect_edit("open normalization.rs now", "Open the file now.").is_err());
        assert_eq!(
            inspect_edit(
                "open the normalization rs file",
                "Open normalization.rs please."
            )
            .unwrap(),
            "Open normalization.rs please."
        );
        // Negation flips rejected in each spelling.
        assert!(inspect_edit("i cannot run it", "I can run it.").is_err());
        assert!(inspect_edit("open it without force", "Open it with force.").is_err());
        // Spoken correction with "i mean" keeps only the corrected number.
        assert_eq!(
            inspect_edit("make it forty two i mean forty three", "Make it 43.").unwrap(),
            "Make it 43."
        );
        // Protected literals exact through the full pipeline.
        assert_eq!(
            fin("run `rm -i` in /tmp/test now"),
            "Run `rm -i` in /tmp/test now."
        );
    }
}

#[cfg(test)]
mod quality_tests {
    use super::*;
    #[test]
    fn spoken_number_words_are_protected() {
        // ASR emits numbers as words; a cleanup that drops or changes them must not pass.
        let input = "set the timeout to twenty five seconds and retry three hundred times";
        assert!(inspect_edit(input, "Set the timeout to seconds and retry 300 times.").is_err());
        assert!(inspect_edit(input, "Set the timeout to 26 seconds and retry 300 times.").is_err());
        assert!(inspect_edit(input, "Set the timeout to 25 seconds and retry 300 times.").is_ok());
        assert!(
            inspect_edit(
                input,
                "Set the timeout to twenty-five seconds and retry three hundred times."
            )
            .is_ok()
        );
        // Spoken retraction keeps only the corrected value.
        assert!(inspect_edit("make it forty two no sorry forty three", "Make it 43.").is_ok());
        // Small counting words are not protected ("one of the", "two of us").
        assert!(inspect_edit("one of the two options", "One of the two options.").is_ok());
        assert!(inspect_edit("one of the two options", "One of the options.").is_ok());
    }
    #[test]
    fn token_groups_are_bounded_balanced_and_lossless() {
        let words = |s: &str| s.split_whitespace().count();
        let s = "alpha beta gamma delta. ".repeat(12) + "tail words here";
        let groups = cleanup_groups_by(&s, 20, words).unwrap();
        assert!(groups.len() >= 3);
        assert!(groups.iter().all(|g| words(g) <= 20), "{groups:?}");
        assert_eq!(groups.join(" "), s.trim());
        // Prefers sentence ends over arbitrary spaces when one is in reach.
        assert!(
            groups[..groups.len() - 1].iter().all(|g| g.ends_with('.')),
            "{groups:?}"
        );
        // No sentence punctuation at all: still bounded, never cuts a protected literal.
        let flat = "word ".repeat(50) + "see /tmp/a/very/long/path " + &"word ".repeat(50);
        let g = cleanup_groups_by(&flat, 30, words).unwrap();
        assert!(g.iter().all(|x| words(x) <= 30));
        assert!(g.iter().any(|x| x.contains("/tmp/a/very/long/path")));
        assert_eq!(g.join(" "), flat.trim());
        // Balanced: no tiny tail group when the text is only a bit over the bound.
        let b = "one two three four five. ".repeat(5); // 25 words
        let g = cleanup_groups_by(&b, 20, words).unwrap();
        assert_eq!(g.len(), 2);
        assert!(g.iter().all(|x| words(x) >= 10), "{g:?}");
        assert_eq!(
            cleanup_groups_by("short text", 20, words).unwrap(),
            vec!["short text"]
        );
    }
    #[test]
    fn groups_rejoin_without_paragraph_breaks() {
        // ASR text has no paragraph breaks; cleanup groups are an internal split.
        let parts = vec![
            "First part.".to_string(),
            String::new(),
            "Second part.".to_string(),
        ];
        assert_eq!(join_groups(&parts), "First part. Second part.");
    }
    #[test]
    fn failed_group_falls_back_to_its_own_raw_text() {
        let raw = "please send the deck to priya before noon";
        assert_eq!(group_text(raw, Err("loop".into())), raw);
        assert_eq!(
            group_text(raw, Ok("Please send the deck to Priya before noon.".into())),
            "Please send the deck to Priya before noon."
        );
        assert_eq!(group_text("um uh", Ok(String::new())), "");
    }
}
