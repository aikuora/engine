//! The items at the top of a Rust file, read as text: enough to tell a re-export from a function,
//! and which trait an `impl` does for which type.

/// What an item can be, by the keyword that says it.
const KEYWORDS: [&str; 11] = [
    "fn", "struct", "enum", "union", "trait", "impl", "type", "const", "static", "mod", "use",
];

/// The items that hold braces and still end only at their semicolon.
const ENDING_IN_SEMICOLON: [&str; 4] = ["use", "const", "static", "type"];

/// One item at the top of a file, without its attributes and comments.
pub struct Item {
    /// Its 1-based line.
    pub line: usize,
    /// Its words and signs, up to its body when it has one.
    tokens: Vec<String>,
}

impl Item {
    /// Whether an index may hold it: a module in a file of its own, or a re-export.
    pub fn is_index(&self) -> bool {
        let words: Vec<&str> = self.tokens.iter().map(String::as_str).collect();
        match keyword(&self.tokens) {
            Some((at, "mod")) => matches!(words[at..], [_, _, ";"]),
            Some((_, "use")) => words[0] == "pub",
            _ => false,
        }
    }

    /// The name of the item, when it is one of `kinds`.
    pub fn named(&self, kinds: &[&str]) -> Option<&str> {
        let (at, found) = keyword(&self.tokens)?;
        kinds
            .contains(&found)
            .then(|| self.tokens.get(at + 1).map(String::as_str))
            .flatten()
    }

    /// The trait the item implements and the type it does it for, each by its last name alone.
    pub fn implemented(&self) -> Option<(&str, &str)> {
        let (at, "impl") = keyword(&self.tokens)? else {
            return None;
        };
        let outside = outside_generics(&self.tokens[at + 1..]);
        let mut sides = outside
            .split(|token| *token == "where")
            .next()?
            .split(|token| *token == "for");
        let last_name = |side: &[&'_ str]| side.iter().rposition(|token| is_word(token));
        let (left, right) = (sides.next()?, sides.next()?);
        Some((left[last_name(left)?], right[last_name(right)?]))
    }

    /// What the item is and its name, such as `fn admit`, to say it in a message.
    pub fn summary(&self) -> String {
        let from = keyword(&self.tokens).map_or(0, |(at, _)| at);
        let words: Vec<&str> = self.tokens[from..]
            .iter()
            .map(String::as_str)
            .take_while(|token| is_word(token))
            .collect();
        words.join(" ")
    }
}

/// Every item at the top of `code`, in order.
pub fn items(code: &str) -> Vec<Item> {
    let bare = bare(code);
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(start) = bare[at..].find(|c: char| !c.is_whitespace()) {
        at += start;
        let rest = &bare[at..];
        if rest.starts_with('#') {
            at += attribute_length(rest);
            continue;
        }
        let text = &rest[..item_length(rest)];
        let head = text.find('{').map_or(text, |body| &text[..=body]);
        found.push(Item {
            line: bare[..at].matches('\n').count() + 1,
            tokens: tokens(head),
        });
        at += text.len();
    }
    found
}

/// Every word and sign of `code`, without its comments and strings.
pub fn all_tokens(code: &str) -> Vec<String> {
    tokens(&bare(code))
}

/// Where the keyword that says what an item is stands, and the keyword. A `const fn` is a `fn`.
fn keyword(tokens: &[String]) -> Option<(usize, &str)> {
    tokens
        .iter()
        .enumerate()
        .map(|(at, token)| (at, token.as_str()))
        .find(|(at, token)| {
            let of_function = *token == "const"
                && tokens
                    .get(at + 1)
                    .is_some_and(|next| ["fn", "async", "unsafe", "extern"].contains(&&**next));
            KEYWORDS.contains(token) && !of_function
        })
}

/// The tokens outside every `<...>`. The `>` of an arrow closes nothing.
fn outside_generics(tokens: &[String]) -> Vec<&str> {
    let mut outside = Vec::new();
    let mut depth = 0_usize;
    let mut previous = "";
    for token in tokens.iter().map(String::as_str) {
        match token {
            "<" => depth += 1,
            ">" if previous != "-" => depth = depth.saturating_sub(1),
            _ if depth == 0 => outside.push(token),
            _ => {}
        }
        previous = token;
    }
    outside
}

fn is_word(token: &str) -> bool {
    token
        .chars()
        .next()
        .is_some_and(|first| first.is_alphanumeric() || first == '_')
}

fn tokens(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut in_word = false;
    for character in text.chars() {
        let of_word = character.is_alphanumeric() || character == '_';
        match found.last_mut() {
            Some(word) if of_word && in_word => word.push(character),
            _ if !character.is_whitespace() => found.push(character.to_string()),
            _ => {}
        }
        in_word = of_word;
    }
    found
}

/// The length of the attribute `text` starts with, up to its closing bracket.
fn attribute_length(text: &str) -> usize {
    let mut depth = 0_usize;
    for (at, character) in text.char_indices() {
        match character {
            '[' => depth += 1,
            ']' if depth == 1 => return at + 1,
            ']' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    text.len()
}

/// The length of the item `text` starts with, up to the end of its body or its semicolon.
fn item_length(text: &str) -> usize {
    let first_line = tokens(text.lines().next().unwrap_or_default());
    let to_semicolon =
        keyword(&first_line).is_some_and(|(_, found)| ENDING_IN_SEMICOLON.contains(&found));
    let mut depth = 0_usize;
    for (at, character) in text.char_indices() {
        match character {
            '{' | '(' | '[' => depth += 1,
            '}' | ')' | ']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        let ends = character == ';' || (character == '}' && !to_semicolon);
        if depth == 0 && ends {
            return at + 1;
        }
    }
    text.len()
}

/// `code` with every comment, string and character literal blanked and its lines kept, so what is
/// left is only code.
fn bare(code: &str) -> String {
    let mut bare = String::with_capacity(code.len());
    let mut rest = code;
    while let Some(first) = rest.chars().next() {
        let blanked = blanked_length(rest);
        if blanked == 0 {
            bare.push(first);
            rest = &rest[first.len_utf8()..];
            continue;
        }
        let (text, after) = rest.split_at(blanked);
        bare.extend(text.chars().map(|c| if c == '\n' { c } else { ' ' }));
        rest = after;
    }
    bare
}

/// The length of the comment or literal `text` starts with, or 0.
fn blanked_length(text: &str) -> usize {
    if text.starts_with("//") {
        return text.find('\n').unwrap_or(text.len());
    }
    if text.starts_with("/*") {
        return block_comment_length(text);
    }
    match text.as_bytes()[0] {
        b'"' => string_length(text),
        b'r' => raw_string_length(text),
        b'\'' => character_length(text),
        _ => 0,
    }
}

/// Block comments nest.
fn block_comment_length(text: &str) -> usize {
    let mut depth = 0_usize;
    let mut at = 0;
    while at < text.len() {
        let rest = &text.as_bytes()[at..];
        if rest.starts_with(b"/*") {
            depth += 1;
            at += 2;
        } else if rest.starts_with(b"*/") {
            depth -= 1;
            at += 2;
            if depth == 0 {
                return at;
            }
        } else {
            at += 1;
        }
    }
    text.len()
}

fn string_length(text: &str) -> usize {
    let mut escaped = false;
    for (at, character) in text.char_indices().skip(1) {
        match character {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => return at + 1,
            _ => {}
        }
    }
    text.len()
}

/// A raw string ends at a quote followed by as many `#` as it began with.
fn raw_string_length(text: &str) -> usize {
    let after = &text[1..];
    let hashes = after.len() - after.trim_start_matches('#').len();
    let open = 1 + hashes + 1;
    if after.as_bytes().get(hashes) != Some(&b'"') {
        return 0;
    }
    let close = format!("\"{}", "#".repeat(hashes));
    text[open..]
        .find(&close)
        .map_or(text.len(), |at| open + at + close.len())
}

/// A quote that opens no character literal is a lifetime's.
fn character_length(text: &str) -> usize {
    let mut characters = text.char_indices().skip(1);
    let (first, second) = (characters.next(), characters.next());
    match (first, second) {
        (Some((_, '\\')), Some((at, escaped))) => {
            let from = at + escaped.len_utf8();
            text[from..].find('\'').map_or(0, |end| from + end + 1)
        }
        (Some(_), Some((at, '\''))) => at + 1,
        _ => 0,
    }
}
