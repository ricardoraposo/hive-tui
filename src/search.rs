const EXACT_WORD: u32 = 3;
const START_OF_WORD: u32 = 2;
const INSIDE_A_WORD: u32 = 1;
const INSIDE_A_WORD_FROM: usize = 4;

pub const SEAT: f64 = 12.0;
pub const TITLE: f64 = 12.0;
pub const WAS: f64 = 9.0;
pub const PROMPT: f64 = 4.0;
pub const CWD: f64 = 2.0;
pub const DEEP_ONLY: f64 = 1.0;

pub fn fold_char(c: char) -> char {
    let c = c.to_lowercase().next().unwrap_or(c);
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => 'a',
        'è' | 'é' | 'ê' | 'ë' | 'ē' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        'ý' | 'ÿ' => 'y',
        other => other,
    }
}

pub fn words_of(text: &str) -> Vec<String> {
    let folded: String = text.chars().map(fold_char).collect();
    folded.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Field {
    pub text: String,
    words: Vec<String>,
    line: String,
}

impl Field {
    pub fn of(text: &str) -> Field {
        let words = words_of(text);
        let line = words.join(" ");
        Field { text: text.to_string(), words, line }
    }

    fn sits(&self, word: &str) -> u32 {
        let mut best = 0;
        for one in &self.words {
            if one == word {
                return EXACT_WORD;
            }
            if one.starts_with(word) {
                best = START_OF_WORD;
            } else if best == 0 && word.chars().count() >= INSIDE_A_WORD_FROM && one.contains(word) {
                best = INSIDE_A_WORD;
            }
        }
        best
    }

    fn holds(&self, words: &[String]) -> bool {
        words.iter().all(|w| self.sits(w) > 0)
    }

    fn bonus(&self, count: usize, whole: &str, weight: f64) -> f64 {
        let n = count as f64;
        if self.line.is_empty() {
            0.0
        } else if self.line == whole {
            weight * n * 2.0
        } else if self.line.starts_with(&format!("{whole} ")) || self.line.contains(&format!(" {whole} ")) || self.line.ends_with(&format!(" {whole}")) {
            weight * n
        } else if self.line.contains(whole) {
            weight * n / 2.0
        } else {
            0.0
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fields {
    pub seat: Field,
    pub title: Field,
    pub was: Vec<Field>,
    pub prompt: Field,
    pub cwd: Field,
}

impl Fields {
    fn each(&self) -> impl Iterator<Item = (&Field, f64)> {
        [(&self.seat, SEAT), (&self.title, TITLE)]
            .into_iter()
            .chain(self.was.iter().map(|f| (f, WAS)))
            .chain([(&self.prompt, PROMPT), (&self.cwd, CWD)])
    }

    pub fn score(&self, words: &[String]) -> (f64, Option<String>) {
        if words.is_empty() {
            return (0.0, None);
        }
        let whole = words.join(" ");
        let mut score = 0.0;
        for word in words {
            let best = self.each().map(|(f, weight)| f.sits(word) as f64 * weight).fold(0.0, f64::max);
            if best == 0.0 {
                return (0.0, None);
            }
            score += best;
        }
        let bonus = self.each().map(|(f, weight)| f.bonus(words.len(), &whole, weight)).fold(0.0, f64::max);
        (score + bonus, self.formerly(words, &whole))
    }

    fn formerly(&self, words: &[String], whole: &str) -> Option<String> {
        if self.title.holds(words) || self.seat.holds(words) {
            return None;
        }
        let mut best: Option<&Field> = None;
        for f in self.was.iter().filter(|f| f.holds(words)) {
            if best.is_none_or(|b| f.bonus(words.len(), whole, WAS) > b.bonus(words.len(), whole, WAS)) {
                best = Some(f);
            }
        }
        best.map(|f| f.text.clone())
    }
}

pub fn marks(text: &str, asked: &str) -> Vec<(String, bool)> {
    let words = words_of(asked);
    let shown: Vec<char> = text.chars().collect();
    let plain: Vec<char> = shown.iter().map(|&c| fold_char(c)).collect();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for word in &words {
        let word: Vec<char> = word.chars().collect();
        if word.is_empty() || word.len() > plain.len() {
            continue;
        }
        let mut at = 0;
        while at + word.len() <= plain.len() {
            if plain[at..at + word.len()] == word[..] {
                let starts = at == 0 || !plain[at - 1].is_alphanumeric();
                if starts || word.len() >= INSIDE_A_WORD_FROM {
                    spans.push((at, at + word.len()));
                }
                at += word.len();
            } else {
                at += 1;
            }
        }
    }
    if spans.is_empty() {
        return vec![(text.to_string(), false)];
    }
    spans.sort();
    let mut parts = Vec::new();
    let mut cut = 0;
    for (from, to) in spans {
        if from < cut {
            continue;
        }
        if from > cut {
            parts.push((shown[cut..from].iter().collect(), false));
        }
        parts.push((shown[from..to].iter().collect(), true));
        cut = to;
    }
    if cut < shown.len() {
        parts.push((shown[cut..].iter().collect(), false));
    }
    parts
}

pub fn around(text: &str, asked: &str, before: usize) -> String {
    let parts = marks(text, asked);
    let mut at = 0;
    for (piece, on) in &parts {
        if *on {
            break;
        }
        at += piece.chars().count();
    }
    if at == text.chars().count() || at <= before {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let from = at - before;
    let start = (from..at).find(|&i| chars[i].is_whitespace()).map_or(from, |i| i + 1);
    format!("…{}", chars[start..].iter().collect::<String>())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(seat: &str, title: &str, was: &[&str], prompt: &str) -> Fields {
        Fields { seat: Field::of(seat), title: Field::of(title), was: was.iter().map(|w| Field::of(w)).collect(), prompt: Field::of(prompt), cwd: Field::of("/w/hub") }
    }

    #[test]
    fn ranks_like_the_app_and_ignores_accents() {
        let words = words_of("Acao");
        let title = fields("x", "Ação do backoffice", &[], "");
        let prompt = fields("x", "outra", &[], "uma ação aqui");
        assert!(title.score(&words).0 > prompt.score(&words).0);
        assert!(prompt.score(&words).0 > 0.0);
        assert_eq!(fields("x", "nada", &[], "").score(&words).0, 0.0);
        assert_eq!(fields("x", "nada", &[], "").score(&words_of("ad")).0, 0.0);
        assert!(fields("x", "backoffice", &[], "").score(&words_of("koff")).0 > 0.0);
    }

    #[test]
    fn says_the_old_title_that_matched() {
        let f = fields("seat", "New name", &["Fonte e escala", "other"], "");
        assert_eq!(f.score(&words_of("fonte")).1.as_deref(), Some("Fonte e escala"));
        assert_eq!(f.score(&words_of("new")).1, None);
    }

    #[test]
    fn marks_the_words_found() {
        assert_eq!(
            marks("Ação no backoffice", "acao office"),
            vec![("Ação".to_string(), true), (" no back".to_string(), false), ("office".to_string(), true)]
        );
        assert_eq!(marks("abc", ""), vec![("abc".to_string(), false)]);
        assert_eq!(around("one two three four five escolas-lote", "escolas", 6), "…five escolas-lote");
        assert_eq!(around("escolas aqui", "escolas", 6), "escolas aqui");
    }
}
