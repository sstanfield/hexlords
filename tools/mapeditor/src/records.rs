//! `units.txt` and `cities.txt` as the editor edits them: a list of records,
//! each a head line (`unit <id>`, `city <row> <column>`) and its `key value`
//! lines (`docs/map-format.md`), with the comments and empty lines where
//! they stood, so that a map written by hand keeps them when the editor
//! saves it. What the records say is the game's reader's to judge
//! (`hexlords::state::scenario::parse`): the editor checks every change with
//! it, and keeps none it refuses.

/// A line of a record after its head: a `key value`, or a comment or an
/// empty line, kept as it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Field(String, String),
    Other(String),
}

/// A record: the comments and empty lines before it, its head's words after
/// the keyword, and its lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub before: Vec<String>,
    pub head: String,
    pub lines: Vec<Line>,
}

impl Record {
    pub fn new(head: &str) -> Record {
        Record { before: vec![String::new()], head: head.to_string(), lines: Vec::new() }
    }

    /// The first value of `key`, if it has one.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.lines.iter().find_map(|l| match l {
            Line::Field(k, v) if k == key => Some(v.as_str()),
            _ => None,
        })
    }

    /// Every value of `key`, in their order (`produce`, `garrison`, `enter`).
    pub fn all(&self, key: &str) -> Vec<&str> {
        self.lines
            .iter()
            .filter_map(|l| match l {
                Line::Field(k, v) if k == key => Some(v.as_str()),
                _ => None,
            })
            .collect()
    }

    /// `key` says `value` (in place of the first line of it, the others
    /// gone; at the end, after the record's other fields, if it had none);
    /// an empty `value` takes the key away.
    pub fn set(&mut self, key: &str, value: &str) {
        let value = value.trim();
        if value.is_empty() {
            self.remove(key);
            return;
        }
        match self.lines.iter().position(|l| matches!(l, Line::Field(k, _) if k == key)) {
            Some(i) => {
                self.lines[i] = Line::Field(key.to_string(), value.to_string());
                let mut seen = 0;
                self.lines.retain(|l| {
                    if matches!(l, Line::Field(k, _) if k == key) {
                        seen += 1;
                        seen == 1
                    } else {
                        true
                    }
                });
            }
            None => self.insert(key, value),
        }
    }

    /// `key` says each of `values`, a line each, where its first line was
    /// (or at the end): `produce`, `garrison`, `enter`, `bonus`.
    pub fn set_all(&mut self, key: &str, values: &[String]) {
        let at = self.lines.iter().position(|l| matches!(l, Line::Field(k, _) if k == key));
        self.remove(key);
        let new: Vec<Line> = values
            .iter()
            .map(|v| v.trim())
            .filter(|v| !v.is_empty())
            .map(|v| Line::Field(key.to_string(), v.to_string()))
            .collect();
        let at = at.unwrap_or_else(|| self.end_of_fields()).min(self.lines.len());
        self.lines.splice(at..at, new);
    }

    pub fn remove(&mut self, key: &str) {
        self.lines.retain(|l| !matches!(l, Line::Field(k, _) if k == key));
    }

    /// A new line after the record's last field (not after the comments that
    /// are there for the record after it).
    fn insert(&mut self, key: &str, value: &str) {
        let at = self.end_of_fields();
        self.lines.insert(at, Line::Field(key.to_string(), value.to_string()));
    }

    fn end_of_fields(&self) -> usize {
        self.lines.iter().rposition(|l| matches!(l, Line::Field(..))).map_or(0, |i| i + 1)
    }
}

/// A file of records: what comes before the first, the records, and the
/// keyword that starts each (`unit`, `city`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Records {
    pub keyword: &'static str,
    pub preamble: Vec<String>,
    pub records: Vec<Record>,
}

impl Records {
    pub fn empty(keyword: &'static str) -> Records {
        Records { keyword, preamble: Vec::new(), records: Vec::new() }
    }

    /// Read `text`. Comments and empty lines before a record go with it; the
    /// fields go with the record they follow (a line before any record that
    /// is not a comment is kept as it was: the reader says what is wrong).
    pub fn parse(keyword: &'static str, text: &str) -> Records {
        let mut out = Records::empty(keyword);
        let mut pending: Vec<String> = Vec::new();
        for raw in text.lines() {
            let line = raw.trim();
            let (key, value) = line.split_once(char::is_whitespace).map_or((line, ""), |(k, v)| (k, v.trim()));
            if line.is_empty() || line.starts_with('#') {
                pending.push(raw.trim_end().to_string());
            } else if key == keyword {
                let before = std::mem::take(&mut pending);
                if out.records.is_empty() && !before.is_empty() {
                    // (What stands at the top, up to an empty line, is the
                    // file's; the rest is the first record's.)
                    let split = before.iter().rposition(|l| l.trim().is_empty()).map_or(0, |i| i + 1);
                    out.preamble = before[..split].to_vec();
                    out.records.push(Record {
                        before: before[split..].to_vec(),
                        head: value.to_string(),
                        lines: Vec::new(),
                    });
                } else {
                    out.records.push(Record { before, head: value.to_string(), lines: Vec::new() });
                }
            } else if let Some(record) = out.records.last_mut() {
                record.lines.extend(pending.drain(..).map(Line::Other));
                record.lines.push(Line::Field(key.to_string(), value.to_string()));
            } else {
                pending.push(raw.trim_end().to_string());
            }
        }
        match out.records.last_mut() {
            Some(record) => record.lines.extend(pending.into_iter().map(Line::Other)),
            None => out.preamble = pending,
        }
        out
    }

    /// The file's text: what it was, with what was changed changed (the
    /// fields aligned as the maps of the game are: two spaces in, the value
    /// at column 11).
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for line in &self.preamble {
            out.push_str(line);
            out.push('\n');
        }
        for record in &self.records {
            for line in &record.before {
                out.push_str(line);
                out.push('\n');
            }
            out.push_str(&format!("{} {}\n", self.keyword, record.head));
            for line in &record.lines {
                match line {
                    Line::Field(k, v) => out.push_str(&format!("  {k:<8} {v}\n")),
                    Line::Other(text) => {
                        out.push_str(text);
                        out.push('\n');
                    }
                }
            }
        }
        out
    }

    /// Take record `i` away, and the comments that are its own. Those
    /// before the first record with no empty line between them and the top
    /// of the file may be the file's as well as the record's (`parse` cannot
    /// tell): they stay, at the top.
    pub fn remove(&mut self, i: usize) -> Record {
        let record = self.records.remove(i);
        if i == 0 && self.preamble.is_empty() && record.before.iter().any(|l| !l.trim().is_empty()) {
            self.preamble = record.before.clone();
        }
        record
    }

    /// The record whose head is `head`.
    pub fn find(&self, head: &str) -> Option<usize> {
        self.records.iter().position(|r| r.head == head)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNITS: &str = "\
# The kinds of unit.
# Two of them.

# Cheap.
unit militia
  name     Militia
  strength 2
  enter    grass 2
  enter    city 1
# The fast ones.
unit riders
  name   Riders
  moves  20
";

    #[test]
    fn a_file_is_read_and_written_as_it_was() {
        let r = Records::parse("unit", UNITS);
        assert_eq!(r.preamble, ["# The kinds of unit.", "# Two of them.", ""]);
        assert_eq!(r.records.len(), 2);
        assert_eq!(r.records[0].before, ["# Cheap."]);
        assert_eq!(r.records[0].head, "militia");
        assert_eq!(r.records[0].all("enter"), ["grass 2", "city 1"]);
        assert_eq!(r.records[1].get("moves"), Some("20"));
        // Written: the same, but for how the fields line up.
        let text = r.to_text();
        assert!(
            text.starts_with("# The kinds of unit.\n# Two of them.\n\n# Cheap.\nunit militia\n  name     Militia\n")
        );
        assert!(text.contains("# The fast ones.\nunit riders\n  name     Riders\n  moves    20\n"), "{text}");
        assert_eq!(Records::parse("unit", &text), r, "and read again, the same");
    }

    #[test]
    fn fields_are_set_added_and_taken_away() {
        let mut r = Records::parse("unit", UNITS);
        let militia = &mut r.records[0];
        militia.set("strength", "3");
        militia.set("price", "4");
        militia.set_all("enter", &["grass 2, city 1".to_string(), "road 1".to_string()]);
        militia.set("name", "");
        assert_eq!(militia.get("strength"), Some("3"));
        assert_eq!(militia.get("name"), None);
        assert_eq!(militia.all("enter"), ["grass 2, city 1", "road 1"]);
        let text = r.to_text();
        // The comment before riders is still before riders.
        assert!(text.contains("  price    4\n# The fast ones.\nunit riders"), "{text}");
        let mut r = Records::parse("unit", &text);
        r.records.push(Record::new("ships"));
        r.records[2].set("moves", "16");
        assert!(r.to_text().ends_with("\nunit ships\n  moves    16\n"));
        assert_eq!(r.find("riders"), Some(1));
    }

    /// The review, 2026-11-29: with no empty line between a file's comments
    /// and its first record, the comments went with the record when it was
    /// removed.
    #[test]
    fn removing_the_first_record_keeps_the_comments_at_the_top() {
        let text = "# The kinds of unit of this map.\n# Keep them few.\nunit militia\n  name     Militia\n\
                    \n# Fast.\nunit riders\n  moves    20\n";
        let mut r = Records::parse("unit", text);
        assert_eq!(r.remove(0).head, "militia");
        assert_eq!(
            r.to_text(),
            "# The kinds of unit of this map.\n# Keep them few.\n\n# Fast.\nunit riders\n  moves    20\n"
        );
        // With an empty line after them they are the file's: the first
        // record's own comments go with it, the file's stay.
        let mut r = Records::parse("unit", UNITS);
        r.remove(0);
        assert_eq!(
            r.to_text(),
            "# The kinds of unit.\n# Two of them.\n\n# The fast ones.\nunit riders\n  name     Riders\n  moves    20\n"
        );
        // Another record's comments go with it.
        let mut r = Records::parse("unit", UNITS);
        r.remove(1);
        assert!(!r.to_text().contains("fast"), "{}", r.to_text());
    }

    #[test]
    fn an_empty_file_has_no_records() {
        let r = Records::parse("city", "");
        assert!(r.records.is_empty() && r.preamble.is_empty());
        assert_eq!(r.to_text(), "");
        let r = Records::parse("city", "# nothing yet\n");
        assert_eq!(r.preamble, ["# nothing yet"]);
        assert_eq!(r.to_text(), "# nothing yet\n");
    }
}
