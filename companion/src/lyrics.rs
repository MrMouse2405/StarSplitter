use std::{io::Read, ops::Range};

#[derive(Default)]
pub struct Sheet {
    pub lines: Vec<Line>,
    offset: i64,
}

pub struct Line {
    pub start: i64,
    pub text: std::sync::Arc<str>,
    // Milliseconds from line start and UTF-8 byte offsets, including end markers.
    words: std::sync::Arc<[(i64, usize)]>,
}

impl Line {
    pub fn word(&self, ms: i64) -> Option<Range<usize>> {
        let end = self
            .words
            .partition_point(|&(time, _)| self.start + time <= ms);
        let start = self.words.get(end.checked_sub(1)?)?.1;
        let stop = self.words.get(end).map_or(self.text.len(), |w| w.1);
        (start < stop).then_some(start..stop)
    }
}

fn timestamp(s: &str) -> Option<i64> {
    let (m, s) = s.split_once(':')?;
    let (s, f) = s.split_once('.').unwrap_or((s, ""));
    let minutes = m.parse::<u32>().ok()?;
    let seconds = s.parse::<u32>().ok()?;
    if seconds >= 60 || !f.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let ms = f
        .bytes()
        .chain(std::iter::repeat(b'0'))
        .take(3)
        .fold(0i64, |n, b| n * 10 + i64::from(b - b'0'));
    Some((i64::from(minutes) * 60 + i64::from(seconds)) * 1000 + ms)
}

impl Sheet {
    pub fn load(path: &str) -> Result<Self, &'static str> {
        let mut text = String::new();
        std::fs::File::open(path)
            .and_then(|f| f.take(1_048_577).read_to_string(&mut text))
            .map_err(|_| "Could not read lyrics. Choose a UTF-8 LRC file.")?;
        if text.len() > 1_048_576 {
            return Err("Lyrics file exceeds 1 MB.");
        }
        let sheet = Self::parse(&text);
        if sheet.lines.iter().all(|line| line.text.is_empty()) {
            return Err("No timed lyrics found in this file.");
        }
        Ok(sheet)
    }

    fn parse(text: &str) -> Self {
        let mut sheet = Self::default();
        for raw in text.trim_start_matches('\u{feff}').lines() {
            let mut rest = raw.trim();
            let mut times = Vec::new();
            while let Some((tag, tail)) = rest.strip_prefix('[').and_then(|s| s.split_once(']')) {
                if let Some(time) = timestamp(tag) {
                    times.push(time);
                } else if let Some((key, value)) = tag.split_once(':')
                    && key.eq_ignore_ascii_case("offset")
                {
                    sheet.offset = value.trim().parse::<i32>().unwrap_or(0).into();
                } else {
                    break;
                }
                rest = tail.trim_start();
            }
            let Some(&base) = times.first() else { continue };
            let mut words = Vec::new();
            let mut line = String::new();
            while let Some((prefix, tail)) = rest.split_once('<') {
                line.push_str(prefix);
                if let Some((tag, after)) = tail.split_once('>')
                    && let Some(ms) = timestamp(tag)
                {
                    if words.last().is_none_or(|&(prev, _)| ms - base >= prev) {
                        words.push((ms - base, line.len()));
                    }
                    rest = after;
                } else {
                    line.push('<');
                    rest = tail;
                }
            }
            line.push_str(rest);
            let line: std::sync::Arc<str> = line.into();
            let words: std::sync::Arc<[_]> = words.into();
            for start in times {
                sheet.lines.push(Line {
                    start,
                    text: line.clone(),
                    words: words.clone(),
                });
            }
        }
        sheet.lines.sort_by_key(|line| line.start);
        sheet
    }

    pub fn position(&self, elapsed: i64) -> (Option<usize>, i64) {
        let ms = elapsed + self.offset;
        (
            self.lines.partition_point(|l| l.start <= ms).checked_sub(1),
            ms,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timing_and_seeking() {
        let sheet = Sheet::parse(
            "\u{feff}[ar:Artist]\n[00:03.1][01:00.001]Again\n[00:01.25]Start\n[00:02.50]\n[offset:+100]",
        );
        assert_eq!(sheet.position(1149).0, None);
        assert_eq!(sheet.position(59901).0, Some(3));
        assert_eq!(sheet.position(2400).0, Some(1));
        assert!(sheet.lines[1].text.is_empty());
        assert_eq!(sheet.position(1150).0, Some(0));
    }
    #[test]
    fn enhanced_repeated_unicode() {
        let sheet = Sheet::parse("[00:01.00][00:11.00]<00:01.00>雪 <00:01.50>falls<00:02.00>");
        let line = &sheet.lines[1];
        assert_eq!(&line.text[line.word(11499).unwrap()], "雪 ");
        assert_eq!(&line.text[line.word(11500).unwrap()], "falls");
        assert_eq!(line.word(12000), None);
    }
}
