//! Deterministic CJK tokenization for the lexical baseline; semantic recall is separate.

use std::collections::BTreeSet;

fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff | 0x20000..=0x323af)
}

fn runs(text: &str) -> Vec<(bool, String)> {
    let mut output = Vec::new();
    let mut current = String::new();
    let mut cjk = false;
    for c in text.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() || c == '_' {
            let next = is_cjk(c);
            if !current.is_empty() && next != cjk {
                output.push((cjk, std::mem::take(&mut current)));
            }
            cjk = next;
            current.push(c);
        } else if !current.is_empty() {
            output.push((cjk, std::mem::take(&mut current)));
        }
    }
    if !current.is_empty() {
        output.push((cjk, current));
    }
    output
}

fn cjk_token(chars: &[char]) -> String {
    let mut token = String::from("z");
    for c in chars {
        token.push_str(&format!("{:x}x", *c as u32));
    }
    token
}

pub fn index_text(text: &str) -> String {
    let mut tokens = Vec::new();
    for (cjk, run) in runs(text) {
        if cjk {
            let chars: Vec<_> = run.chars().collect();
            tokens.extend(chars.iter().map(|c| cjk_token(&[*c])));
            tokens.extend(chars.windows(2).map(cjk_token));
        } else {
            tokens.push(run.clone());
            tokens.extend(run.split('_').filter(|s| !s.is_empty()).map(str::to_owned));
        }
    }
    tokens.join(" ")
}

pub fn match_query(text: &str) -> String {
    let mut tokens = BTreeSet::new();
    for (cjk, run) in runs(text) {
        if cjk {
            let chars: Vec<_> = run.chars().collect();
            if chars.len() == 1 {
                tokens.insert(cjk_token(&chars));
            } else {
                tokens.extend(chars.windows(2).map(cjk_token));
            }
        } else {
            tokens.insert(run);
        }
    }
    tokens
        .into_iter()
        .take(32)
        .map(|token| format!("\"{}\"", token.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" AND ")
}

pub(crate) struct RelaxedQuery {
    pub expression: String,
    pub anchors: Vec<String>,
    terms: Vec<(String, Vec<usize>)>,
    positions: usize,
}

impl RelaxedQuery {
    pub fn new(text: &str) -> Self {
        let anchors = text
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
            .filter(|s| s.contains('_') || s.contains('-'))
            .filter(|s| s.chars().any(|c| c.is_ascii_alphabetic()))
            .map(str::to_ascii_lowercase)
            .collect();
        let mut content = text.to_lowercase();
        for phrase in [
            "应该",
            "如何",
            "怎样",
            "怎么",
            "为什么",
            "什么",
            "哪些",
            "以后",
            "之后",
            "以前",
            "之前",
            "是否",
            "可以",
            "能够",
            "还能",
            "能否",
            "现在",
            "目前",
            "会自动",
            "吗",
            "呢",
            "的",
            "了",
        ] {
            content = content.replace(phrase, " ");
        }
        let mut terms: Vec<(String, Vec<usize>)> = Vec::new();
        let mut positions = 0;
        for (cjk, run) in runs(&content) {
            if cjk {
                let chars: Vec<_> = run.chars().collect();
                if chars.len() < 2 {
                    continue;
                }
                for (index, pair) in chars.windows(2).enumerate() {
                    let token = cjk_token(pair);
                    if let Some((_, slots)) = terms.iter_mut().find(|(old, _)| *old == token) {
                        slots.extend([positions + index, positions + index + 1]);
                    } else if terms.len() < 32 {
                        terms.push((token, vec![positions + index, positions + index + 1]));
                    }
                }
                positions += chars.len();
            } else if !["how", "what", "why", "the", "is", "a", "an", "to", "does"]
                .contains(&run.as_str())
            {
                if let Some((_, slots)) = terms.iter_mut().find(|(old, _)| *old == run) {
                    slots.push(positions);
                } else if terms.len() < 32 {
                    terms.push((run, vec![positions]));
                }
                positions += 1;
            }
        }
        let expression = terms
            .iter()
            .map(|(token, _)| format!("\"{}\"", token.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" OR ");
        let positions = terms
            .iter()
            .flat_map(|(_, slots)| slots.iter().copied())
            .collect::<BTreeSet<_>>()
            .len();
        Self {
            expression,
            anchors,
            terms,
            positions,
        }
    }

    pub fn matches_anchors(&self, text: &str) -> bool {
        self.anchors.iter().all(|anchor| {
            text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
                .any(|word| word.eq_ignore_ascii_case(anchor))
        })
    }

    /// Overlapping CJK bigrams cover character positions, not independent votes.
    pub fn coverage(&self, indexed: &str) -> usize {
        let tokens: BTreeSet<_> = indexed.split_whitespace().collect();
        let covered: BTreeSet<_> = self
            .terms
            .iter()
            .filter(|(token, _)| tokens.contains(token.as_str()))
            .flat_map(|(_, positions)| positions.iter().copied())
            .collect();
        (covered.len() * 1000)
            .checked_div(self.positions)
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relaxed_budget_counts_only_retained_positions_and_preserves_symbol_boundaries() {
        let query = (0..48)
            .map(|n| format!("word{n}"))
            .collect::<Vec<_>>()
            .join(" ");
        let relaxed = RelaxedQuery::new(&query);
        assert_eq!(relaxed.terms.len(), 32);
        assert_eq!(relaxed.coverage(&index_text(&query)), 1000);
        assert_eq!(relaxed.coverage("unrelated"), 0);
        let duplicate = RelaxedQuery::new("retry retry retry");
        assert_eq!(duplicate.terms.len(), 1);
        assert_eq!(duplicate.coverage("retry"), 1000);
        let anchored = RelaxedQuery::new("changes_apply 如何重试？");
        assert!(anchored.matches_anchors("调用 CHANGES_APPLY。"));
        assert!(!anchored.matches_anchors("prefix_changes_apply changes_apply_suffix"));
        let chinese = RelaxedQuery::new(
            "天地玄黄宇宙洪荒日月盈昃辰宿列张寒来暑往秋收冬藏闰余成岁律吕调阳云腾致雨露结为霜",
        );
        assert_eq!(chinese.terms.len(), 32);
        assert_eq!(
            chinese.coverage(&index_text(
                "天地玄黄宇宙洪荒日月盈昃辰宿列张寒来暑往秋收冬藏闰余成岁律吕调阳云腾致雨露结为霜"
            )),
            1000
        );
    }
}
