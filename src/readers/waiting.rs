use std::collections::VecDeque;

use crate::change::changes_data;
use crate::value::{Doubt, Statement};

/// How many lines a statement waits for the rest of it, which can come after a line of another thread.
const LINES_TO_WAIT: usize = 5;

/// Statements that change data and that nothing in the log says that are whole. `DELETE FROM t` is ready to run, but
/// two lines later there can be a `WHERE a = 1`. The statements after them wait too, to keep the order.
#[derive(Default)]
pub struct Waiting {
    statements: VecDeque<Waiter>,
}

struct Waiter {
    statement: Statement,
    lines_left: usize,
}

impl Waiting {
    pub fn count_line(&mut self) {
        for waiter in &mut self.statements {
            waiter.lines_left = waiter.lines_left.saturating_sub(1);
        }
    }

    pub fn add(&mut self, statement: Statement) {
        let can_go_on = !statement.is_end_known && changes_data(&statement.sql);
        let lines_left = if can_go_on { LINES_TO_WAIT } else { 0 };
        self.statements.push_back(Waiter { statement, lines_left });
    }

    pub fn doubt(&mut self, doubt: Doubt) {
        for waiter in self.statements.iter_mut().filter(|waiter| !waiter.statement.is_end_known) {
            waiter.statement.doubt.get_or_insert(doubt);
        }
    }

    pub fn take_ready(&mut self) -> Vec<Statement> {
        let is_waiting = |waiter: &Waiter| waiter.lines_left > 0;
        let ready = self.statements.iter().position(is_waiting).unwrap_or(self.statements.len());
        self.statements.drain(..ready).map(|waiter| waiter.statement).collect()
    }

    pub fn take_all(&mut self) -> Vec<Statement> {
        self.statements.drain(..).map(|waiter| waiter.statement).collect()
    }
}
