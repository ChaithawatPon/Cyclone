//! CSV <-> JSON in plain Rust. CSV gives an array of objects (all values are strings).
//! JSON must be an array of flat objects. No parser crate on purpose.

pub fn csv_to_json(csv: &str) -> Result<String, String> {
    let rows = parse_csv(csv);
    let (head, body) = rows.split_first().ok_or("empty CSV")?;
    let mut out = String::from("[");
    for (i, row) in body.iter().enumerate() {
        out.push_str(if i == 0 { "\n  {" } else { ",\n  {" });
        for (j, key) in head.iter().enumerate() {
            if j > 0 {
                out.push_str(", ");
            }
            let value = row.get(j).map(String::as_str).unwrap_or("");
            out.push_str(&format!("{}: {}", json_string(key), json_string(value)));
        }
        out.push('}');
    }
    out.push_str(if body.is_empty() { "]\n" } else { "\n]\n" });
    Ok(out)
}

pub fn json_to_csv(json: &str) -> Result<String, String> {
    let mut p = Json { chars: json.chars().collect(), pos: 0 };
    let Val::Arr(items) = p.value()? else { return Err("JSON must be an array of objects".into()) };
    let mut headers: Vec<String> = Vec::new();
    let mut rows: Vec<Vec<(String, String)>> = Vec::new();
    for item in items {
        let Val::Obj(fields) = item else { return Err("JSON must be an array of objects".into()) };
        let mut row = Vec::new();
        for (k, v) in fields {
            let text = match v {
                Val::Str(s) | Val::Num(s) => s,
                Val::Bool(b) => b.to_string(),
                Val::Null => String::new(),
                _ => return Err("nested values are not supported".into()),
            };
            if !headers.contains(&k) {
                headers.push(k.clone());
            }
            row.push((k, text));
        }
        rows.push(row);
    }
    let mut out = csv_line(headers.iter().map(String::as_str));
    for row in rows {
        let cells = headers.iter().map(|h| row.iter().find(|(k, _)| k == h).map(|(_, v)| v.as_str()).unwrap_or(""));
        out.push_str(&csv_line(cells));
    }
    Ok(out)
}

fn csv_line<'a>(cells: impl Iterator<Item = &'a str>) -> String {
    let cells: Vec<String> = cells
        .map(|c| if c.contains([',', '"', '\n', '\r']) { format!("\"{}\"", c.replace('"', "\"\"")) } else { c.to_string() })
        .collect();
    cells.join(",") + "\n"
}

fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let (mut row, mut cell, mut quoted) = (Vec::new(), String::new(), false);
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match (c, quoted) {
            ('"', true) if chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            ('"', _) => quoted = !quoted,
            (',', false) => row.push(std::mem::take(&mut cell)),
            ('\r', false) => {}
            ('\n', false) => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            _ => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

fn json_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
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

enum Val {
    Str(String),
    Num(String),
    Bool(bool),
    Null,
    Arr(Vec<Val>),
    Obj(Vec<(String, Val)>),
}

struct Json {
    chars: Vec<char>,
    pos: usize,
}

impl Json {
    fn ws(&mut self) {
        while self.chars.get(self.pos).is_some_and(|c| c.is_whitespace()) {
            self.pos += 1;
        }
    }

    fn eat(&mut self, c: char) -> Result<(), String> {
        self.ws();
        if self.chars.get(self.pos) == Some(&c) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("invalid JSON: expected '{c}' at {}", self.pos))
        }
    }

    fn word(&mut self, w: &str, v: Val) -> Result<Val, String> {
        let end = self.pos + w.len();
        if self.chars.get(self.pos..end).map(|s| s.iter().collect::<String>()) == Some(w.to_string()) {
            self.pos = end;
            Ok(v)
        } else {
            Err(format!("invalid JSON at {}", self.pos))
        }
    }

    fn value(&mut self) -> Result<Val, String> {
        self.ws();
        match self.chars.get(self.pos).copied() {
            Some('[') => {
                self.pos += 1;
                let mut items = Vec::new();
                self.ws();
                if self.chars.get(self.pos) == Some(&']') {
                    self.pos += 1;
                    return Ok(Val::Arr(items));
                }
                loop {
                    items.push(self.value()?);
                    self.ws();
                    match self.chars.get(self.pos) {
                        Some(',') => self.pos += 1,
                        Some(']') => {
                            self.pos += 1;
                            return Ok(Val::Arr(items));
                        }
                        _ => return Err(format!("invalid JSON at {}", self.pos)),
                    }
                }
            }
            Some('{') => {
                self.pos += 1;
                let mut fields = Vec::new();
                self.ws();
                if self.chars.get(self.pos) == Some(&'}') {
                    self.pos += 1;
                    return Ok(Val::Obj(fields));
                }
                loop {
                    self.ws();
                    let key = self.string()?;
                    self.eat(':')?;
                    fields.push((key, self.value()?));
                    self.ws();
                    match self.chars.get(self.pos) {
                        Some(',') => self.pos += 1,
                        Some('}') => {
                            self.pos += 1;
                            return Ok(Val::Obj(fields));
                        }
                        _ => return Err(format!("invalid JSON at {}", self.pos)),
                    }
                }
            }
            Some('"') => Ok(Val::Str(self.string()?)),
            Some('t') => self.word("true", Val::Bool(true)),
            Some('f') => self.word("false", Val::Bool(false)),
            Some('n') => self.word("null", Val::Null),
            Some(c) if c == '-' || c.is_ascii_digit() => {
                let start = self.pos;
                while self.chars.get(self.pos).is_some_and(|c| c.is_ascii_digit() || "+-.eE".contains(*c)) {
                    self.pos += 1;
                }
                Ok(Val::Num(self.chars[start..self.pos].iter().collect()))
            }
            _ => Err(format!("invalid JSON at {}", self.pos)),
        }
    }

    fn string(&mut self) -> Result<String, String> {
        if self.chars.get(self.pos) != Some(&'"') {
            return Err(format!("invalid JSON: expected string at {}", self.pos));
        }
        self.pos += 1;
        let mut out = String::new();
        while let Some(&c) = self.chars.get(self.pos) {
            self.pos += 1;
            match c {
                '"' => return Ok(out),
                '\\' => {
                    let e = *self.chars.get(self.pos).ok_or("invalid JSON: bad escape")?;
                    self.pos += 1;
                    match e {
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        'b' | 'f' => {}
                        'u' => {
                            let hex: String = self.chars.get(self.pos..self.pos + 4).ok_or("invalid JSON: bad \\u")?.iter().collect();
                            self.pos += 4;
                            // shortcut: surrogate pairs become U+FFFD, upgrade if emoji in keys or values matter
                            out.push(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32).unwrap_or('\u{fffd}'));
                        }
                        other => out.push(other),
                    }
                }
                c => out.push(c),
            }
        }
        Err("invalid JSON: unterminated string".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_to_json_handles_quotes_and_commas() {
        let json = csv_to_json("name,note\nAnn,\"hi, \"\"there\"\"\"\nBob,\n").unwrap();
        assert_eq!(json, "[\n  {\"name\": \"Ann\", \"note\": \"hi, \\\"there\\\"\"},\n  {\"name\": \"Bob\", \"note\": \"\"}\n]\n");
    }

    #[test]
    fn json_to_csv_unions_keys_and_quotes() {
        let csv = json_to_csv(r#"[{"a": 1, "b": "x,y"}, {"a": true, "c": null}]"#).unwrap();
        assert_eq!(csv, "a,b,c\n1,\"x,y\",\ntrue,,\n");
    }

    #[test]
    fn round_trip_keeps_text() {
        let csv = "a,b\n1,two\n";
        assert_eq!(json_to_csv(&csv_to_json(csv).unwrap()).unwrap(), csv);
    }

    #[test]
    fn rejects_non_array_and_nested() {
        assert!(json_to_csv("{\"a\": 1}").is_err());
        assert!(json_to_csv("[{\"a\": [1]}]").is_err());
        assert!(json_to_csv("[{\"a\": ").is_err());
    }
}
