use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const CHUNKER: &str = "markdown-lines-v1";
const TARGET: usize = 3200;
const HARD_LIMIT: usize = 12000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Chunk {
    pub chunk_id: String,
    pub section_id: String,
    pub heading_path: Vec<String>,
    pub start_byte: usize,
    pub end_byte: usize,
    pub start_line: usize,
    pub end_line: usize,
    pub continued: bool,
    pub text: String,
}

fn heading(line: &str) -> Option<(usize, String)> {
    let trimmed = line.trim_end();
    let indentation = trimmed.len() - trimmed.trim_start_matches(' ').len();
    if indentation > 3 {
        return None;
    }
    let text = trimmed.trim_start_matches(' ');
    let level = text.bytes().take_while(|byte| *byte == b'#').count();
    if !(1..=6).contains(&level)
        || text
            .as_bytes()
            .get(level)
            .is_some_and(|b| !b.is_ascii_whitespace())
    {
        return None;
    }
    Some((
        level,
        text[level..].trim().trim_end_matches('#').trim().into(),
    ))
}

fn fence(line: &str) -> Option<(u8, usize, bool)> {
    let spaces = line.len() - line.trim_start_matches(' ').len();
    if spaces > 3 {
        return None;
    }
    let text = line.trim();
    let first = *text.as_bytes().first()?;
    if first != b'`' && first != b'~' {
        return None;
    }
    let count = text.bytes().take_while(|byte| *byte == first).count();
    (count >= 3).then(|| (first, count, text[count..].trim().is_empty()))
}

/// Classifies candidates without changing v1 boundaries or historical chunk IDs.
pub fn has_body(text: &str) -> bool {
    let mut lines = text.lines().peekable();
    let mut active_fence = None;
    while let Some(line) = lines.next() {
        if let Some((marker, count, only)) = fence(line) {
            match active_fence {
                Some((old, length)) if old == marker && count >= length && only => {
                    active_fence = None
                }
                None => active_fence = Some((marker, count)),
                _ => return true,
            }
            continue;
        }
        if line.trim().is_empty() {
            continue;
        }
        if active_fence.is_some() {
            return true;
        }
        let setext = |line: &str| {
            let value = line.trim();
            line.len() - line.trim_start_matches(' ').len() <= 3
                && !value.is_empty()
                && (value.bytes().all(|b| b == b'=') || value.bytes().all(|b| b == b'-'))
        };
        if heading(line).is_some() || setext(line) || lines.peek().is_some_and(|next| setext(next))
        {
            continue;
        }
        return true;
    }
    false
}

/// Byte ranges refer to the exact immutable body; oversized blocks are explicitly continued.
pub fn split(body: &str) -> Vec<Chunk> {
    if body.is_empty() {
        return vec![Chunk {
            chunk_id: "root-1".into(),
            section_id: "root".into(),
            heading_path: vec![],
            start_byte: 0,
            end_byte: 0,
            start_line: 1,
            end_line: 1,
            continued: false,
            text: String::new(),
        }];
    }
    let lines: Vec<_> = body.split_inclusive('\n').collect();
    let mut starts = Vec::with_capacity(lines.len() + 1);
    let mut offset = 0;
    for line in &lines {
        starts.push(offset);
        offset += line.len();
    }
    starts.push(offset);
    let mut sections = vec![(0, Vec::<String>::new())];
    let mut path = Vec::new();
    let mut levels = Vec::new();
    let mut active_fence = None;
    let mut safe_boundaries = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if let Some((marker, count, only)) = fence(line) {
            match active_fence {
                Some((old, length)) if old == marker && count >= length && only => {
                    active_fence = None
                }
                None => active_fence = Some((marker, count)),
                _ => (),
            }
            continue;
        }
        if active_fence.is_some() {
            continue;
        }
        if line.trim().is_empty() {
            safe_boundaries.push(starts[index + 1]);
        }
        let setext = if index > 0 && !lines[index - 1].trim().is_empty() {
            let text = line.trim();
            if !text.is_empty()
                && (text.bytes().all(|b| b == b'=') || text.bytes().all(|b| b == b'-'))
            {
                Some((
                    if text.starts_with('=') { 1 } else { 2 },
                    lines[index - 1].trim().to_string(),
                    index - 1,
                ))
            } else {
                None
            }
        } else {
            None
        };
        let found = heading(line)
            .map(|(level, title)| (level, title, index))
            .or(setext);
        if let Some((level, title, line_index)) = found {
            while levels.last().is_some_and(|old| *old >= level) {
                levels.pop();
                path.pop();
            }
            levels.push(level);
            path.push(title);
            let start = starts[line_index];
            if sections.last().is_some_and(|(old, _)| *old == start) {
                sections.pop();
            }
            sections.push((start, path.clone()));
        }
    }
    let mut output = Vec::new();
    for (section_index, (start, path)) in sections.iter().enumerate() {
        let end = sections
            .get(section_index + 1)
            .map_or(body.len(), |(end, _)| *end);
        if start == &end {
            continue;
        }
        let digest: String = Sha256::digest(path.join("/").as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let section_id = format!("s{}-{digest}", section_index + 1);
        let section_id = section_id[..section_id.len().min(32)].to_owned();
        let mut cursor = *start;
        let mut part = 0;
        while cursor < end {
            let mut boundary = (cursor + HARD_LIMIT).min(end);
            while !body.is_char_boundary(boundary) {
                boundary -= 1;
            }
            if end - cursor > TARGET {
                let target = cursor + TARGET;
                let index = safe_boundaries.partition_point(|point| *point < target);
                if let Some(chosen) = safe_boundaries
                    .get(index)
                    .filter(|chosen| **chosen <= boundary)
                {
                    boundary = *chosen;
                }
            }
            part += 1;
            output.push(Chunk {
                chunk_id: format!("{section_id}-{part}"),
                section_id: section_id.clone(),
                heading_path: path.clone(),
                start_byte: cursor,
                end_byte: boundary,
                start_line: starts[..lines.len()]
                    .partition_point(|point| *point <= cursor)
                    .max(1),
                end_line: starts[..lines.len()]
                    .partition_point(|point| *point < boundary)
                    .max(1),
                continued: part > 1 || boundary < end,
                text: body[cursor..boundary].into(),
            });
            cursor = boundary;
        }
    }
    output
}
