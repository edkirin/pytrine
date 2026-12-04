//! Incremental parsing of process output with ANSI SGR color codes into
//! styled lines.

use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnsiColor {
    /// One of the 16 basic colors: 0-7 normal, 8-15 bright.
    Basic(u8),
    Indexed(u8),
    Rgb(u8, u8, u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AnsiStyle {
    pub fg: Option<AnsiColor>,
    pub bg: Option<AnsiColor>,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: bool,
}

impl AnsiStyle {
    fn is_plain(&self) -> bool {
        *self == Self::default()
    }

    /// The `ESC [ ... m` sequence that sets exactly this style.
    fn sgr(&self) -> String {
        let mut params: Vec<String> = vec!["0".into()];
        for (on, code) in [
            (self.bold, 1),
            (self.dim, 2),
            (self.italic, 3),
            (self.underline, 4),
        ] {
            if on {
                params.push(code.to_string());
            }
        }
        for (color, base) in [(self.fg, 30u16), (self.bg, 40u16)] {
            match color {
                Some(AnsiColor::Basic(c)) if c < 8 => params.push((base + c as u16).to_string()),
                Some(AnsiColor::Basic(c)) => params.push((base + 60 + (c as u16 - 8)).to_string()),
                Some(AnsiColor::Indexed(n)) => params.push(format!("{};5;{n}", base + 8)),
                Some(AnsiColor::Rgb(r, g, b)) => params.push(format!("{};2;{r};{g};{b}", base + 8)),
                None => {}
            }
        }
        format!("\x1b[{}m", params.join(";"))
    }

    /// Applies the parameters of one `ESC [ ... m` sequence.
    fn apply_sgr(&mut self, params: &[u16]) {
        if params.is_empty() {
            *self = Self::default();
            return;
        }
        let mut i = 0;
        while i < params.len() {
            let p = params[i];
            match p {
                0 => *self = Self::default(),
                1 => self.bold = true,
                2 => self.dim = true,
                3 => self.italic = true,
                4 => self.underline = true,
                22 => {
                    self.bold = false;
                    self.dim = false;
                }
                23 => self.italic = false,
                24 => self.underline = false,
                30..=37 => self.fg = Some(AnsiColor::Basic((p - 30) as u8)),
                39 => self.fg = None,
                40..=47 => self.bg = Some(AnsiColor::Basic((p - 40) as u8)),
                49 => self.bg = None,
                90..=97 => self.fg = Some(AnsiColor::Basic((p - 90 + 8) as u8)),
                100..=107 => self.bg = Some(AnsiColor::Basic((p - 100 + 8) as u8)),
                38 | 48 => {
                    let color = match params.get(i + 1) {
                        Some(5) => {
                            let c = params.get(i + 2).map(|&n| AnsiColor::Indexed(n as u8));
                            i += 2;
                            c
                        }
                        Some(2) => {
                            let c = match (params.get(i + 2), params.get(i + 3), params.get(i + 4))
                            {
                                (Some(&r), Some(&g), Some(&b)) => {
                                    Some(AnsiColor::Rgb(r as u8, g as u8, b as u8))
                                }
                                _ => None,
                            };
                            i += 4;
                            c
                        }
                        _ => None,
                    };
                    if p == 38 {
                        self.fg = color;
                    } else {
                        self.bg = color;
                    }
                }
                _ => {}
            }
            i += 1;
        }
    }
}

/// A line of text with styled byte ranges.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StyledLine {
    pub text: String,
    pub spans: Vec<(Range<usize>, AnsiStyle)>,
}

impl StyledLine {
    fn push(&mut self, s: &str, style: AnsiStyle) {
        if s.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(s);
        if style.is_plain() {
            return;
        }
        match self.spans.last_mut() {
            Some((range, last)) if *last == style && range.end == start => {
                range.end = self.text.len()
            }
            _ => self.spans.push((start..self.text.len(), style)),
        }
    }
}

#[derive(Debug, PartialEq)]
enum EscState {
    Text,
    Esc,
    Csi(String),
    /// OSC and other strings: skipped until BEL or ST.
    Osc {
        saw_esc: bool,
    },
}

/// Accumulates process output into styled lines.
#[derive(Debug)]
pub struct OutputBuffer {
    lines: Vec<StyledLine>,
    style: AnsiStyle,
    state: EscState,
    utf8_carry: Vec<u8>,
    max_lines: usize,
    dropped_lines: usize,
}

impl Default for OutputBuffer {
    fn default() -> Self {
        Self::new(200_000)
    }
}

impl OutputBuffer {
    pub fn new(max_lines: usize) -> Self {
        Self {
            lines: vec![StyledLine::default()],
            style: AnsiStyle::default(),
            state: EscState::Text,
            utf8_carry: Vec::new(),
            max_lines: max_lines.max(1),
            dropped_lines: 0,
        }
    }

    pub fn from_text(text: &str) -> Self {
        let mut buffer = Self::default();
        buffer.push_str(text);
        buffer
    }

    /// All lines; the last one may be incomplete. A trailing empty line after
    /// a final newline is not included.
    pub fn lines(&self) -> &[StyledLine] {
        match self.lines.split_last() {
            Some((last, rest)) if last.text.is_empty() => rest,
            _ => &self.lines,
        }
    }

    pub fn dropped_lines(&self) -> usize {
        self.dropped_lines
    }

    pub fn is_empty(&self) -> bool {
        self.lines().is_empty()
    }

    /// The whole buffer as text with ANSI SGR codes, which [`Self::push_str`]
    /// parses back into the same lines and styles.
    pub fn to_ansi(&self) -> String {
        let mut out = String::new();
        for (i, line) in self.lines().iter().enumerate() {
            if i > 0 {
                out.push('\n');
            }
            let mut pos = 0;
            for (range, style) in &line.spans {
                out.push_str(&line.text[pos..range.start]);
                out.push_str(&style.sgr());
                out.push_str(&line.text[range.clone()]);
                out.push_str("\x1b[0m");
                pos = range.end;
            }
            out.push_str(&line.text[pos..]);
        }
        out
    }

    /// Plain text of the whole buffer.
    pub fn text(&self) -> String {
        let lines: Vec<&str> = self.lines().iter().map(|l| l.text.as_str()).collect();
        lines.join("\n")
    }

    /// Appends raw bytes, which may split UTF-8 sequences or escape codes.
    pub fn push_bytes(&mut self, bytes: &[u8]) {
        let mut data = std::mem::take(&mut self.utf8_carry);
        data.extend_from_slice(bytes);
        let mut rest: &[u8] = &data;
        loop {
            match std::str::from_utf8(rest) {
                Ok(s) => {
                    self.push_str(s);
                    break;
                }
                Err(err) => {
                    let (valid, after) = rest.split_at(err.valid_up_to());
                    // SAFETY-free: `valid` is valid UTF-8 by construction.
                    self.push_str(std::str::from_utf8(valid).unwrap_or_default());
                    match err.error_len() {
                        Some(len) => {
                            self.push_str("\u{FFFD}");
                            rest = &after[len..];
                        }
                        None => {
                            self.utf8_carry = after.to_vec();
                            break;
                        }
                    }
                }
            }
        }
    }

    pub fn push_str(&mut self, s: &str) {
        let mut text_start: Option<usize> = None;
        for (i, ch) in s.char_indices() {
            if self.state == EscState::Text {
                if ch == '\x1b' || ch == '\n' || ch == '\r' {
                    if let Some(start) = text_start.take() {
                        self.push_text(&s[start..i]);
                    }
                    match ch {
                        '\x1b' => self.state = EscState::Esc,
                        '\n' => self.new_line(),
                        _ => {}
                    }
                } else if text_start.is_none() {
                    text_start = Some(i);
                }
                continue;
            }
            self.state = match std::mem::replace(&mut self.state, EscState::Text) {
                EscState::Esc => match ch {
                    '[' => EscState::Csi(String::new()),
                    ']' | 'P' | '_' | '^' => EscState::Osc { saw_esc: false },
                    _ => EscState::Text,
                },
                EscState::Csi(mut params) => {
                    if ('\x40'..='\x7e').contains(&ch) {
                        if ch == 'm' {
                            let parsed: Vec<u16> = params
                                .split([';', ':'])
                                .map(|p| p.parse().unwrap_or(0))
                                .collect();
                            let parsed = if params.is_empty() {
                                Vec::new()
                            } else {
                                parsed
                            };
                            self.style.apply_sgr(&parsed);
                        }
                        EscState::Text
                    } else {
                        params.push(ch);
                        EscState::Csi(params)
                    }
                }
                EscState::Osc { saw_esc } => {
                    if ch == '\x07' || (saw_esc && ch == '\\') {
                        EscState::Text
                    } else {
                        EscState::Osc {
                            saw_esc: ch == '\x1b',
                        }
                    }
                }
                EscState::Text => unreachable!(),
            };
        }
        if let Some(start) = text_start {
            self.push_text(&s[start..]);
        }
    }

    fn push_text(&mut self, s: &str) {
        let style = self.style;
        if let Some(line) = self.lines.last_mut() {
            line.push(s, style);
        }
    }

    fn new_line(&mut self) {
        self.lines.push(StyledLine::default());
        if self.lines.len() > self.max_lines {
            let excess = self.lines.len() - self.max_lines;
            self.lines.drain(..excess);
            self.dropped_lines += excess;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ansi_round_trip() {
        let source = "plain \x1b[1;31mbold red\x1b[0m and \x1b[38;5;208;4mindexed\x1b[0m\n\
                      \x1b[48;2;1;2;3;3mrgb bg\x1b[0m \x1b[92mbright\x1b[0m end\n\
                      last ž line";
        let original = OutputBuffer::from_text(source);
        let restored = OutputBuffer::from_text(&original.to_ansi());
        assert_eq!(restored.lines(), original.lines());
        assert!(original.lines()[0].spans.len() >= 2);
    }

    #[test]
    fn parses_colors_across_chunks() {
        let mut b = OutputBuffer::default();
        b.push_bytes(b"ok \x1b[3");
        b.push_bytes(b"2mPASS\x1b[0m done\nnext");
        let lines = b.lines();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "ok PASS done");
        assert_eq!(lines[0].spans.len(), 1);
        let (range, style) = &lines[0].spans[0];
        assert_eq!(&lines[0].text[range.clone()], "PASS");
        assert_eq!(style.fg, Some(AnsiColor::Basic(2)));
        assert_eq!(lines[1].text, "next");
    }

    #[test]
    fn handles_split_utf8_and_crlf() {
        let mut b = OutputBuffer::default();
        let bytes = "čšž\r\n".as_bytes();
        b.push_bytes(&bytes[..1]);
        b.push_bytes(&bytes[1..]);
        assert_eq!(b.text(), "čšž");
    }

    #[test]
    fn bold_and_extended_colors() {
        let mut b = OutputBuffer::default();
        b.push_str("\x1b[1;38;5;208mX\x1b[38;2;1;2;3mY\x1b[mZ");
        let l = &b.lines()[0];
        assert_eq!(l.text, "XYZ");
        assert_eq!(l.spans[0].1.fg, Some(AnsiColor::Indexed(208)));
        assert!(l.spans[0].1.bold);
        assert_eq!(l.spans[1].1.fg, Some(AnsiColor::Rgb(1, 2, 3)));
        assert_eq!(l.spans.len(), 2);
    }

    #[test]
    fn caps_line_count() {
        let mut b = OutputBuffer::new(3);
        b.push_str("1\n2\n3\n4\n5");
        assert_eq!(b.text(), "3\n4\n5");
        assert_eq!(b.dropped_lines(), 2);
    }
}
