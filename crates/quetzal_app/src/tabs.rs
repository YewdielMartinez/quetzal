//! Order and selection of the open tabs.

#[derive(Debug)]
pub struct Tabs<T> {
    items: Vec<T>,
    active: usize,
}

impl<T> Default for Tabs<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            active: 0,
        }
    }
}

impl<T> Tabs<T> {
    pub fn items(&self) -> &[T] {
        &self.items
    }

    pub fn items_mut(&mut self) -> &mut [T] {
        &mut self.items
    }

    pub fn active_index(&self) -> Option<usize> {
        (!self.items.is_empty()).then_some(self.active)
    }

    pub fn active(&self) -> Option<&T> {
        self.items.get(self.active)
    }

    pub fn active_mut(&mut self) -> Option<&mut T> {
        self.items.get_mut(self.active)
    }

    /// Appends and selects.
    pub fn push(&mut self, item: T) {
        self.items.push(item);
        self.active = self.items.len() - 1;
    }

    pub fn activate(&mut self, index: usize) {
        if index < self.items.len() {
            self.active = index;
        }
    }

    /// Removes a tab. The selection stays on the same tab, or moves to the right neighbour
    /// (the left one at the end).
    pub fn close(&mut self, index: usize) -> Option<T> {
        if index >= self.items.len() {
            return None;
        }
        let item = self.items.remove(index);
        if index < self.active {
            self.active -= 1;
        }
        self.active = self.active.min(self.items.len().saturating_sub(1));
        Some(item)
    }

    pub fn cycle(&mut self, back: bool) {
        let len = self.items.len();
        if len > 0 {
            self.active = (self.active + if back { len - 1 } else { 1 }) % len;
        }
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.active = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs() -> Tabs<char> {
        let mut t = Tabs::default();
        "abc".chars().for_each(|c| t.push(c));
        t
    }

    #[test]
    fn closing_keeps_a_sensible_selection() {
        let mut t = tabs();
        assert_eq!(t.active(), Some(&'c'));
        t.close(2);
        assert_eq!(t.active(), Some(&'b'));
        let mut t = tabs();
        t.activate(1);
        t.close(0);
        assert_eq!(t.active(), Some(&'b'));
        t.close(0);
        assert_eq!(t.active(), Some(&'c'));
        t.close(0);
        assert_eq!(t.active_index(), None);
        assert_eq!(t.close(0), None);
    }

    #[test]
    fn cycling_wraps() {
        let mut t = tabs();
        t.cycle(false);
        assert_eq!(t.active(), Some(&'a'));
        t.cycle(true);
        assert_eq!(t.active(), Some(&'c'));
        t.clear();
        t.cycle(false);
        assert_eq!(t.active(), None);
    }
}
