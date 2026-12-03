//! Command line templates, e.g. the external editor command.

/// Splits a command line into words, shell style: whitespace separates,
/// `'…'` quotes literally, `"…"` quotes with `\"` and `\\` escapes, and a
/// backslash outside quotes escapes the next character (not on Windows,
/// where it is a path separator).
pub fn split_words(line: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut word));
                    in_word = false;
                }
            }
            '\'' => {
                in_word = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => word.push(c),
                        None => return Err("unterminated ' quote".into()),
                    }
                }
            }
            '"' => {
                in_word = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') if matches!(chars.peek(), Some('"' | '\\')) => {
                            word.push(chars.next().unwrap());
                        }
                        Some(c) => word.push(c),
                        None => return Err("unterminated \" quote".into()),
                    }
                }
            }
            '\\' if !cfg!(windows) => {
                in_word = true;
                if let Some(next) = chars.next() {
                    word.push(next);
                }
            }
            c => {
                in_word = true;
                word.push(c);
            }
        }
    }
    if in_word {
        words.push(word);
    }
    Ok(words)
}

/// Builds the program and arguments of `template` for a file location.
/// Placeholders `{file}`, `{line}` (1-based) and `{column}` (1-based) are
/// replaced inside each word, so paths with spaces stay one argument. With
/// no `{file}` in the template the file is appended.
pub fn expand_template(
    template: &str,
    file: &str,
    line: usize,
    column: usize,
) -> Result<(String, Vec<String>), String> {
    let mut words = split_words(template)?;
    if words.is_empty() {
        return Err("the command is empty".into());
    }
    let has_file = words.iter().any(|w| w.contains("{file}"));
    for word in &mut words {
        *word = word
            .replace("{file}", file)
            .replace("{line}", &line.to_string())
            .replace("{column}", &column.to_string());
    }
    if !has_file {
        words.push(file.to_string());
    }
    let program = words.remove(0);
    Ok((program, words))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_quotes_and_escapes() {
        assert_eq!(
            split_words(r#"code  -g 'a b' "c \"d\"" e\ f"#).unwrap(),
            ["code", "-g", "a b", "c \"d\"", "e f"]
        );
        assert_eq!(split_words("''").unwrap(), [""]);
        assert!(split_words("'x").is_err());
    }

    #[test]
    fn expands_placeholders_inside_words() {
        let (prog, args) =
            expand_template("code -g {file}:{line}:{column}", "/a b/x.py", 12, 1).unwrap();
        assert_eq!(prog, "code");
        assert_eq!(args, ["-g", "/a b/x.py:12:1"]);
        let (prog, args) = expand_template("subl", "/x.py", 1, 1).unwrap();
        assert_eq!((prog.as_str(), args), ("subl", vec!["/x.py".to_string()]));
        assert!(expand_template("  ", "/x.py", 1, 1).is_err());
    }
}
