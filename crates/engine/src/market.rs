use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Bar {
    pub day: NaiveDate,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: Option<f64>,
}

impl Bar {
    pub fn valid(&self) -> bool {
        [self.open, self.high, self.low, self.close]
            .into_iter()
            .all(|v| v.is_finite() && v > 0.)
            && self.high >= self.open.max(self.close)
            && self.low <= self.open.min(self.close)
            && self.volume.is_none_or(|v| v.is_finite() && v >= 0.)
    }
}

pub type Series = BTreeMap<String, Vec<Bar>>;
pub fn align(asset: &[Bar], benchmark: &[Bar]) -> Vec<(NaiveDate, Option<f64>, Option<f64>)> {
    let close: BTreeMap<_, _> = asset.iter().map(|v| (v.day, v.close)).collect();
    if benchmark.is_empty() {
        return asset.iter().map(|v| (v.day, Some(v.close), None)).collect();
    }
    benchmark
        .iter()
        .map(|v| (v.day, close.get(&v.day).copied(), Some(v.close)))
        .collect()
}

pub fn merge(old: &[Bar], today: &[Bar]) -> Option<Vec<Bar>> {
    if today.iter().any(|v| !v.valid()) || today.windows(2).any(|p| p[0].day >= p[1].day) {
        return None;
    }
    let mut map = BTreeMap::new();
    for &b in old.iter().chain(today) {
        map.insert(b.day, b);
    }
    Some(map.into_values().collect())
}
