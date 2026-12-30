#[derive(Debug)]
pub struct History<T> {
    past: Vec<T>,
    future: Vec<T>,
}

impl<T> Default for History<T> {
    fn default() -> Self {
        Self {
            past: Vec::new(),
            future: Vec::new(),
        }
    }
}

impl<T: PartialEq> History<T> {
    pub fn record(&mut self, before: T, after: &T) {
        if before != *after {
            self.past.push(before);
            self.future.clear();
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn undo(&mut self, current: &mut T) {
        if let Some(previous) = self.past.pop() {
            self.future.push(std::mem::replace(current, previous));
        }
    }

    pub fn redo(&mut self, current: &mut T) {
        if let Some(next) = self.future.pop() {
            self.past.push(std::mem::replace(current, next));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_and_redo_walk_through_the_recorded_states() {
        let mut history = History::default();
        let mut value = 2;
        history.record(1, &value);
        value = 3;
        history.record(2, &value);

        history.undo(&mut value);
        assert_eq!(value, 2);
        history.undo(&mut value);
        history.undo(&mut value);
        assert_eq!(value, 1);
        history.redo(&mut value);
        assert_eq!(value, 2);

        history.record(value, &9);
        assert!(!history.can_redo(), "uma mudança nova descarta o refazer");
    }

    #[test]
    fn unchanged_states_are_not_recorded() {
        let mut history = History::default();
        history.record(1, &1);
        assert!(!history.can_undo());
    }
}
