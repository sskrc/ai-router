//! Splitting Japanese-and-Latin text the same way everywhere.
//!
//! Whitespace and punctuation alone leave a Japanese phrase as one token
//! (`char::is_alphanumeric` is true for kanji and kana), so any matcher built
//! on them degrades to "whole phrase present or not". CJK runs are expanded
//! into character bi-grams; Latin and digit runs stay whole words.
//!
//! Two consumers share this: the lexical half of the RAG scorer, which wants
//! a deduplicated bag of tokens, and the photo lexical index, which wants the
//! ordered stream so that a bi-gram *phrase* still matches. They must agree,
//! because `photo_search_fts` stores what [`fts_document`] produces and is
//! queried with what [`fts_match_query`] produces from the user's words.

/// Ordered tokens, duplicates kept.
///
/// Order and repetition matter to the FTS index: "東京タワー 東京駅" has to
/// keep the second 東京 or the phrase `"東京 京駅"` no longer sits on
/// consecutive positions and the query for 東京駅 misses.
pub fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for word in text.to_lowercase().split(|ch: char| {
        !(ch.is_alphanumeric() || matches!(ch, '-' | '_' | '.' | '/' | ':' | '@' | '#'))
    }) {
        if word.is_empty() {
            continue;
        }
        push_word_tokens(word, &mut out);
    }
    out
}

/// Tokens with duplicates removed, order of first appearance kept.
pub fn unique_tokens(text: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    tokens(text)
        .into_iter()
        .filter(|token| seen.insert(token.clone()))
        .collect()
}

/// The text to store in `photo_search_fts.grams` for one asset.
///
/// FTS5's `unicode61` tokeniser does not segment Japanese and its `trigram`
/// tokeniser cannot match a two-character query at all (measured 2026-09-08:
/// `MATCH '東京'` returned nothing), so the segmentation happens here and the
/// index only ever sees space-separated tokens.
pub fn fts_document(text: &str) -> String {
    tokens(text).join(" ")
}

/// The text to store in the lone-kanji column of an index that has one
/// beside [`fts_document`]'s (`photo_search_fts.kanji`): every kanji of the
/// text, repeats kept so the ranking can tell a caption about a dog from one
/// that mentions it once.
///
/// Bigrams leave a one-kanji query nothing to match unless the kanji stood
/// alone in the text: 犬の散歩 is stored as 犬の・の散・散歩, so 犬 missed it
/// (PA-137).
pub fn fts_kanji(text: &str) -> String {
    text.chars()
        .filter(|ch| is_han(*ch))
        .map(String::from)
        .collect::<Vec<_>>()
        .join(" ")
}

/// [`fts_match_query`] for an index with a [`fts_kanji`] column: a word that
/// is one kanji is looked up there, every other word as a phrase of
/// `grams_column`. `None` as for [`fts_match_query`]. The column names are
/// the caller's constants, not input.
pub fn fts_match_query_with_kanji(
    query: &str,
    grams_column: &str,
    kanji_column: &str,
) -> Option<String> {
    let phrases: Vec<String> = word_tokens(query)
        .map(|tokens| match tokens.as_slice() {
            [single] if single.chars().count() == 1 && single.chars().all(is_han) => {
                format!("{kanji_column} : \"{single}\"")
            }
            _ => format!("{grams_column} : \"{}\"", tokens.join(" ")),
        })
        .collect();
    (!phrases.is_empty()).then(|| phrases.join(" AND "))
}

/// Each whitespace-separated word of a query as its tokens, skipping words
/// with none. A double quote can never appear inside a token — it is a
/// separator for [`tokens`] — but it is stripped anyway so a crafted query
/// cannot break out of a phrase.
fn word_tokens(query: &str) -> impl Iterator<Item = Vec<String>> + '_ {
    query.split_whitespace().filter_map(|word| {
        let word_tokens: Vec<String> = tokens(word)
            .into_iter()
            .map(|token| token.replace('"', ""))
            .filter(|token| !token.is_empty())
            .collect();
        (!word_tokens.is_empty()).then_some(word_tokens)
    })
}

fn push_word_tokens(word: &str, out: &mut Vec<String>) {
    let mut run: Vec<char> = Vec::new();
    let mut run_is_cjk = false;
    for ch in word.chars() {
        let cjk = is_cjk(ch);
        if !run.is_empty() && cjk != run_is_cjk {
            flush_run(&mut run, run_is_cjk, out);
        }
        run_is_cjk = cjk;
        run.push(ch);
    }
    flush_run(&mut run, run_is_cjk, out);
}

fn flush_run(run: &mut Vec<char>, run_is_cjk: bool, out: &mut Vec<String>) {
    if run.is_empty() {
        return;
    }
    if run_is_cjk {
        if run.len() == 1 {
            // A lone kanji ("山") still matters in Japanese; kana alone does not.
            if is_han(run[0]) {
                out.push(run.iter().collect());
            }
        } else {
            out.extend(run.windows(2).map(|pair| pair.iter().collect::<String>()));
        }
    } else if run.len() >= 2 {
        out.push(run.iter().collect());
    }
    run.clear();
}

pub fn is_han(ch: char) -> bool {
    matches!(ch as u32,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x2FA1F)
}

pub fn is_cjk(ch: char) -> bool {
    is_han(ch)
        || matches!(ch as u32,
            0x3040..=0x309F   // hiragana
            | 0x30A0..=0x30FF // katakana
            | 0x31F0..=0x31FF // katakana phonetic extensions
            | 0xFF66..=0xFF9F // half-width katakana
            | 0x3005..=0x3007 // 々 〆 〇
            | 0xAC00..=0xD7AF // hangul syllables
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn japanese_is_split_into_character_bigrams() {
        assert_eq!(
            unique_tokens("会議の議事録の場所"),
            vec!["会議", "議の", "の議", "議事", "事録", "録の", "の場", "場所"]
        );
    }

    #[test]
    fn latin_words_stay_whole_and_scripts_can_mix() {
        assert_eq!(
            unique_tokens("iPhone15 の写真 report_2024.pdf"),
            vec!["iphone15", "の写", "写真", "report_2024.pdf"]
        );
    }

    #[test]
    fn a_lone_kanji_survives_but_a_lone_kana_does_not() {
        assert_eq!(unique_tokens("山"), vec!["山"]);
        assert!(unique_tokens("の").is_empty());
        assert!(unique_tokens("a").is_empty());
    }

    #[test]
    fn the_document_stream_keeps_repeats_so_phrases_stay_consecutive() {
        // Deduplicating here would drop the second 東京 and leave 京駅 sitting
        // next to ワー, so the phrase for 東京駅 would no longer match.
        let document = fts_document("東京タワー 東京駅");
        assert_eq!(document, "東京 京タ タワ ワー 東京 京駅");
    }

}
