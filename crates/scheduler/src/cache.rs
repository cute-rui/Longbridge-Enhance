//! Small, in-memory caches. Lives and dies with the owning workspace.
use super::*;
use std::collections::VecDeque;

pub(super) struct Cache<K, V>(VecDeque<(K, V)>);
impl<K, V> Default for Cache<K, V> {
    fn default() -> Self {
        Self(VecDeque::new())
    }
}
impl<K: PartialEq, V: Clone> Cache<K, V> {
    pub(super) fn clear(&mut self) {
        self.0.clear();
    }
    pub(super) fn get(&mut self, key: &K) -> Option<V> {
        let index = self.0.iter().position(|(k, _)| k == key)?;
        let item = self.0.remove(index)?;
        self.0.push_front(item);
        Some(self.0.front()?.1.clone())
    }
    pub(super) fn insert(&mut self, key: K, value: V) {
        self.0.truncate(3);
        self.0.push_front((key, value));
    }
}

pub(super) type Views = Cache<(u32, i32, i32), String>;
pub(super) type Simulations = Cache<(i64, String), (String, Option<Value>)>;

impl State {
    pub(super) fn render(&mut self, from: i32, to: i32) -> Option<String> {
        let key = (self.revision, from, to);
        if let Some(hit) = self.views.get(&key) {
            return Some(hit);
        }
        let mut view = select(&self.account, from, to)?;
        let at = view["snapshot"]["at"].as_i64()?;
        if let Some(db) = &self.notes.db {
            match db.get::<Value>(self.profile.as_ref()?, "contracts", &at.to_string()) {
                Ok(Some(tape)) => view["tape"] = tape,
                _ => {
                    view["tape"] = Value::Null;
                    return Some(view.to_string());
                }
            }
        }
        let raw = view.to_string();
        if raw.len() <= 512 * 1024 {
            self.views.insert(key, raw.clone());
        }
        Some(raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ranges_and_close_revisions_do_not_alias() {
        let mut s = State {
            account: enhance_engine::demo::history(),
            ..Default::default()
        };
        for from in [0, 1, 2, 3, 4, 1, 4, 2, -1] {
            assert_eq!(
                s.render(from, -1),
                select(&s.account, from, -1).map(|v| v.to_string())
            );
        }
        assert_eq!(s.views.0.len(), 4);
        s.account.last_close = Some(s.account.snapshots[1].at);
        let old = s.render(-2, -1);
        s.account.last_close = Some(s.account.snapshots[2].at);
        s.revision += 1;
        assert_ne!(s.render(-2, -1), old);
        assert!(s.render(3, 1).is_none());
    }
}
