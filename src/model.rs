//! A model's probabilities in fixed point (SPEC.md, "Probabilities"): every value is an
//! integer over ONE = 2^31, and every division rounds down.

use std::collections::HashMap;
use std::rc::Rc;

use crate::tables::Table;

pub const ONE: u64 = 1 << 31;

/// A model with its probability vectors cached per context.
#[derive(Debug)]
pub struct Model<'t> {
    table: &'t Table,
    p0: Rc<Vec<u64>>,
    p1: HashMap<u32, Rc<Vec<u64>>>,
    p2: HashMap<u32, Rc<Vec<u64>>>,
}

impl<'t> Model<'t> {
    pub fn new(table: &'t Table) -> Self {
        let v = u64::from(table.symbols);
        let n0: u64 = table.order0.iter().map(|e| e.1).sum();
        let t0 = table.order0.len() as u64;
        let mut counts = vec![0u64; table.symbols as usize];
        for &(x, c) in &table.order0 {
            counts[x as usize] = c;
        }
        let p0 = counts.iter().map(|&c| (c * v + t0) * ONE / (v * (n0 + t0))).collect();
        Model { table, p0: Rc::new(p0), p1: HashMap::new(), p2: HashMap::new() }
    }

    fn order1(&mut self, b: u32) -> Rc<Vec<u64>> {
        if let Some(v) = self.p1.get(&b) {
            return v.clone();
        }
        let v = match self.table.order1.get(&b) {
            None => self.p0.clone(),
            Some(entries) => {
                let n: u64 = entries.iter().map(|e| e.1).sum();
                let t = entries.len() as u64;
                let mut counts = vec![0u64; self.p0.len()];
                for &(x, c) in entries {
                    counts[x as usize] = c;
                }
                Rc::new(counts.iter().zip(self.p0.iter()).map(|(&c, &p)| (c * ONE + t * p) / (n + t)).collect())
            }
        };
        self.p1.insert(b, v.clone());
        v
    }

    /// The probability of every symbol after the context symbols `a`, `b`.
    pub fn probs(&mut self, a: u32, b: u32) -> Rc<Vec<u64>> {
        let key = a * self.table.width + b;
        if let Some(v) = self.p2.get(&key) {
            return v.clone();
        }
        let p1 = self.order1(b);
        let v = match self.table.order2.get(&key) {
            None => p1,
            Some((n, t, entries)) => {
                let q: Vec<(usize, u64)> =
                    entries.iter().map(|&(x, c)| (x as usize, (c * ONE + t * p1[x as usize]) / (n + t))).collect();
                let kept_q: u64 = q.iter().map(|e| e.1).sum();
                let kept_p1: u64 = q.iter().map(|e| p1[e.0]).sum();
                let (a, b) = (ONE.saturating_sub(kept_q), ONE.saturating_sub(kept_p1));
                let mut v: Vec<u64> = p1.iter().map(|&p| if b == 0 { 0 } else { p * a / b }).collect();
                for (x, p) in q {
                    v[x] = p;
                }
                Rc::new(v)
            }
        };
        self.p2.insert(key, v.clone());
        v
    }
}
