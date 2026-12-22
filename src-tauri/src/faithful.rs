//! Word-level reconciliation of the editor's output with the recognized words.
//!
//! The editor may punctuate, case, drop fillers and stutters, apply spoken
//! corrections and fix near-miss spellings. It may not delete or invent
//! content. Whole-text checks cannot see a missing clause, so align the words
//! and repair only the places where the edit is not one of those things.

#[derive(Clone, Debug)]
struct Word {
    /// Whitespace before the word, kept so edited line breaks survive.
    gap: String,
    text: String,
    key: String,
}

fn key(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
fn words(text: &str) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    let mut gap = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        let space = rest
            .find(|c: char| !c.is_whitespace())
            .unwrap_or(rest.len());
        gap.push_str(&rest[..space]);
        rest = &rest[space..];
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        if end == 0 {
            break;
        }
        out.push(Word {
            gap: std::mem::take(&mut gap),
            text: rest[..end].to_owned(),
            key: key(&rest[..end]),
        });
        rest = &rest[end..];
    }
    out
}

fn filler(k: &str) -> bool {
    matches!(
        k,
        "" | "um" | "umm" | "uh" | "uhh" | "erm" | "er" | "hmm" | "ah" | "mm" | "mhm" | "like"
            | "okay" | "ok" | "so" | "well" | "yeah" | "right" | "basically" | "actually"
            | "literally" | "just" | "kinda" | "kind" | "sort"
    )
}
fn function_word(k: &str) -> bool {
    matches!(
        k,
        "a" | "an" | "the" | "and" | "or" | "but" | "of" | "to" | "in" | "on" | "at" | "for"
            | "with" | "from" | "by" | "as" | "is" | "are" | "was" | "were" | "be" | "been"
            | "am" | "it" | "its" | "that" | "this" | "these" | "those" | "there" | "then"
            | "i" | "im" | "you" | "we" | "they" | "he" | "she" | "me" | "my" | "your" | "do"
            | "does" | "did" | "have" | "has" | "had" | "will" | "would" | "can" | "could"
            | "should" | "if" | "which" | "who" | "what"
    )
}
fn negation(k: &str) -> bool {
    matches!(k, "no" | "not" | "never" | "without" | "neither" | "nor" | "cannot" | "none")
        || (k.len() > 3 && k.ends_with("nt") && {
            matches!(
                &k[..k.len() - 2],
                "do" | "does" | "did" | "is" | "are" | "was" | "were" | "ca" | "could" | "would"
                    | "should" | "wo" | "have" | "has" | "had" | "ai" | "must" | "need"
            )
        })
}
/// Words the editor legitimately consumes when it renders a dictated symbol.
fn symbol_word(k: &str) -> bool {
    matches!(
        k,
        "dot" | "comma" | "period" | "colon" | "semicolon" | "slash" | "dash" | "hyphen"
            | "underscore" | "quote" | "unquote" | "exclamation" | "question" | "mark" | "bullet"
            | "point" | "newline" | "line" | "paragraph" | "percent" | "dollar" | "dollars"
            | "euro" | "euros" | "rupee" | "rupees" | "hashtag" | "ampersand" | "plus" | "equals"
    )
}
fn number_word(k: &str) -> bool {
    k.chars().any(|c| c.is_ascii_digit())
        || matches!(
            k,
            "zero" | "one" | "two" | "three" | "four" | "five" | "six" | "seven" | "eight"
                | "nine" | "ten" | "eleven" | "twelve" | "thirteen" | "fourteen" | "fifteen"
                | "sixteen" | "seventeen" | "eighteen" | "nineteen" | "twenty" | "thirty"
                | "forty" | "fifty" | "sixty" | "seventy" | "eighty" | "ninety" | "hundred"
                | "thousand" | "lakh" | "million" | "crore" | "billion" | "trillion" | "first"
                | "second" | "third" | "oh" | "half"
        )
}
fn content(k: &str) -> bool {
    negation(k) || !(filler(k) || function_word(k))
}

fn similarity(a: &str, b: &str) -> f32 {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let longest = a.len().max(b.len());
    if longest == 0 {
        return 1.;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let next = (diagonal + usize::from(x != y))
                .min(row[j] + 1)
                .min(row[j + 1] + 1);
            diagonal = row[j + 1];
            row[j + 1] = next;
        }
    }
    1. - row[b.len()] as f32 / longest as f32
}
/// A spelling or inflection fix of the same word, never a change of polarity
/// or value.
fn respelled(a: &str, b: &str) -> bool {
    if negation(a) != negation(b)
        || a.chars().chain(b.chars()).any(|c| c.is_ascii_digit())
        || a.chars().next() != b.chars().next()
    {
        return false;
    }
    let shortest = a.len().min(b.len());
    (shortest >= 3 && (a.starts_with(b) || b.starts_with(a)) && a.len().abs_diff(b.len()) <= 3)
        || (shortest >= 4 && similarity(a, b) >= 0.6)
}

/// "taste.md" renders three spoken words, so it never respells "taste".
fn inner_dot(text: &str) -> bool {
    text.trim_matches(|c: char| !c.is_alphanumeric()).contains('.')
}

/// Aligned (recognized, edited) index pairs, in order.
fn align(raw: &[Word], edited: &[Word]) -> Vec<(usize, usize)> {
    let (n, m) = (raw.len(), edited.len());
    let width = m + 1;
    let mut best = vec![0u32; (n + 1) * width];
    let score = |i: usize, j: usize| {
        let (a, b) = (&raw[i].key, &edited[j].key);
        if a.is_empty() || b.is_empty() {
            0
        } else if a == b {
            // Content anchors outrank function words, which recur everywhere.
            if content(a) { 5 } else { 3 }
        } else if !inner_dot(&edited[j].text) && respelled(a, b) {
            2
        } else {
            0
        }
    };
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            let s = score(i, j);
            let paired = if s > 0 {
                best[(i + 1) * width + j + 1] + s
            } else {
                0
            };
            best[i * width + j] = paired
                .max(best[(i + 1) * width + j])
                .max(best[i * width + j + 1]);
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < n && j < m {
        let s = score(i, j);
        let here = best[i * width + j];
        // Prefer the latest copy of a stutter: skip a raw word when nothing is lost.
        if here == best[(i + 1) * width + j] {
            i += 1
        } else if s > 0 && here == best[(i + 1) * width + j + 1] + s {
            out.push((i, j));
            i += 1;
            j += 1
        } else {
            j += 1
        }
    }
    out
}

fn retraction(raw: &[Word], start: usize, end: usize) -> bool {
    let from = start.saturating_sub(1);
    let to = (end + 3).min(raw.len());
    let k: Vec<&str> = raw[from..to].iter().map(|w| w.key.as_str()).collect();
    k.windows(2).any(|w| {
        matches!(
            (w[0], w[1]),
            ("no", "sorry")
                | ("no", "wait")
                | ("no", "actually")
                | ("i", "mean")
                | ("scratch", "that")
                | ("sorry", "i")
                | ("wait", "no")
        )
    }) || raw[start..end]
        .iter()
        .any(|w| matches!(w.key.as_str(), "sorry" | "rather"))
}

/// True when dropping `raw[start..end]` loses nothing the speaker said.
fn droppable(raw: &[Word], start: usize, end: usize) -> bool {
    if end - start <= 12 && retraction(raw, start, end) {
        return true;
    }
    const REACH: usize = 10;
    let near = |k: &str| {
        raw[start.saturating_sub(REACH)..start]
            .iter()
            .chain(&raw[end..(end + REACH).min(raw.len())])
            .any(|w| w.key == k || respelled(&w.key, k) || (k.len() >= 3 && w.key.starts_with(k)))
    };
    // "you know" and "I mean" are fillers only as phrases.
    let phrase = |i: usize| {
        let previous = i.checked_sub(1).map_or("", |p| raw[p].key.as_str());
        matches!((previous, raw[i].key.as_str()), ("you", "know") | ("i", "mean"))
    };
    (start..end).all(|i| {
        let k = raw[i].key.as_str();
        !content(k) || symbol_word(k) || phrase(i) || near(k)
    })
}
/// "forty two no sorry forty three" -> "43": the spoken "no" is a correction
/// cue, not a negation. The replacement must come from the corrected words;
/// numeric values are checked exactly by the caller.
fn corrected(raw: &[Word], start: usize, end: usize, edited: &[Word]) -> bool {
    let lost = &raw[start..end];
    let numeric = lost.iter().any(|w| number_word(&w.key));
    lost.len() <= 12
        && retraction(raw, start, end)
        && edited.iter().all(|e| {
            !content(&e.key)
                || (numeric && number_word(&e.key))
                || lost
                    .iter()
                    .any(|w| w.key == e.key || respelled(&w.key, &e.key))
        })
}
fn equivalent(raw: &[Word], edited: &[Word]) -> bool {
    let join = |w: &[Word]| w.iter().map(|w| w.key.as_str()).collect::<String>();
    let (a, b) = (join(raw), join(edited));
    if raw.iter().any(|w| negation(&w.key)) != edited.iter().any(|w| negation(&w.key)) {
        return false;
    }
    if raw.iter().any(|w| symbol_word(&w.key)) {
        return true;
    }
    if raw.iter().any(|w| number_word(&w.key)) || edited.iter().any(|w| number_word(&w.key)) {
        // Values are checked exactly by the caller's numeric guard.
        return raw.iter().any(|w| number_word(&w.key))
            && edited.iter().any(|w| number_word(&w.key));
    }
    matches!(
        (a.as_str(), b.as_str()),
        ("gonna", "goingto") | ("wanna", "wantto") | ("gotta", "haveto") | ("cause", "because")
    ) || similarity(&a, &b) >= 0.6
        || (a.len().min(b.len()) >= 4 && (a.contains(&b) || b.contains(&a)))
        || (!raw.iter().any(|w| content(&w.key)) && !edited.iter().any(|w| content(&w.key)))
}

fn ends_sentence(text: &str) -> bool {
    text.trim_end_matches(['"', '”', '\'', ')'])
        .ends_with(['.', '!', '?'])
}
fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}
fn decapitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}
/// Remove immediately repeated phrases from restored speech ("what does what
/// does"). Single content words stay: "very very" and "no no" can be meant.
fn without_stutter(run: &[Word]) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    for w in run {
        if matches!(w.key.as_str(), "um" | "umm" | "uh" | "uhh" | "erm" | "hmm") {
            continue;
        }
        out.push(w.clone());
        for n in (1..=5).rev() {
            if out.len() < 2 * n {
                continue;
            }
            let at = out.len() - n;
            let same = (0..n).all(|i| out[at + i].key == out[at - n + i].key);
            if same && (n > 1 || function_word(&w.key)) {
                out.truncate(at);
                break;
            }
        }
    }
    out
}

/// Merge the edit into the recognized words. The result keeps the editor's
/// punctuation, casing and layout everywhere its wording is accountable.
pub fn reconcile(raw: &str, edited: &str) -> String {
    let (raw, edited) = (words(raw), words(edited));
    if raw.is_empty() || edited.is_empty() || raw.len() * edited.len() > 4_000_000 {
        return edited_text(&edited);
    }
    let mut pairs = align(&raw, &edited);
    pairs.push((raw.len(), edited.len()));
    let mut out: Vec<Word> = Vec::with_capacity(edited.len());
    let (mut i, mut j) = (0, 0);
    for (next_raw, next_edited) in pairs {
        let (lost, added) = (&raw[i..next_raw], &edited[j..next_edited]);
        let layout = added
            .iter()
            .all(|w| w.key.is_empty() || (w.gap.contains('\n') && number_word(&w.key)));
        let keep_edit = if lost.is_empty() {
            layout
                || added
                    .iter()
                    .all(|w| !content(&w.key) || w.key.is_empty())
        } else if added.is_empty() || layout {
            droppable(&raw, i, next_raw)
        } else {
            equivalent(lost, added)
                || corrected(&raw, i, next_raw, added)
                || (droppable(&raw, i, next_raw) && !added.iter().any(|w| content(&w.key)))
        };
        if keep_edit {
            out.extend_from_slice(added)
        } else {
            // The words come from the recognizer, the sentence shape from the editor.
            let boundary = out.last().is_none_or(|w| ends_sentence(&w.text));
            let closing = added
                .last()
                .or(if boundary { None } else { out.last() })
                .and_then(|w| w.text.chars().next_back())
                .filter(|c| matches!(c, '.' | '!' | '?' | ','));
            let mut restored = without_stutter(lost);
            if let Some(first) = restored.first_mut() {
                if boundary {
                    first.text = capitalize(&first.text)
                }
                first.gap = added
                    .first()
                    .map(|w| w.gap.clone())
                    .unwrap_or_else(|| " ".into());
            }
            // "all of this I | Want you": the sentence begins at the pronoun.
            let mut pulled = None;
            if boundary
                && restored.len() > 2
                && restored.last().is_some_and(|w| {
                    matches!(
                        w.key.as_str(),
                        "i" | "we" | "you" | "they" | "he" | "she" | "it" | "and" | "so" | "but"
                            | "the" | "a" | "this" | "that" | "if" | "for"
                    )
                })
            {
                pulled = restored.pop().map(|mut w| {
                    w.text = capitalize(&w.text);
                    w
                });
            }
            let next_starts = edited
                .get(next_edited)
                .is_some_and(|w| w.text.starts_with(char::is_uppercase));
            // Up to three words open the next sentence rather than form one.
            let fragment = boundary
                && added.is_empty()
                && restored.len() <= 3
                && next_edited < edited.len()
                && restored
                    .last()
                    .is_some_and(|w| !w.text.ends_with(|c: char| c.is_ascii_punctuation()));
            if !fragment
                && let Some(last) = restored.last_mut()
                && !last.text.ends_with(|c: char| c.is_ascii_punctuation())
            {
                match closing {
                    Some(c) if !added.is_empty() => last.text.push(c),
                    _ if boundary && (next_starts || next_edited == edited.len()) => {
                        last.text.push('.')
                    }
                    _ => {}
                }
            }
            out.extend(restored);
            let joined = fragment || pulled.is_some();
            out.extend(pulled);
            if joined && next_edited < edited.len() {
                let mut next = edited[next_edited].clone();
                if raw[next_raw].text.starts_with(char::is_lowercase) {
                    next.text = decapitalize(&next.text)
                }
                out.push(next);
                (i, j) = (next_raw + 1, next_edited + 1);
                continue;
            }
        }
        if next_edited < edited.len() {
            out.push(edited[next_edited].clone())
        }
        i = next_raw + 1;
        j = next_edited + 1;
    }
    edited_text(&out)
}
fn edited_text(words: &[Word]) -> String {
    let mut out = String::new();
    for (i, w) in words.iter().enumerate() {
        if i > 0 {
            out.push_str(if w.gap.is_empty() { " " } else { &w.gap })
        }
        out.push_str(&w.text)
    }
    out
}

/// "don't don't don't do it" negates once.
pub fn collapse_negations(text: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for w in text.split_whitespace() {
        let k = key(w);
        if negation(&k) && out.last().is_some_and(|p| key(p) == k) {
            continue;
        }
        out.push(w)
    }
    out.join(" ")
}

/// Every recognized word in order, with only the editor's punctuation and
/// casing applied. Used when even the reconciled edit fails a guard.
pub fn verbatim(raw: &str, edited: &str) -> String {
    let (mut raw, edited) = (words(raw), words(edited));
    if raw.len() * edited.len() <= 4_000_000 {
        for (i, j) in align(&raw, &edited) {
            if raw[i].key == edited[j].key {
                let starts = i == 0 || ends_sentence(&raw[i - 1].text);
                raw[i].text = if !starts && raw[i].text.starts_with(char::is_lowercase) {
                    decapitalize(&edited[j].text)
                } else {
                    edited[j].text.clone()
                };
                if i > 0 {
                    raw[i].gap = edited[j].gap.clone()
                }
            }
        }
    }
    edited_text(&raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restores_a_deleted_sentence() {
        assert_eq!(
            reconcile(
                "What does it mean? What does it do? Why did you remove it?",
                "What does it do? Why did you remove it?"
            ),
            "What does it mean? What does it do? Why did you remove it?"
        );
        assert_eq!(
            reconcile(
                "we need market researching of ICP competitors all of this we do need that",
                "We need ICP competitors, all of this we do need that."
            ),
            "We need market researching of ICP competitors, all of this we do need that."
        );
    }
    #[test]
    fn keeps_filler_stutter_and_correction_edits() {
        for (raw, edited) in [
            ("um so I I think like it works", "I think it works."),
            (
                "it always gonna be it it always gonna be that bright flame",
                "It always gonna be that bright flame.",
            ),
            (
                "send it to David no sorry Sarah tomorrow",
                "Send it to Sarah tomorrow.",
            ),
            (
                "the answer is forty two no sorry forty three",
                "The answer is 43.",
            ),
            (
                "make it five hundred milliseconds",
                "Make it 500 milliseconds.",
            ),
            ("open taste dot md now", "Open taste.md now."),
            ("I'm gonna do it cause it broke", "I'm going to do it because it broke."),
            (
                "we need two things bullet speed bullet accuracy",
                "We need two things:\n- Speed\n- Accuracy",
            ),
        ] {
            assert_eq!(reconcile(raw, edited), edited, "{raw}");
        }
    }
    #[test]
    fn removes_invented_content_and_reverts_meaning_changes() {
        assert_eq!(
            reconcile("the agent will thrive", "The agent will thrive aggressively."),
            "The agent will thrive"
        );
        assert_eq!(
            reconcile("i can run it today", "I can't run it today."),
            "I can run it today."
        );
        assert_eq!(
            reconcile("deploy to staging tonight", "Deploy to production tonight."),
            "Deploy to staging tonight."
        );
    }
    #[test]
    fn verbatim_keeps_every_word_and_edited_punctuation() {
        let raw = "i don't think so we should not deploy it";
        let out = verbatim(raw, "I think so. We should deploy it.");
        assert_eq!(out, "I don't think so. We should not deploy it.");
    }
    #[test]
    fn restored_words_do_not_split_the_next_sentence() {
        assert_eq!(
            reconcile(
                "Want you to fix all of this I want you to convert every rating",
                "Want you to convert every rating."
            ),
            "Want you to fix all of this. I want you to convert every rating."
        );
    }
    #[test]
    fn layout_survives() {
        let edited = "First point here.\n\nSecond point here.";
        assert_eq!(reconcile("first point here second point here", edited), edited);
    }
}
