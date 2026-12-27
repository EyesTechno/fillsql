use crate::sql::places_of;

/// One value that the log has for a statement.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    /// Written without quotes: a number or TRUE.
    Bare(String),
    Text(String),
    Bytes(Vec<u8>),
    /// Several values for one place: `IN (?)` in MySQL drivers, an array in PostgreSQL.
    List(Vec<Value>),
    /// `IN %s` with a tuple of Python, whose driver writes the parentheses.
    Tuple(Vec<Value>),
    /// The log says that there is a value, but not which one.
    Missing,
}

impl Value {
    /// For logs that do not tell a number from a text. `007` stays a text.
    pub fn guess(text: &str) -> Value {
        if is_number(text) {
            Value::Bare(text.to_string())
        } else {
            Value::Text(text.to_string())
        }
    }

    /// If the log does not show one of the values, it does not show the list.
    pub fn list(values: Vec<Value>) -> Value {
        if values.contains(&Value::Missing) {
            Value::Missing
        } else {
            Value::List(values)
        }
    }

    pub fn boolean(is_true: bool) -> Value {
        Value::Bare(if is_true { "TRUE" } else { "FALSE" }.to_string())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Values {
    /// For `?`, `%s` and `$1`.
    Ordered(Vec<Value>),
    /// For `:name`, `@name` and `%(name)s`.
    Named(Vec<(String, Value)>),
    /// The log has them in the statement already.
    InPlace,
}

/// Why what the log has could be only a part of the statement, or not be its values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Doubt {
    /// The log has other lines where the end of the statement could be.
    Interrupted,
    /// Two statements came before the values, and nothing says whose they are.
    Mixed,
    /// One of its lines is as long as the longest one that some loggers write.
    LongLine,
    /// One of its lines has no end, as the last one of a log can have.
    LogCut,
    /// The log says that it has only the start of some values.
    CutValues,
    /// A value ends in `...`, which is how the log writes the ones that it cuts.
    DottedValue,
    /// The log has the texts in the statement without quotes, and their ends are only a guess.
    Unquoted,
}

/// A statement as the log has it, and its values.
#[derive(Clone, Debug, PartialEq)]
pub struct Statement {
    pub sql: String,
    pub values: Values,
    pub doubt: Option<Doubt>,
    /// Something in the log, such as the values, comes after the whole statement.
    pub is_end_known: bool,
}

impl Statement {
    /// A statement with the values that the log has after it.
    pub fn new(sql: &str, values: Values) -> Statement {
        Statement { sql: sql.trim().to_string(), values, doubt: None, is_end_known: true }
    }

    pub fn without_values(sql: &str) -> Statement {
        Statement { is_end_known: false, ..Statement::new(sql, Values::Ordered(Vec::new())) }
    }

    /// A statement that the log has with its values in it.
    pub fn in_place(sql: &str) -> Statement {
        Statement { is_end_known: false, ..Statement::new(sql, Values::InPlace) }
    }

    /// Could the values that come after another statement be of this one, which has none?
    pub fn waits_for_values_before(&self, next: &str) -> bool {
        self.values == Values::Ordered(Vec::new()) && places_of(&self.sql) > 0 && self.sql != next.trim()
    }

    pub fn with_doubt(self, doubt: Option<Doubt>) -> Statement {
        Statement { doubt, ..self }
    }
}

/// Java prints an object that has no text of its own as its class and a number, `com.shop.Item@4233641c`, an array as
/// `[B@70d21742`, and a list as `[com.shop.Item@4233641c, com.shop.Item@3b39b1d1]`.
pub fn is_java_object(text: &str) -> bool {
    let is_object = |text: &str| {
        text.rsplit_once('@').is_some_and(|(class, number)| {
            let is_number = (1..=8).contains(&number.len()) && number.bytes().all(|byte| byte.is_ascii_hexdigit());
            is_number && (is_java_class(class) || is_java_array(class))
        })
    };
    let items = text.strip_prefix('[').and_then(|text| text.strip_suffix(']'));
    is_object(text) || items.is_some_and(|items| items.split(", ").all(is_object))
}

/// `com.shop.Order$Item`: an address of mail has no capital letter after a dot.
fn is_java_class(text: &str) -> bool {
    let is_name_letter = |letter: char| letter.is_alphanumeric() || "_$".contains(letter);
    let is_name = |name: &str| !name.is_empty() && name.chars().all(is_name_letter);
    let last = text.rsplit_once('.').map(|(_, name)| name);
    last.is_some_and(|name| name.starts_with(char::is_uppercase)) && text.split('.').all(is_name)
}

/// `[B`, `[[I` or `[Ljava.lang.String;`
fn is_java_array(text: &str) -> bool {
    let kind = text.trim_start_matches('[');
    let is_kind = kind.strip_prefix('L').and_then(|class| class.strip_suffix(';')).is_some_and(is_java_class);
    kind.len() < text.len() && (is_kind || (kind.len() == 1 && "BCDFIJSZ".contains(kind)))
}

/// A number that means the same without quotes: `12`, `-0.5`, `1.2E+10`, but not `007`, `1.` or `NaN`.
pub fn is_number(text: &str) -> bool {
    let unsigned = text.strip_prefix('-').unwrap_or(text);
    let (mantissa, exponent) = match unsigned.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, Some(exponent)),
        None => (unsigned, None),
    };
    let (whole, fraction) = match mantissa.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (mantissa, None),
    };
    let has_leading_zero = whole.len() > 1 && whole.starts_with('0');
    is_digits(whole)
        && !has_leading_zero
        && fraction.map_or(true, is_digits)
        && exponent.map_or(true, |digits| is_digits(digits.trim_start_matches(['+', '-'])))
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::{is_java_object, is_number};

    #[test]
    fn knows_the_objects_that_java_does_not_print() {
        for text in [
            "com.shop.Order$Item@4233641c",
            "[com.shop.Item@4233641c, com.shop.Item@3b39b1d]",
            "[B@70d21742",
            "[Ljava.lang.String;@1f",
        ] {
            assert!(is_java_object(text), "{text}");
        }
        for text in ["ann.lee@beef", "Ann@4233641c", "a@b.c", "[a@b.c]", "[]", "com.shop.Item", "@1f"] {
            assert!(!is_java_object(text), "{text}");
        }
    }

    #[test]
    fn only_plain_numbers_go_without_quotes() {
        for number in ["0", "12", "-0.5", "1.2E+10", "3e5"] {
            assert!(is_number(number), "{number}");
        }
        for text in ["", "007", "1.", ".5", "NaN", "1-2", "0x1F", "+34", "1e"] {
            assert!(!is_number(text), "{text}");
        }
    }
}
