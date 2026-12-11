//! Deterministic A* on the tile grid: eight directions, no corner cutting, ties
//! broken by cost, then distance left, then tile order.
use super::types::{Rect, TilePos};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

const ORTHOGONAL: u32 = 10;
const DIAGONAL: u32 = 14;
const NONE: u32 = u32::MAX;

/// The eight neighbours, in the fixed order expansion visits them.
const STEPS: [(i16, i16); 8] = [
    (0, -1),
    (1, 0),
    (0, 1),
    (-1, 0),
    (1, -1),
    (1, 1),
    (-1, 1),
    (-1, -1),
];

/// Which tiles a unit can stand on.
pub struct Grid {
    pub width: i16,
    pub height: i16,
    pub blocked: Vec<bool>,
}

/// Where a path ends: on a tile of the block, or beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Goal {
    pub rect: Rect,
    pub beside: bool,
}

impl Goal {
    pub fn reached(self, t: TilePos) -> bool {
        if self.beside {
            self.rect.touches(t)
        } else {
            self.rect.contains(t)
        }
    }

    fn estimate(self, t: TilePos) -> u32 {
        let (dx, dy) = self.rect.gap(t);
        let slack = i32::from(self.beside);
        octile((dx - slack).max(0), (dy - slack).max(0))
    }
}

fn octile(dx: i32, dy: i32) -> u32 {
    let (lo, hi) = (dx.min(dy) as u32, dx.max(dy) as u32);
    DIAGONAL * lo + ORTHOGONAL * (hi - lo)
}

impl Grid {
    pub fn index(&self, t: TilePos) -> Option<usize> {
        let inside = t.x >= 0 && t.y >= 0 && t.x < self.width && t.y < self.height;
        inside.then(|| t.y as usize * self.width as usize + t.x as usize)
    }

    pub fn open(&self, t: TilePos) -> bool {
        self.index(t).is_some_and(|i| !self.blocked[i])
    }

    fn tile(&self, index: usize) -> TilePos {
        let w = self.width as usize;
        TilePos::new((index % w) as i16, (index / w) as i16)
    }

    /// The first tile to step to on a shortest path from `from` to `goal`, or
    /// `None` when `from` already reaches it or nothing does. Expands each tile at
    /// most once.
    pub fn first_step(&self, from: TilePos, goal: Goal) -> Option<TilePos> {
        let start = self.index(from)?;
        if goal.reached(from) {
            return None;
        }
        let cells = self.blocked.len();
        let mut cost = vec![NONE; cells];
        let mut parent = vec![NONE; cells];
        let mut closed = vec![false; cells];
        let mut open = BinaryHeap::new();
        cost[start] = 0;
        open.push(Reverse((goal.estimate(from), goal.estimate(from), start)));
        while let Some(Reverse((_, _, at))) = open.pop() {
            if std::mem::replace(&mut closed[at], true) {
                continue;
            }
            let tile = self.tile(at);
            if goal.reached(tile) {
                return Some(self.first_of(&parent, start, at));
            }
            for (dx, dy) in STEPS {
                let next = TilePos::new(tile.x + dx, tile.y + dy);
                let Some(n) = self.index(next).filter(|&n| !self.blocked[n] && !closed[n]) else {
                    continue;
                };
                let diagonal = dx != 0 && dy != 0;
                if diagonal
                    && !(self.open(TilePos::new(tile.x + dx, tile.y))
                        && self.open(TilePos::new(tile.x, tile.y + dy)))
                {
                    continue;
                }
                let step = if diagonal { DIAGONAL } else { ORTHOGONAL };
                let reach = cost[at] + step;
                if reach < cost[n] {
                    cost[n] = reach;
                    parent[n] = at as u32;
                    let left = goal.estimate(next);
                    open.push(Reverse((reach + left, left, n)));
                }
            }
        }
        None
    }

    fn first_of(&self, parent: &[u32], start: usize, mut at: usize) -> TilePos {
        while parent[at] as usize != start {
            at = parent[at] as usize;
        }
        self.tile(at)
    }

    /// The whole path, for tests and tools: each step from `from` until `goal`.
    pub fn path(&self, from: TilePos, goal: Goal) -> Vec<TilePos> {
        let mut steps = Vec::new();
        let mut at = from;
        while let Some(next) = self.first_step(at, goal) {
            steps.push(next);
            at = next;
            if steps.len() > self.blocked.len() {
                break;
            }
        }
        steps
    }
}
