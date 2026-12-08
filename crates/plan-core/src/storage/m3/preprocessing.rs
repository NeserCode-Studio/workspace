use crate::chunking::{self, Chunk};

pub(super) const DOCUMENT_HEADING_V2: &str = "document-heading-v2";

fn bounded(text: &str, limit: usize) -> &str {
    let mut end = text.len().min(limit);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

pub(super) fn document_input(title: &str, chunk: &Chunk, preprocessing: &str) -> Option<String> {
    if chunk.text.trim().is_empty() {
        return None;
    }
    if preprocessing != DOCUMENT_HEADING_V2 {
        return Some(chunk.text.clone());
    }
    if !chunking::has_body(&chunk.text) {
        return None;
    }
    // Context affects only model input; citations and chunk hashes retain the original bytes.
    Some(format!(
        "Document: {}\nSection: {}\n\n{}",
        bounded(title, 512),
        bounded(&chunk.heading_path.join(" > "), 1536),
        chunk.text
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_is_utf8_bounded_and_original_chunk_remains_unchanged() {
        let original = "# 根\n\n## 子章节\n正文内容。\n";
        let mut chunk = chunking::split(original).pop().unwrap();
        let text = chunk.text.clone();
        chunk.heading_path = vec!["章".repeat(2000)];
        let input = document_input(&"题".repeat(2000), &chunk, DOCUMENT_HEADING_V2).unwrap();
        assert!(input.len() <= text.len() + 512 + 1536 + 32);
        assert!(input.ends_with(&text));
        assert_eq!(chunk.text, text);
        assert_eq!(document_input("题", &chunk, "raw-v1"), Some(text.clone()));
        assert_eq!(document_input("题", &chunk, "legacy-custom"), Some(text));
        let heading = chunking::split("# 只有标题\n").remove(0);
        assert!(document_input("题", &heading, DOCUMENT_HEADING_V2).is_none());
        assert!(document_input("题", &heading, "raw-v1").is_some());
    }
}
