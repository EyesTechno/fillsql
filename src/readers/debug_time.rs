//! The time that the `debug` package of Node.js writes at the end of its lines, as Sequelize and Knex have them.

/// `debug` always writes one of these, so the `+1` of `SET visits = visits +1` is not a time.
const UNITS: &[&str] = &["ms", "s", "m", "h", "d"];

/// `select 1 +3ms`
pub fn without_debug_time(text: &str) -> &str {
    text.rsplit_once(" +").filter(|(_, time)| is_time(time)).map_or(text, |(text, _)| text)
}

fn is_time(word: &str) -> bool {
    let number_length = word.find(|letter: char| !letter.is_ascii_digit()).unwrap_or(word.len());
    let (number, unit) = word.split_at(number_length);
    // Markdown can have closed its quotes there.
    !number.is_empty() && UNITS.contains(&unit.trim_end_matches('`'))
}

#[cfg(test)]
mod tests {
    use super::without_debug_time;

    #[test]
    fn a_sum_is_not_a_time() {
        for text in ["select 1 +3ms", "select 1 +0s", "select 1 +12m", "select 1 +3ms`"] {
            assert_eq!(without_debug_time(text), "select 1");
        }
        for text in ["update t set a = a +1", "select a +b", "select '1 +3ms'"] {
            assert_eq!(without_debug_time(text), text);
        }
    }
}
