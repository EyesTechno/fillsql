/// An entry of the server of PostgreSQL, as it is in its plain log.
pub struct ServerEntry<'a> {
    pub process: &'a str,
    pub severity: &'a str,
    pub message: &'a str,
    pub detail: &'a str,
}

impl ServerEntry<'_> {
    pub fn lines(&self) -> Vec<String> {
        let entry = |mark: &str, text: &str| {
            let text = text.replace('\n', "\n\t");
            format!("00:00:00 [{}] {mark}:  {text}", self.process)
        };
        let mut text = entry(self.severity, self.message);
        if !self.detail.is_empty() {
            text = text + "\n" + &entry("DETAIL", self.detail);
        }
        text.split('\n').map(|line| format!("{line}\n")).collect()
    }
}
