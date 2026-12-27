//! Sequences: `{a,b}`, `{1-9}` and `_` for nothing.

/// Takes the next part of `text`, up to a character of `separators`, from `at`.
/// Returns it with where the search ended and the separators around it. A backslash
/// keeps a separator in the part.
pub(crate) fn token(text: &[u8], at: usize, separators: &[u8]) -> (Vec<u8>, usize, Vec<u8>) {
    let (mut part, mut skipped) = (Vec::new(), Vec::new());
    let mut i = at;
    while let Some(&byte) = text.get(i) {
        if byte == b'\\' {
            match text.get(i + 1) {
                Some(next) if *next == b'\\' || separators.contains(next) => {
                    part.push(*next);
                    i += 2;
                }
                Some(next) => {
                    part.extend([byte, *next]);
                    i += 2;
                }
                None => i += 1,
            }
        } else if separators.contains(&byte) {
            let rest = text[i..].iter();
            let run = rest.take_while(|b| separators.contains(b)).copied();
            let before = skipped.len();
            skipped.extend(run);
            i += skipped.len() - before;
            if !part.is_empty() {
                break;
            }
        } else {
            part.push(byte);
            i += 1;
        }
    }
    (part, i, skipped)
}

/// Text between sequences, or what is in one.
struct Chunk {
    text: Vec<u8>,
    is_sequence: bool,
    item: Vec<u8>,
    /// Where the item after this one starts, once there is an item.
    next: Option<usize>,
    /// What is left of a range such as `1-9`.
    range: (u8, u8),
}

const NO_RANGE: (u8, u8) = (1, 0);

impl Chunk {
    fn new(is_sequence: bool) -> Self {
        Self {
            text: Vec::new(),
            is_sequence,
            item: Vec::new(),
            next: None,
            range: NO_RANGE,
        }
    }

    fn take_item(&mut self, at: usize) {
        let (item, next, _) = token(&self.text, at, b",");
        self.item = item;
        self.next = Some(next);
    }
}

/// Text with sequences, which gives one result per item.
pub(crate) struct Template {
    chunks: Vec<Chunk>,
}

impl Template {
    pub(crate) fn new(text: &[u8]) -> Self {
        let mut chunks = Vec::new();
        let mut chunk = Chunk::new(false);
        let mut i = 0;
        while let Some(&byte) = text.get(i) {
            i += 1;
            match byte {
                b'\\' => {
                    let next = text.get(i).copied();
                    let escapes = match next {
                        Some(b'{' | b'}') => true,
                        Some(b'\\') => !chunk.is_sequence,
                        _ => false,
                    };
                    if !escapes {
                        chunk.text.push(byte);
                    }
                    chunk.text.extend(next);
                    i += 1;
                }
                b'{' | b'}' => {
                    let is_sequence = byte == b'{';
                    if chunk.text.is_empty() {
                        chunk.is_sequence = is_sequence;
                    } else {
                        chunks.push(std::mem::replace(&mut chunk, Chunk::new(is_sequence)));
                    }
                }
                _ => chunk.text.push(byte),
            }
        }
        chunks.push(chunk);
        Self { chunks }
    }

    /// Whether every result is the same.
    pub(crate) fn is_constant(&self) -> bool {
        matches!(self.chunks.as_slice(), [chunk] if !chunk.is_sequence)
    }

    /// The next result. Empty when there are no more, or if a result is empty,
    /// where sxhkd stops too.
    pub(crate) fn next(&mut self) -> Vec<u8> {
        if let [chunk] = self.chunks.as_slice()
            && !chunk.is_sequence
        {
            return chunk.text.clone();
        }
        let mut result = Vec::new();
        // The first sequence that has another item goes on. Those before it start
        // again, and those after it stay.
        let mut advanced = false;
        for chunk in &mut self.chunks {
            if !chunk.is_sequence {
                result.extend_from_slice(&chunk.text);
                continue;
            }
            if !advanced {
                if chunk.range.0 < chunk.range.1 {
                    chunk.range.0 += 1;
                    advanced = true;
                } else {
                    chunk.range = NO_RANGE;
                }
            }
            match chunk.next {
                None => {
                    advanced = true;
                    chunk.take_item(0);
                }
                Some(at) if !advanced && chunk.range.0 > chunk.range.1 => {
                    if at >= chunk.text.len() {
                        chunk.take_item(0);
                    } else {
                        chunk.take_item(at);
                        advanced = true;
                    }
                }
                Some(_) => {}
            }
            if chunk.range.0 > chunk.range.1
                && let [from, b'-', to] = chunk.item[..]
            {
                chunk.range = (from, to);
            }
            if chunk.range.0 <= chunk.range.1 {
                result.push(chunk.range.0);
            } else if chunk.item != b"_" {
                result.extend_from_slice(&chunk.item);
            }
        }
        if advanced { result } else { Vec::new() }
    }
}
