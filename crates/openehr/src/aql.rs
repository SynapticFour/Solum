// SPDX-License-Identifier: BUSL-1.1
//! Limits an AQL query to one EHR.
//!
//! Solum does not look for the subject in the caller's text: a query can quote a
//! subject and still select everyone (`WHERE e/ehr_id/value != 'A'`). Solum adds
//! the filter itself, as `<alias>/ehr_id/value = '<ehr>' AND (<caller's WHERE>)`.
//!
//! For that the query must have the plain shape
//! `SELECT … FROM EHR <alias> … [WHERE …] [ORDER BY …] [LIMIT …]`. Anything this
//! small reader could take apart differently than EHRbase is refused: escapes in
//! strings, comments, unbalanced brackets, a second `EHR` or `FROM`.

use crate::OpenEhrError;

const KEYWORDS: &[&str] = &[
    "SELECT", "FROM", "EHR", "CONTAINS", "WHERE", "ORDER", "BY", "LIMIT", "OFFSET", "AND", "OR",
    "NOT",
];

struct Word<'a> {
    text: &'a str,
    start: usize,
    /// Open brackets around it.
    depth: usize,
}

impl Word<'_> {
    fn is(&self, keyword: &str) -> bool {
        self.text.eq_ignore_ascii_case(keyword)
    }

    fn end(&self) -> usize {
        self.start + self.text.len()
    }
}

fn refuse<T>(reason: &'static str) -> Result<T, OpenEhrError> {
    Err(OpenEhrError::AqlNotScopable(reason))
}

/// EHR ids go into a query and into URLs.
pub fn ehr_id_is_safe(ehr_id: &str) -> bool {
    ehr_id.len() <= 128
        && ehr_id.starts_with(|c: char| c.is_ascii_alphanumeric())
        && ehr_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
}

/// Rewrite `aql` so that it can return rows of `ehr_id` only.
pub fn scope_aql_to_ehr(aql: &str, ehr_id: &str) -> Result<String, OpenEhrError> {
    if !ehr_id_is_safe(ehr_id) {
        return refuse("the linked EHR id has unexpected characters");
    }
    let words = keywords_and_names(aql)?;

    let mut froms = words.iter().enumerate().filter(|(_, word)| word.is("FROM"));
    let (Some((from, from_word)), None) = (froms.next(), froms.next()) else {
        return refuse("exactly one FROM is required");
    };
    let names = (words.get(from + 1), words.get(from + 2));
    let (Some(class), Some(alias)) = names else {
        return refuse("FROM must start with EHR and an alias, such as FROM EHR e");
    };
    let spaces_only = |from: usize, to: usize| aql[from..to].trim().is_empty();
    if from_word.depth != 0
        || !class.is("EHR")
        || KEYWORDS.iter().any(|keyword| alias.is(keyword))
        || !spaces_only(from_word.end(), class.start)
        || !spaces_only(class.end(), alias.start)
    {
        return refuse("FROM must start with EHR and an alias, such as FROM EHR e");
    }
    if words.iter().filter(|word| word.is("EHR")).count() != 1 {
        return refuse("EHR may appear once, and not as an alias");
    }

    let rest = &words[from + 3..];
    let wheres: Vec<&Word> = words.iter().filter(|word| word.is("WHERE")).collect();
    let tail = rest
        .iter()
        .find(|word| word.depth == 0 && ["ORDER", "LIMIT", "OFFSET"].iter().any(|k| word.is(k)))
        .map_or(aql.len(), |word| word.start);
    let condition = match wheres[..] {
        [] => None,
        [word] if word.depth == 0 && alias.start < word.start && word.start < tail => Some(word),
        _ => return refuse("one WHERE is allowed, after FROM and before ORDER BY or LIMIT"),
    };
    let sources_end = condition.map_or(tail, |word| word.start);
    if rest
        .iter()
        .any(|word| word.start < sources_end && word.is(alias.text))
    {
        return refuse("the EHR alias may be defined only once");
    }

    let sources = aql[..sources_end].trim_end();
    let filter = format!("{}/ehr_id/value = '{ehr_id}'", alias.text);
    let scoped = match condition {
        None => format!("{sources}\nWHERE {filter}"),
        Some(word) => {
            let condition = aql[word.end()..tail].trim();
            if condition.is_empty() {
                return refuse("WHERE is empty");
            }
            format!("{sources}\nWHERE {filter} AND ({condition})")
        }
    };
    let tail = aql[tail..].trim();
    Ok(if tail.is_empty() {
        scoped
    } else {
        format!("{scoped}\n{tail}")
    })
}

/// Words outside strings, `[…]` and `{…}`, without path segments. Checks that
/// quotes and brackets pair up.
fn keywords_and_names(aql: &str) -> Result<Vec<Word<'_>>, OpenEhrError> {
    let bytes = aql.as_bytes();
    let mut words = Vec::new();
    let mut open: Vec<u8> = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let byte = bytes[at];
        match byte {
            b'\'' | b'"' => {
                let text = &bytes[at + 1..];
                let Some(length) = text.iter().position(|b| *b == byte) else {
                    return refuse("a string is not closed");
                };
                if text[..length].contains(&b'\\') {
                    return refuse("backslashes are not allowed");
                }
                at += length + 2;
                continue;
            }
            b'(' | b'[' | b'{' => open.push(byte),
            b')' | b']' | b'}' => {
                let expected = match byte {
                    b')' => b'(',
                    b']' => b'[',
                    _ => b'{',
                };
                if open.pop() != Some(expected) {
                    return refuse("brackets do not pair up");
                }
            }
            b'\\' => return refuse("backslashes are not allowed"),
            b'#' | b';' => return refuse("comments and several statements are not allowed"),
            _ if !byte.is_ascii() || (byte.is_ascii_control() && !byte.is_ascii_whitespace()) => {
                return refuse("only ASCII is allowed outside strings");
            }
            _ if byte.is_ascii_alphabetic() || byte == b'_' => {
                let length = bytes[at..]
                    .iter()
                    .position(|b| !b.is_ascii_alphanumeric() && *b != b'_')
                    .unwrap_or(bytes.len() - at);
                let path_segment = at > 0 && matches!(bytes[at - 1], b'/' | b'.' | b'-');
                let in_predicate = open.iter().any(|bracket| *bracket != b'(');
                if !path_segment && !in_predicate {
                    words.push(Word {
                        text: &aql[at..at + length],
                        start: at,
                        depth: open.len(),
                    });
                }
                at += length;
                continue;
            }
            _ => {
                let pair = bytes.get(at..at + 2);
                if [&b"--"[..], b"//", b"/*"].iter().any(|c| pair == Some(c)) {
                    return refuse("comments and several statements are not allowed");
                }
            }
        }
        at += 1;
    }
    if !open.is_empty() {
        return refuse("brackets do not pair up");
    }
    Ok(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EHR: &str = "7d44b88c-4199-4bad-97dc-d78268e01398";

    fn scoped(aql: &str) -> String {
        scope_aql_to_ehr(aql, EHR)
            .unwrap_or_else(|e| panic!("{aql}: {e}"))
            .replace('\n', " ")
            .replace(EHR, "X")
    }

    #[test]
    fn adds_the_filter_in_front_of_every_condition() {
        for (aql, expected) in [
            (
                "SELECT c FROM EHR e CONTAINS COMPOSITION c",
                "SELECT c FROM EHR e CONTAINS COMPOSITION c WHERE e/ehr_id/value = 'X'",
            ),
            (
                "SELECT c FROM EHR e CONTAINS COMPOSITION c WHERE e/ehr_id/value != 'A'",
                "SELECT c FROM EHR e CONTAINS COMPOSITION c WHERE e/ehr_id/value = 'X' AND (e/ehr_id/value != 'A')",
            ),
            (
                "select c from ehr e contains composition c where 1=1 OR c/name/value = 'where' order by c/x limit 5",
                "select c from ehr e contains composition c WHERE e/ehr_id/value = 'X' AND (1=1 OR c/name/value = 'where') order by c/x limit 5",
            ),
            (
                "SELECT e/ehr_id/value FROM EHR e[ehr_id/value='B'] CONTAINS (COMPOSITION c[openEHR-EHR-COMPOSITION.report.v1] AND SECTION s) LIMIT 1",
                "SELECT e/ehr_id/value FROM EHR e[ehr_id/value='B'] CONTAINS (COMPOSITION c[openEHR-EHR-COMPOSITION.report.v1] AND SECTION s) WHERE e/ehr_id/value = 'X' LIMIT 1",
            ),
            (
                "SELECT c FROM EHR e CONTAINS COMPOSITION c WHERE c/x matches {'it', 'FROM EHR f'} AND (c/y > 1)",
                "SELECT c FROM EHR e CONTAINS COMPOSITION c WHERE e/ehr_id/value = 'X' AND (c/x matches {'it', 'FROM EHR f'} AND (c/y > 1))",
            ),
        ] {
            assert_eq!(scoped(aql), expected);
        }
    }

    #[test]
    fn refuses_what_could_escape_the_filter() {
        for aql in [
            // closes the bracket around the caller's condition
            "SELECT c FROM EHR e CONTAINS COMPOSITION c WHERE 1=1) OR (1=1",
            // second root, not covered by the alias
            "SELECT c FROM EHR e CONTAINS COMPOSITION c AND EHR f",
            "SELECT c FROM EHR e CONTAINS (COMPOSITION c AND EHR f)",
            "SELECT c FROM EHR e CONTAINS COMPOSITION e",
            "SELECT c FROM COMPOSITION c",
            "SELECT c FROM COMPOSITION c CONTAINS EHR e",
            "SELECT c FROM EHR CONTAINS COMPOSITION c",
            "SELECT c FROM EHR [ehr_id/value='B'] e",
            "SELECT c FROM EHR ehr",
            "SELECT c FROM EHR e WHERE 1=1 WHERE 1=1",
            "SELECT c FROM EHR e LIMIT 1 WHERE 1=1",
            "SELECT c FROM EHR e WHERE",
            "SELECT c FROM EHR e FROM EHR f",
            // would comment out the filter
            "SELECT c FROM EHR e --",
            "SELECT c FROM EHR e //",
            "SELECT c FROM EHR e /*",
            "SELECT c FROM EHR e #",
            // strings that EHRbase may end elsewhere
            "SELECT c FROM EHR e WHERE c/x = 'a\\' OR 1=1 OR c/x = '",
            "SELECT c FROM EHR e WHERE c/x = 'a",
            "SELECT c FROM EHR e\u{2028}WHERE 1=1",
            "SELECT c FROM EHR e WHERE (1=1]",
            "",
        ] {
            assert!(scope_aql_to_ehr(aql, EHR).is_err(), "{aql}");
        }
    }

    #[test]
    fn ehr_id_cannot_break_out() {
        for id in ["", "a' OR '1'='1", "..", "../x", "a/b", "a b"] {
            assert!(scope_aql_to_ehr("SELECT c FROM EHR e", id).is_err(), "{id}");
        }
    }
}
