//! Just enough JSON for the fight server's line protocol: writing strings,
//! and reading one flat object of strings, numbers, booleans and nulls.
//! Hand-written so the engine keeps zero dependencies.

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Str(String),
    Num(f64),
    Bool(bool),
    Null,
}

/// A string as a JSON literal, quotes included.
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

struct Parser<'a> {
    chars: std::iter::Peekable<std::str::Chars<'a>>,
}

impl Parser<'_> {
    fn skip_ws(&mut self) {
        while matches!(self.chars.peek(), Some(c) if c.is_whitespace()) {
            self.chars.next();
        }
    }

    fn expect(&mut self, want: char) -> Result<(), String> {
        self.skip_ws();
        match self.chars.next() {
            Some(c) if c == want => Ok(()),
            other => Err(format!("expected '{}', found {:?}", want, other)),
        }
    }

    fn hex4(&mut self) -> Result<u32, String> {
        let mut v = 0;
        for _ in 0..4 {
            let d = self.chars.next().and_then(|c| c.to_digit(16)).ok_or("bad \\u escape")?;
            v = v * 16 + d;
        }
        Ok(v)
    }

    fn string(&mut self) -> Result<String, String> {
        self.expect('"')?;
        let mut out = String::new();
        loop {
            match self.chars.next().ok_or("unterminated string")? {
                '"' => return Ok(out),
                '\\' => match self.chars.next().ok_or("unterminated escape")? {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'b' => out.push('\u{8}'),
                    'f' => out.push('\u{c}'),
                    'u' => {
                        let mut code = self.hex4()?;
                        if (0xD800..0xDC00).contains(&code) {
                            // A surrogate pair: the low half must follow.
                            if self.chars.next() != Some('\\') || self.chars.next() != Some('u') {
                                return Err("lone surrogate".to_string());
                            }
                            let low = self.hex4()?;
                            if !(0xDC00..0xE000).contains(&low) {
                                return Err("bad surrogate pair".to_string());
                            }
                            code = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                        }
                        out.push(char::from_u32(code).ok_or("bad code point")?);
                    }
                    c => out.push(c),
                },
                c => out.push(c),
            }
        }
    }

    fn value(&mut self) -> Result<Value, String> {
        self.skip_ws();
        match self.chars.peek().copied() {
            Some('"') => Ok(Value::Str(self.string()?)),
            Some(c) if c == '-' || c.is_ascii_digit() => {
                let mut text = String::new();
                while let Some(&c) = self.chars.peek() {
                    if c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E') {
                        text.push(c);
                        self.chars.next();
                    } else {
                        break;
                    }
                }
                text.parse().map(Value::Num).map_err(|_| format!("bad number {:?}", text))
            }
            Some(_) => {
                let mut word = String::new();
                while let Some(&c) = self.chars.peek() {
                    if c.is_ascii_alphabetic() {
                        word.push(c);
                        self.chars.next();
                    } else {
                        break;
                    }
                }
                match word.as_str() {
                    "true" => Ok(Value::Bool(true)),
                    "false" => Ok(Value::Bool(false)),
                    "null" => Ok(Value::Null),
                    _ => Err(format!("unexpected {:?}", word)),
                }
            }
            None => Err("unexpected end of input".to_string()),
        }
    }
}

/// Parse `{"key": value, ...}` where every value is a string, number,
/// boolean or null. Nested objects and arrays are not supported.
pub fn parse_flat_object(s: &str) -> Result<Vec<(String, Value)>, String> {
    let mut p = Parser { chars: s.chars().peekable() };
    let mut out = Vec::new();
    p.expect('{')?;
    p.skip_ws();
    if p.chars.peek() == Some(&'}') {
        p.chars.next();
    } else {
        loop {
            p.skip_ws();
            let key = p.string()?;
            p.expect(':')?;
            out.push((key, p.value()?));
            p.skip_ws();
            match p.chars.next() {
                Some(',') => continue,
                Some('}') => break,
                other => return Err(format!("expected ',' or '}}', found {:?}", other)),
            }
        }
    }
    p.skip_ws();
    if p.chars.next().is_some() {
        return Err("trailing characters after object".to_string());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_decision_line() {
        let got = parse_flat_object(r#" {"action": "low_kick", "tokens": 12, "thinking": "he's \"open\"\n😀", "x": null, "ok": true} "#).unwrap();
        assert_eq!(
            got,
            vec![
                ("action".to_string(), Value::Str("low_kick".to_string())),
                ("tokens".to_string(), Value::Num(12.0)),
                ("thinking".to_string(), Value::Str("he's \"open\"\n😀".to_string())),
                ("x".to_string(), Value::Null),
                ("ok".to_string(), Value::Bool(true)),
            ]
        );
    }

    #[test]
    fn quoted_strings_read_back_unchanged() {
        let original = "line one\n\t\"quoted\" \\ back\u{1}slash é 😀";
        let line = format!("{{\"s\": {}}}", quote(original));
        assert_eq!(parse_flat_object(&line).unwrap(), vec![("s".to_string(), Value::Str(original.to_string()))]);
    }

    #[test]
    fn rejects_malformed_input() {
        for bad in ["", "{", "{\"a\" 1}", "{\"a\": [1]}", "{\"a\": 1} x", "{\"a\": \"unterminated}"] {
            assert!(parse_flat_object(bad).is_err(), "{:?}", bad);
        }
        assert_eq!(parse_flat_object("{}").unwrap(), vec![]);
    }
}
