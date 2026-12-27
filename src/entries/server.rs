/// An entry of the server of PostgreSQL, as it is in its plain log.
pub struct ServerEntry<'a> {
    pub process: &'a str,
    pub severity: &'a str,
    pub message: &'a str,
    pub detail: &'a str,
    pub context: &'a str,
    /// The statement that failed.
    pub statement: &'a str,
}

impl ServerEntry<'_> {
    pub fn lines(&self) -> Vec<String> {
        let entry = |mark: &str, text: &str| {
            let text = text.replace('\n', "\n\t");
            format!("00:00:00 [{}] {mark}:  {text}", self.process)
        };
        let mut text = entry(self.severity, self.message);
        let others = [("DETAIL", self.detail), ("CONTEXT", self.context), ("STATEMENT", self.statement)];
        for (mark, other) in others.into_iter().filter(|(_, other)| !other.is_empty()) {
            text = text + "\n" + &entry(mark, other);
        }
        text.split('\n').map(|line| format!("{line}\n")).collect()
    }
}
