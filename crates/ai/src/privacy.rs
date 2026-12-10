//! A cheap check for decks that look like they hold pupil data, before anything goes to a cloud
//! provider. It errs towards warning: a warning only asks the teacher to think again.

/// The text of a deck: every paragraph (titles, boxes, notes) and every table's cells.
#[derive(Clone, Debug, Default)]
pub struct DeckText {
    pub lines: Vec<String>,
    /// Each table as rows of cells.
    pub tables: Vec<Vec<Vec<String>>>,
}

/// Words that by themselves suggest records about pupils.
const RECORD_WORDS: &[&str] = &[
    "upn",
    "date of birth",
    "d.o.b",
    "pupil premium",
    "fsm",
    "ehcp",
    "class list",
    "seating plan",
    "target grade",
    "predicted grade",
    "working at grade",
    "attendance",
    "safeguarding",
];

/// Column headings that are marks or grades.
const MARK_HEADINGS: &[&str] = &["mark", "marks", "score", "grade", "result", "target", "%", "total", "level", "attainment"];
/// Column headings that are people.
const NAME_HEADINGS: &[&str] = &["name", "pupil", "student", "first name", "surname", "forename", "candidate"];

/// Words that start or fill slide headings and are not names.
const NOT_NAMES: &[&str] = &[
    "last",
    "next",
    "lesson",
    "week",
    "topic",
    "year",
    "practice",
    "questions",
    "question",
    "answers",
    "answer",
    "example",
    "worked",
    "starter",
    "exam",
    "slide",
    "title",
    "click",
    "get",
    "ready",
    "do",
    "now",
    "key",
    "words",
    "learning",
    "objective",
    "success",
    "criteria",
    "task",
    "the",
    "and",
    "of",
    "to",
    "in",
    "on",
    "a",
    "an",
    "plenary",
    "recap",
    "review",
    "skills",
    "check",
    "mini",
    "whiteboard",
    "your",
    "my",
    "we",
    "our",
    "find",
    "work",
    "out",
    "show",
    "explain",
    "solve",
    "calculate",
    "simplify",
    "expand",
    "factorise",
    "number",
    "numbers",
    "directed",
    "negative",
    "fractions",
    "decimals",
    "percentages",
    "ratio",
    "algebra",
    "geometry",
    "angles",
    "area",
    "perimeter",
    "volume",
    "probability",
    "statistics",
    "graphs",
    "equations",
    "sequences",
    "foundation",
    "higher",
    "paper",
    "calculator",
    "non",
    "section",
    "part",
    "total",
    "marks",
    "mark",
    "grade",
    "level",
    "support",
    "core",
    "stretch",
];

fn words_of(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '%' && c != '.').filter(|w| !w.is_empty()).map(String::from).collect()
}

fn has_phrase(text: &str, phrase: &str) -> bool {
    let words = words_of(text);
    let want = words_of(phrase);
    !want.is_empty() && words.windows(want.len()).any(|w| w == want.as_slice())
}

/// “Amira Khan”, “Tom O'Neill”: two or three capitalised words that aren't common slide words.
fn looks_like_name(s: &str) -> bool {
    let parts: Vec<&str> = s.split_whitespace().collect();
    if !(2..=3).contains(&parts.len()) {
        return false;
    }
    parts.iter().all(|p| {
        let mut chars = p.chars();
        let first_upper = chars.next().is_some_and(char::is_uppercase);
        let rest_ok = p.chars().count() >= 2 && p.chars().count() <= 15 && p.chars().all(|c| c.is_alphabetic() || c == '\'' || c == '-');
        let rest_lower = p.chars().skip(1).any(char::is_lowercase);
        first_upper && rest_ok && rest_lower && !NOT_NAMES.contains(&p.to_lowercase().as_str())
    })
}

/// Why the deck may hold pupil data, or `None`.
pub fn pupil_data_reason(deck: &DeckText) -> Option<String> {
    for line in deck.lines.iter().chain(deck.tables.iter().flatten().flatten()) {
        if let Some(w) = RECORD_WORDS.iter().find(|w| has_phrase(line, w)) {
            return Some(format!("it mentions “{w}”"));
        }
    }
    for table in &deck.tables {
        let Some(head) = table.first() else { continue };
        let head: Vec<String> = head.iter().map(|c| c.trim().to_lowercase()).collect();
        let names = head.iter().any(|c| NAME_HEADINGS.iter().any(|n| has_phrase(c, n)));
        let marks = head.iter().any(|c| MARK_HEADINGS.iter().any(|m| has_phrase(c, m) || c == m));
        if names && (marks || table.len() > 3) {
            return Some("it has a table of names with marks or grades".into());
        }
        let named_rows = table.iter().filter(|row| row.first().is_some_and(|c| looks_like_name(c.trim()))).count();
        if named_rows >= 4 {
            return Some("it has a table whose rows start with people's names".into());
        }
    }
    let mut names: Vec<&str> = deck.lines.iter().map(|l| l.trim()).filter(|l| looks_like_name(l)).collect();
    names.sort_unstable();
    names.dedup();
    if names.len() >= 6 {
        return Some("it has a list of what look like people's names".into());
    }
    None
}
