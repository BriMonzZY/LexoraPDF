use reader_core::Bookmark;
use std::collections::BTreeMap;

/// Items keep stable preorder indices as branches open and close.
#[derive(Default)]
pub struct Outline {
    entries: Vec<Bookmark>,
    expanded: Vec<bool>,
    visible: Vec<usize>,
    sections: BTreeMap<usize, usize>,
    selected: Option<usize>,
}

impl Outline {
    pub fn new(entries: Vec<Bookmark>) -> Self {
        let mut sections = BTreeMap::new();
        for (id, entry) in entries.iter().enumerate() {
            if let Some(target) = entry.target {
                sections.entry(target.page).or_insert(id);
            }
        }
        let mut tree = Self {
            expanded: entries.iter().map(|b| b.depth == 0).collect(),
            entries,
            sections,
            ..Self::default()
        };
        tree.rebuild();
        tree
    }

    pub fn visible(&self) -> &[usize] {
        &self.visible
    }

    pub fn entry(&self, id: usize) -> &Bookmark {
        &self.entries[id]
    }

    pub fn branch(&self, id: usize) -> Option<bool> {
        let next = self.entries.get(id + 1)?;
        (next.depth > self.entries[id].depth).then_some(self.expanded[id])
    }

    pub fn toggle(&mut self, id: usize) {
        if let Some(open) = self.branch(id) {
            self.expanded[id] = !open;
            self.rebuild();
        }
    }

    fn rebuild(&mut self) {
        self.visible.clear();
        let mut depth = 0;
        for (id, item) in self.entries.iter().enumerate() {
            if item.depth <= depth {
                self.visible.push(id);
                depth = item.depth + usize::from(self.expanded[id]);
            }
        }
    }

    pub fn select(&mut self, id: usize) {
        self.selected = Some(id);
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Preserve the exact clicked section if multiple bookmarks share a page.
    pub fn follow(&mut self, page: usize) {
        if let Some(id) = self.selected
            && self.entries[id].target.is_some_and(|t| t.page == page)
        {
            return;
        }
        self.selected = self.sections.range(..=page).next_back().map(|(_, id)| *id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reader_core::Destination;

    #[test]
    fn branches_keep_their_children_and_same_page_selection() {
        let entry = |depth, page: Option<usize>| Bookmark {
            title: "同名".into(),
            depth,
            target: page.map(|page| Destination {
                page,
                left: None,
                top: None,
            }),
        };
        let mut tree = Outline::new(vec![
            entry(0, None),
            entry(1, Some(0)),
            entry(2, Some(0)),
            entry(1, Some(2)),
            entry(0, Some(5)),
        ]);
        assert_eq!(tree.visible(), [0, 1, 3, 4]);
        tree.toggle(1);
        tree.select(2);
        tree.toggle(0);
        assert_eq!(tree.visible(), [0, 4]);
        tree.toggle(0);
        assert_eq!(tree.visible(), [0, 1, 2, 3, 4]);
        assert_eq!(tree.branch(2), None);
        tree.follow(0);
        assert_eq!(tree.selected(), Some(2));
        tree.follow(4);
        assert_eq!(tree.selected(), Some(3));
    }
}
