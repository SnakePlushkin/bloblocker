use std::io::{self, Write};

pub fn show(phrase: &str) -> io::Result<()> {
    let stdout = io::stdout();
    let columns = terminal_size::terminal_size_of(&stdout)
        .map(|(width, _)| usize::from(width.0))
        .unwrap_or(60);
    write_phrase(&mut stdout.lock(), phrase, columns)
}

fn write_phrase(out: &mut impl Write, phrase: &str, columns: usize) -> io::Result<()> {
    // English BIP39 words are ASCII and at most eight columns wide.
    let width = columns.clamp(12, 60);
    let title = if width >= 25 {
        "Your recovery phrase"
    } else {
        "Recovery"
    };
    writeln!(out, "\n┌─ {title}{}┐", "─".repeat(width - title.len() - 4))?;
    let content_width = width - 4;
    let mut words = phrase.split_whitespace().peekable();
    while let Some(word) = words.next() {
        write!(out, "│ {word}")?;
        let mut used = word.len();
        while let Some(next) = words.peek() {
            if used + 1 + next.len() > content_width {
                break;
            }
            used += 1 + next.len();
            write!(out, " {}", words.next().expect("peeked word"))?;
        }
        writeln!(out, "{} │", " ".repeat(content_width - used))?;
    }
    writeln!(out, "└{}┘", "─".repeat(width - 2))?;
    writeln!(
        out,
        "Write this down. It is the only way to recover your data.\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phrase_stays_in_order_inside_aligned_borders() {
        let master = blob_crypto::Secret::new([0x42; 32]);
        let phrase = blob_crypto::phrase(&master).unwrap();
        for columns in [12, 24, 25, 40, 60, 80, 120] {
            let mut output = Vec::new();
            write_phrase(&mut output, phrase.as_str(), columns).unwrap();
            let output = String::from_utf8(output).unwrap();
            let boxed = output.lines().filter(|line| {
                line.starts_with('┌') || line.starts_with('│') || line.starts_with('└')
            });
            let mut words = Vec::new();
            for line in boxed {
                assert_eq!(line.chars().count(), columns.min(60));
                if let Some(row) = line.strip_prefix("│ ") {
                    let row = row.strip_suffix(" │").unwrap();
                    words.extend(row.split_whitespace());
                }
            }
            assert_eq!(words.len(), 24);
            assert_eq!(words.join(" "), phrase.as_str());
            assert_eq!(output.matches("Write this down.").count(), 1);
        }
    }

    #[test]
    fn longest_words_fit_without_splitting() {
        let phrase = ["abstract"; 24].join(" ");
        for columns in [12, 24, 40, 60] {
            let mut output = Vec::new();
            write_phrase(&mut output, &phrase, columns).unwrap();
            let output = String::from_utf8(output).unwrap();
            assert_eq!(output.matches("abstract").count(), 24);
            for row in output.lines().filter(|line| line.starts_with('│')) {
                assert_eq!(row.chars().count(), columns);
            }
        }
    }
}
