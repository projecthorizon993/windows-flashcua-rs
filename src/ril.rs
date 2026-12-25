//! Idiomatic Rust port of FlashCUA's streaming Real-time Interaction Language (RIL).
//!
//! Adapted from `Pranjal2041/FlashCUA` (`live/ril.py`, Apache License 2.0).
//!
//! Examples:
//!   `«click!640,360»`
//!   `«click!300,200>type!"Hello\n">key!return»`
//!   `«click!(ctrl)500,300»`
//!   `«point!640,360>mark!100,100,400,300>arrow!100,100,400,300>clear!»`

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Event {
        name: String,
        args: Vec<String>,
        held: Vec<String>,
    },
    Text(String),
    Bad(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RilError {
    pub index: usize,
    pub message: String,
}

impl fmt::Display for RilError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "step {}: {}", self.index, self.message)
    }
}

impl std::error::Error for RilError {}

const MODIFIERS: &[&str] = &[
    "ctrl",
    "control",
    "control_l",
    "shift",
    "shift_l",
    "alt",
    "alt_l",
    "option",
    "cmd",
    "command",
    "super",
    "super_l",
    "win",
    "meta",
    "fn",
];

const SPECIAL_KEYS: &[&str] = &[
    "return",
    "enter",
    "kp_enter",
    "tab",
    "space",
    "backspace",
    "delete",
    "forwarddelete",
    "escape",
    "esc",
    "left",
    "right",
    "down",
    "up",
    "home",
    "end",
    "page_up",
    "pageup",
    "page_down",
    "pagedown",
    "insert",
];

#[must_use]
pub fn normalize_modifier(key: &str) -> Option<&'static str> {
    match key.to_ascii_lowercase().as_str() {
        "ctrl" | "control" | "control_l" => Some("ctrl"),
        "shift" | "shift_l" => Some("shift"),
        "alt" | "alt_l" | "option" => Some("alt"),
        "cmd" | "command" | "super" | "super_l" | "win" | "meta" => Some("cmd"),
        "fn" => Some("fn"),
        _ => None,
    }
}

#[must_use]
pub fn named_char(key: &str) -> Option<char> {
    let lower = key.to_ascii_lowercase();
    let mapped = match lower.as_str() {
        "minus" | "hyphen" => "-",
        "plus" => "+",
        "equal" | "equals" => "=",
        "underscore" => "_",
        "period" | "dot" => ".",
        "comma" => ",",
        "slash" => "/",
        "backslash" => "\\",
        "semicolon" => ";",
        "colon" => ":",
        "apostrophe" | "quote" => "'",
        "quotedbl" => "\"",
        "grave" | "backtick" => "`",
        "asciitilde" | "tilde" => "~",
        "bracketleft" => "[",
        "bracketright" => "]",
        "braceleft" => "{",
        "braceright" => "}",
        "parenleft" => "(",
        "parenright" => ")",
        "asterisk" => "*",
        "ampersand" => "&",
        "percent" => "%",
        "dollar" => "$",
        "numbersign" => "#",
        "at" => "@",
        "exclam" => "!",
        "question" => "?",
        "less" => "<",
        "greater" => ">",
        "bar" | "pipe" => "|",
        "asciicircum" => "^",
        _ => key,
    };
    let mut chars = mapped.chars();
    let first = chars.next()?;
    if chars.next().is_none() {
        Some(first)
    } else {
        None
    }
}

#[must_use]
pub fn is_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    if MODIFIERS.contains(&lower.as_str()) || SPECIAL_KEYS.contains(&lower.as_str()) {
        return true;
    }
    if let Some(rest) = lower.strip_prefix('f')
        && let Ok(n) = rest.parse::<u8>()
        && (1..=19).contains(&n)
    {
        return true;
    }
    named_char(key).is_some()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Outside,
    Name,
    Args,
    Quoted,
    Typed,
    After,
    Broken,
}

#[derive(Debug, Default)]
pub struct Reader {
    at: State,
    name: String,
    args: Vec<String>,
    word: String,
    keys: Vec<String>,
    in_keys: bool,
    escape: String,
    out: Vec<Step>,
    run: String,
}

impl Default for State {
    fn default() -> Self {
        Self::Outside
    }
}

impl Reader {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn feed(&mut self, input: &str) -> Vec<Step> {
        self.out.clear();
        for ch in input.chars() {
            self.take(ch);
        }
        if !self.run.is_empty() {
            self.out.push(Step::Text(std::mem::take(&mut self.run)));
        }
        std::mem::take(&mut self.out)
    }

    fn end_word(&mut self) {
        let w = self.word.trim_matches([' ', '\t']).to_owned();
        self.word.clear();
        if !w.is_empty() {
            if self.in_keys {
                self.keys.push(w);
            } else {
                self.args.push(w);
            }
        }
    }

    fn end_event(&mut self) {
        self.end_word();
        let name = self.name.trim().to_owned();
        if self.at != State::After && !name.is_empty() {
            self.out.push(Step::Event {
                name,
                args: std::mem::take(&mut self.args),
                held: std::mem::take(&mut self.keys),
            });
        } else {
            self.args.clear();
            self.keys.clear();
        }
        self.name.clear();
        self.in_keys = false;
    }

    fn in_string(&mut self, ch: char) -> (Option<char>, bool) {
        if self.escape.is_empty() {
            if ch == '\\' {
                self.escape.push('\\');
                return (None, false);
            }
            return if ch == '"' {
                (None, true)
            } else {
                (Some(ch), false)
            };
        }
        self.escape.push(ch);
        let len = self.escape.chars().count();
        if len == 2 {
            let out = match ch {
                'n' => Some('\n'),
                't' => Some('\t'),
                'r' => Some('\r'),
                'u' => return (None, false),
                _ => Some(ch),
            };
            self.escape.clear();
            return (out, false);
        }
        if len == 6 {
            let hex = &self.escape[2..];
            let decoded = u32::from_str_radix(hex, 16).ok().and_then(char::from_u32);
            self.escape.clear();
            return (decoded, false);
        }
        (None, false)
    }

    fn fail(&mut self, ch: char) {
        let mut raw = std::mem::take(&mut self.name);
        raw.push(ch);
        self.out.push(Step::Bad(raw));
        self.args.clear();
        self.keys.clear();
        self.word.clear();
        self.in_keys = false;
        self.at = if ch == '»' {
            State::Outside
        } else {
            State::Broken
        };
    }

    fn take(&mut self, ch: char) {
        match self.at {
            State::Outside => {
                if ch == '«' {
                    self.at = State::Name;
                }
            }
            State::Name => match ch {
                '!' => {
                    self.name = self.name.trim().to_owned();
                    self.at = State::Args;
                }
                '»' => {
                    let trimmed = self.name.trim();
                    if !trimmed.is_empty() {
                        self.out.push(Step::Bad(trimmed.to_owned()));
                    }
                    self.name.clear();
                    self.at = State::Outside;
                }
                c if c.is_alphabetic() || c == '_' || c.is_whitespace() => self.name.push(c),
                c => self.fail(c),
            },
            State::Args => match ch {
                '"' => {
                    if self.name == "type" {
                        self.at = State::Typed;
                    } else {
                        self.word.clear();
                        self.at = State::Quoted;
                    }
                }
                ',' => self.end_word(),
                '(' => {
                    self.end_word();
                    self.in_keys = true;
                }
                ')' => {
                    self.end_word();
                    self.in_keys = false;
                }
                '>' => {
                    self.end_event();
                    self.at = State::Name;
                }
                '»' => {
                    self.end_event();
                    self.at = State::Outside;
                }
                c => self.word.push(c),
            },
            State::Quoted => {
                let (decoded, done) = self.in_string(ch);
                if let Some(c) = decoded {
                    self.word.push(c);
                }
                if done {
                    let w = std::mem::take(&mut self.word);
                    if self.in_keys {
                        self.keys.push(w);
                    } else {
                        self.args.push(w);
                    }
                    self.at = State::Args;
                }
            }
            State::Typed => {
                let (decoded, done) = self.in_string(ch);
                if let Some(c) = decoded {
                    self.run.push(c);
                }
                if done {
                    if !self.run.is_empty() {
                        self.out.push(Step::Text(std::mem::take(&mut self.run)));
                    }
                    self.at = State::After;
                }
            }
            State::After => match ch {
                '>' => {
                    self.end_event();
                    self.at = State::Name;
                }
                '»' => {
                    self.end_event();
                    self.at = State::Outside;
                }
                c if !c.is_whitespace() => self.fail(c),
                _ => {}
            },
            State::Broken => {
                if ch == '»' {
                    self.at = State::Outside;
                }
            }
        }
    }
}

/// Parse a complete RIL string, auto-wrapping bare chains without `«...»`.
#[must_use]
pub fn parse_chain(input: &str) -> Vec<Step> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let wrapped = if !trimmed.contains('«') && !trimmed.contains('»') {
        format!("«{trimmed}»")
    } else {
        trimmed.to_owned()
    };
    Reader::new().feed(&wrapped)
}

fn parse_num(raw: &str) -> Option<f64> {
    let v = raw.parse::<f64>().ok()?;
    (v.is_finite() && v.abs() < 1e5).then_some(v)
}

fn check_numbers(name: &str, args: &[String], lo: usize, hi: usize, what: &str) -> Option<String> {
    if (lo..=hi).contains(&args.len()) && args.iter().all(|a| parse_num(a).is_some()) {
        return None;
    }
    let bad = args.iter().find(|a| parse_num(a).is_none());
    let detail = bad
        .map(|b| format!(": \"{b}\" is not a number"))
        .unwrap_or_default();
    Some(format!(
        "{name}!{} is not valid{detail}, {name} takes {what}",
        args.join(",")
    ))
}

/// Return `Some(reason)` when a step is invalid, or `None` when safe to execute.
#[must_use]
pub fn problem(step: &Step) -> Option<String> {
    match step {
        Step::Bad(raw) => Some(format!("{raw} is not a RIL event")),
        Step::Text(_) => None,
        Step::Event { name, args, held } => {
            if let Some(bad_held) = held.iter().find(|k| normalize_modifier(k).is_none()) {
                return Some(format!("{bad_held} is not a key that can be held"));
            }
            let check_keys = || {
                args.iter()
                    .find(|k| !is_key(k))
                    .map(|k| format!("there is no key {k}"))
            };
            match name.as_str() {
                "click" | "right" | "mousedown" | "mouseup" => {
                    if args.is_empty() {
                        None
                    } else {
                        check_numbers(name, args, 2, 2, "X,Y")
                    }
                }
                "middle" | "double" | "triple" | "move" | "point" => {
                    check_numbers(name, args, 2, 2, "X,Y")
                }
                "drag" | "mark" | "arrow" => check_numbers(name, args, 4, 4, "X1,Y1,X2,Y2"),
                "scroll" => {
                    if args.len() == 1 || args.len() == 3 {
                        check_numbers(name, args, 1, 3, "N or N,X,Y")
                    } else {
                        Some("scroll takes N or N,X,Y".into())
                    }
                }
                "key" | "keydown" => {
                    if args.is_empty() {
                        Some(format!("{name} needs the name of a key"))
                    } else {
                        check_keys()
                    }
                }
                "keyup" => check_keys(),
                "note" => {
                    if args.len() == 3
                        && parse_num(&args[0]).is_some()
                        && parse_num(&args[1]).is_some()
                    {
                        None
                    } else {
                        Some("note takes X,Y,\"text\"".into())
                    }
                }
                "pause" => {
                    if args.is_empty() {
                        None
                    } else {
                        check_numbers(name, args, 1, 1, "milliseconds")
                    }
                }
                "type" | "answer" | "noop" | "done" | "fail" | "clear" => None,
                other => Some(format!("there is no event {other}")),
            }
        }
    }
}

/// Validate an entire RIL chain before executing any input.
pub fn validate_chain(steps: &[Step]) -> Result<(), Vec<RilError>> {
    let errors: Vec<RilError> = steps
        .iter()
        .enumerate()
        .filter_map(|(index, step)| problem(step).map(|message| RilError { index, message }))
        .collect();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_chain_with_modifiers_after_bang() {
        let steps = parse_chain(
            "«click!640,360>type!\"Hello\\n\">key!ctrl,a>click!(shift)100,200>scroll!-5,640,360>pause!50»",
        );
        assert_eq!(steps.len(), 6);
        assert_eq!(validate_chain(&steps), Ok(()));
        assert_eq!(
            steps[3],
            Step::Event {
                name: "click".into(),
                args: vec!["100".into(), "200".into()],
                held: vec!["shift".into()],
            }
        );
    }

    #[test]
    fn rejects_invalid_and_unknown_events() {
        let bad = parse_chain("«click!abc,10»");
        assert!(validate_chain(&bad).is_err());

        let unknown = parse_chain("«teleport!1,2»");
        assert_eq!(
            problem(&unknown[0]).as_deref(),
            Some("there is no event teleport")
        );
    }

    #[test]
    fn auto_wraps_bare_chain() {
        let steps = parse_chain("click!10,20>type!\"hi\"");
        assert_eq!(steps.len(), 2);
        assert_eq!(validate_chain(&steps), Ok(()));
    }
}
