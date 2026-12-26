//! Address-ordered AVL tree of immediately reusable extents. A subtree's
//! largest extent bounds the search for the lowest-address fit. Quarantined
//! blocks are absent until released and cannot prevent other merges.
use std::ops::Range;
type Link = Option<Box<Node>>;
struct Node {
    span: Range<usize>,
    height: u8,
    largest: usize,
    left: Link,
    right: Link,
}
fn height(n: &Link) -> u8 {
    n.as_ref().map_or(0, |n| n.height)
}
fn largest(n: &Link) -> usize {
    n.as_ref().map_or(0, |n| n.largest)
}
impl Node {
    fn new(span: Range<usize>) -> Box<Self> {
        Box::new(Self {
            largest: span.len(),
            span,
            height: 1,
            left: None,
            right: None,
        })
    }
    fn refresh(&mut self) {
        self.height = 1 + height(&self.left).max(height(&self.right));
        self.largest = self
            .span
            .len()
            .max(largest(&self.left))
            .max(largest(&self.right));
    }
    fn rotate_left(mut self: Box<Self>) -> Box<Self> {
        let mut top = self.right.take().unwrap();
        self.right = top.left.take();
        self.refresh();
        top.left = Some(self);
        top.refresh();
        top
    }
    fn rotate_right(mut self: Box<Self>) -> Box<Self> {
        let mut top = self.left.take().unwrap();
        self.left = top.right.take();
        self.refresh();
        top.right = Some(self);
        top.refresh();
        top
    }
    fn balance(mut self: Box<Self>) -> Box<Self> {
        self.refresh();
        if height(&self.left) > height(&self.right) + 1 {
            let child = self.left.as_ref().unwrap();
            if height(&child.right) > height(&child.left) {
                self.left = self.left.take().map(Self::rotate_left)
            }
            self.rotate_right()
        } else if height(&self.right) > height(&self.left) + 1 {
            let child = self.right.as_ref().unwrap();
            if height(&child.left) > height(&child.right) {
                self.right = self.right.take().map(Self::rotate_right)
            }
            self.rotate_left()
        } else {
            self
        }
    }
    fn insert(root: &mut Link, node: Box<Self>) {
        let Some(mut n) = root.take() else {
            *root = Some(node);
            return;
        };
        if node.span.start < n.span.start {
            Self::insert(&mut n.left, node)
        } else {
            Self::insert(&mut n.right, node)
        }
        *root = Some(n.balance())
    }
    fn take_min(root: &mut Link) -> Box<Self> {
        let mut n = root.take().unwrap();
        if n.left.is_none() {
            *root = n.right.take();
            return n;
        }
        let min = Self::take_min(&mut n.left);
        *root = Some(n.balance());
        min
    }
    fn remove(root: &mut Link, key: usize) -> Box<Self> {
        let mut n = root.take().unwrap();
        if n.span.start == key {
            *root = if n.right.is_some() {
                let mut top = Self::take_min(&mut n.right);
                top.left = n.left.take();
                top.right = n.right.take();
                Some(top.balance())
            } else {
                n.left.take()
            };
            return n;
        }
        let child = if key < n.span.start {
            &mut n.left
        } else {
            &mut n.right
        };
        let old = Self::remove(child, key);
        *root = Some(n.balance());
        old
    }
    fn find(
        root: &Link,
        size: usize,
        base: u64,
        alignment: u64,
        visits: &mut usize,
    ) -> Option<(usize, usize)> {
        let n = root.as_ref()?;
        *visits += 1;
        if n.largest < size {
            return None;
        }
        if largest(&n.left) >= size {
            if let Some(fit) = Self::find(&n.left, size, base, alignment, visits) {
                return Some(fit);
            }
        }
        let padding = (base + n.span.start as u64).wrapping_neg() & (alignment - 1);
        if n.span.len().saturating_sub(padding as usize) >= size {
            return Some((n.span.start, n.span.start + padding as usize));
        }
        Self::find(&n.right, size, base, alignment, visits)
    }
    fn verify(root: &Link, out: &mut Vec<Range<usize>>) -> bool {
        let Some(n) = root else { return true };
        if !Self::verify(&n.left, out)
            || n.span.is_empty()
            || out.last().is_some_and(|s| s.end >= n.span.start)
        {
            return false;
        }
        out.push(n.span.clone());
        height(&n.left).abs_diff(height(&n.right)) <= 1
            && n.height == 1 + height(&n.left).max(height(&n.right))
            && n.largest == n.span.len().max(largest(&n.left)).max(largest(&n.right))
            && Self::verify(&n.right, out)
    }
}
#[derive(Default)]
pub struct Free {
    root: Link,
    pub count: usize,
    pub visits: usize,
}
impl Free {
    pub fn largest(&self) -> usize {
        largest(&self.root)
    }
    pub fn spans(&self) -> Option<Vec<Range<usize>>> {
        let mut out = Vec::new();
        (Node::verify(&self.root, &mut out) && out.len() == self.count).then_some(out)
    }
    pub fn fit(&mut self, size: usize, base: u64, alignment: u64) -> Option<(usize, usize)> {
        self.visits = 0;
        Node::find(&self.root, size, base, alignment, &mut self.visits)
    }
    pub fn containing(&self, span: Range<usize>) -> Option<usize> {
        let mut node = self.root.as_ref();
        while let Some(n) = node {
            if n.span.start > span.start {
                node = n.left.as_ref()
            } else if span.start >= n.span.end {
                node = n.right.as_ref()
            } else {
                return (span.end <= n.span.end).then_some(n.span.start);
            }
        }
        None
    }
    fn insert(&mut self, node: Box<Node>) {
        Node::insert(&mut self.root, node);
        self.count += 1
    }
    fn remove(&mut self, start: usize) -> Box<Node> {
        self.count -= 1;
        Node::remove(&mut self.root, start)
    }
    pub fn carve(&mut self, start: usize, span: Range<usize>) {
        let mut node = self.remove(start);
        let end = node.span.end;
        if start < span.start {
            node.span.end = span.start;
            node.refresh();
            self.insert(node);
            if span.end < end {
                self.insert(Node::new(span.end..end))
            }
        } else if span.end < end {
            node.span.start = span.end;
            node.refresh();
            self.insert(node);
        }
    }
    pub fn recycle(&mut self, mut span: Range<usize>) {
        let (mut left, mut right) = (None, None);
        let mut current = self.root.as_ref();
        while let Some(n) = current {
            if n.span.start < span.start {
                if n.span.end == span.start {
                    left = Some(n.span.start)
                }
                current = n.right.as_ref()
            } else {
                if n.span.start == span.end {
                    right = Some(n.span.start)
                }
                current = n.left.as_ref()
            }
        }
        let mut spare = None;
        if let Some(k) = left {
            span.start = k;
            spare = Some(self.remove(k))
        }
        if let Some(k) = right {
            let n = self.remove(k);
            span.end = n.span.end;
            spare = Some(n)
        }
        if let Some(mut n) = spare {
            n.span = span;
            n.refresh();
            self.insert(n)
        } else {
            self.insert(Node::new(span))
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arbitrary_free_order_merges_even_with_delayed_neighbors() {
        let mut f = Free::default();
        f.recycle(0..65536);
        let mut pending = Vec::new();
        for _ in 0..4096 {
            let (k, x) = f.fit(16, 0, 16).unwrap();
            f.carve(k, x..x + 16);
            pending.push(x);
        }
        for i in (0..4096).step_by(2) {
            let x = pending[i];
            f.recycle(x..x + 16)
        }
        assert_eq!(f.fit(32, 0, 16), None);
        assert!(f.visits <= 64);
        assert_eq!(f.spans().unwrap().len(), 2048);
        for i in (1..4096).step_by(2) {
            let x = pending[i];
            f.recycle(x..x + 16)
        }
        assert_eq!(
            f.spans().unwrap(),
            std::iter::once(0..65536).collect::<Vec<_>>()
        );
        assert_eq!(f.containing(16..512), Some(0));
        assert_eq!(f.fit(64, 16, 256), Some((0, 240)));
    }
}
