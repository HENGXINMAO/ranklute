use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const GRID: usize = 10000;
const MICRO: i64 = 1_000_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Batch {
    pub cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub name: String,
    pub target: String,
    pub k: usize,
    #[serde(default = "default_min")]
    pub minimum: f64,
    pub response: Response,
}
fn default_min() -> f64 {
    0.2
}

// Ignore every field that is not needed, including document text.
#[derive(Deserialize)]
pub struct Response {
    pub code: i64,
    pub data: Data,
}
#[derive(Deserialize)]
pub struct Data {
    pub chunks: Vec<Chunk>,
}
#[derive(Deserialize)]
pub struct Chunk {
    pub id: String,
    pub term_similarity: f64,
    pub vector_similarity: f64,
}

#[derive(Clone, Copy)]
struct Line<'a> {
    id: &'a str,
    term: i64,
    vector: i64,
}
impl Line<'_> {
    fn score(self, w: usize) -> i64 {
        self.term * w as i64 + self.vector * (GRID - w) as i64
    }
    fn beats(self, other: Self, w: usize) -> bool {
        self.score(w) > other.score(w) || (self.score(w) == other.score(w) && self.id < other.id)
    }
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Hit,
    Outside,
    Below,
    Missing,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
pub struct Band {
    pub lo: usize,
    pub hi: usize,
    pub rank: Option<usize>,
    pub state: State,
}

#[derive(Serialize)]
pub struct Lane {
    pub name: String,
    pub target: String,
    pub k: usize,
    pub count: usize,
    pub minimum_micros: i64,
    pub term_micros: Option<i64>,
    pub vector_micros: Option<i64>,
    pub bands: Vec<Band>,
    pub top_at_probe: Vec<String>,
}
#[derive(Serialize, Debug, PartialEq, Eq)]
pub struct Range {
    pub lo: usize,
    pub hi: usize,
}
#[derive(Serialize)]
pub struct Report {
    pub grid: usize,
    pub best_hits: usize,
    pub best_ranges: Vec<Range>,
    pub suggested: Option<usize>,
    pub probe: usize,
    pub probe_hits: usize,
    pub cases: Vec<Lane>,
}

fn quantize(x: f64, bottom: f64) -> Result<i64, String> {
    if !x.is_finite() || x < bottom || x > 1.0 {
        return Err(format!("score outside [{bottom}, 1]"));
    }
    Ok((x * MICRO as f64).round() as i64)
}
fn valid(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 160 && !s.chars().any(char::is_control)
}

// Two linear scores can exchange order at most once. ID order assigns an
// exact tie to one side. Search the first index with the opposite result.
fn add_rival(rival: Line<'_>, target: Line<'_>, diff: &mut [i32]) {
    let starts = rival.beats(target, 0);
    diff[0] += i32::from(starts);
    if starts == rival.beats(target, GRID) {
        return;
    }
    let (mut left, mut right) = (0, GRID);
    while left + 1 < right {
        let mid = (left + right) / 2;
        if rival.beats(target, mid) == starts {
            left = mid
        } else {
            right = mid
        }
    }
    diff[right] += if starts { -1 } else { 1 };
}

fn analyze(c: &Case, hits: &mut [usize]) -> Result<Lane, String> {
    if !valid(&c.name) || !valid(&c.target) {
        return Err("invalid case name or target ID".into());
    }
    if !(1..=100).contains(&c.k) {
        return Err("k must be 1..100".into());
    }
    if c.response.code != 0 {
        return Err("retrieval response was unsuccessful".into());
    }
    let min = quantize(c.minimum, -1.0)?;
    let mut seen = HashSet::new();
    let mut lines = Vec::new();
    for row in &c.response.data.chunks {
        if !valid(&row.id) || !seen.insert(&row.id) {
            return Err("invalid or duplicate chunk ID".into());
        }
        lines.push(Line {
            id: &row.id,
            term: quantize(row.term_similarity, 0.)?,
            vector: quantize(row.vector_similarity, -1.)?,
        })
    }
    let target = lines.iter().copied().find(|l| l.id == c.target);
    let mut lane = Lane {
        name: c.name.clone(),
        target: c.target.clone(),
        k: c.k,
        count: lines.len(),
        minimum_micros: min,
        term_micros: target.map(|l| l.term),
        vector_micros: target.map(|l| l.vector),
        bands: vec![],
        top_at_probe: vec![],
    };
    let Some(t) = target else {
        lane.bands.push(Band {
            lo: 0,
            hi: GRID,
            rank: None,
            state: State::Missing,
        });
        return Ok(lane);
    };
    let mut diff = vec![0i32; GRID + 1];
    for rival in lines {
        add_rival(rival, t, &mut diff)
    }
    let mut rank = 1i32;
    for (w, change) in diff.into_iter().enumerate() {
        rank += change;
        let state = if t.score(w) < min * GRID as i64 {
            State::Below
        } else if rank as usize > c.k {
            State::Outside
        } else {
            hits[w] += 1;
            State::Hit
        };
        let rank = Some(rank as usize);
        if let Some(prev) = lane.bands.last_mut() {
            if prev.rank == rank && prev.state == state {
                prev.hi = w;
                continue;
            }
        }
        lane.bands.push(Band {
            lo: w,
            hi: w,
            rank,
            state,
        });
    }
    Ok(lane)
}

// One ordinary sort at the requested setting provides the evidence list.
// Candidate scores and IDs have already passed validation in analyze().
fn evidence(c: &Case, probe: usize) -> Vec<String> {
    let floor = quantize(c.minimum, -1.).unwrap() * GRID as i64;
    let mut pool: Vec<_> = c
        .response
        .data
        .chunks
        .iter()
        .filter_map(|row| {
            let l = Line {
                id: &row.id,
                term: quantize(row.term_similarity, 0.).unwrap(),
                vector: quantize(row.vector_similarity, -1.).unwrap(),
            };
            (l.score(probe) >= floor).then_some((std::cmp::Reverse(l.score(probe)), l.id))
        })
        .collect();
    pool.sort_unstable();
    pool.into_iter()
        .take(c.k)
        .map(|(_, s)| s.to_owned())
        .collect()
}

pub fn solve(batch: &Batch, at: Option<usize>) -> Result<Report, String> {
    if !(1..=100).contains(&batch.cases.len()) {
        return Err("expected 1..100 cases".into());
    }
    if at.is_some_and(|v| v > GRID) {
        return Err("--at must be 0..10000".into());
    }
    if batch
        .cases
        .iter()
        .map(|c| c.response.data.chunks.len())
        .sum::<usize>()
        > 50000
    {
        return Err("more than 50000 chunks".into());
    }
    let mut names = HashSet::new();
    let mut hits = vec![0usize; GRID + 1];
    let mut cases = vec![];
    for (i, c) in batch.cases.iter().enumerate() {
        if !names.insert(&c.name) {
            return Err("duplicate case name".into());
        }
        cases.push(analyze(c, &mut hits).map_err(|e| format!("case {}: {e}", i + 1))?);
    }
    let best_hits = *hits.iter().max().unwrap();
    let mut best_ranges: Vec<Range> = vec![];
    for (w, &n) in hits.iter().enumerate() {
        if n != best_hits {
            continue;
        }
        if let Some(prev) = best_ranges.last_mut() {
            if prev.hi + 1 == w {
                prev.hi = w;
                continue;
            }
        }
        best_ranges.push(Range { lo: w, hi: w });
    }
    // Prefer the most room to tune either way. Ties go to the lower band.
    let widest = best_ranges
        .iter()
        .max_by_key(|r| (r.hi - r.lo, std::cmp::Reverse(r.lo)))
        .unwrap();
    let suggested = (best_hits > 0).then_some((widest.lo + widest.hi) / 2);
    let probe = at.or(suggested).unwrap_or(5000);
    for (lane, c) in cases.iter_mut().zip(&batch.cases) {
        lane.top_at_probe = evidence(c, probe)
    }
    Ok(Report {
        grid: GRID,
        best_hits,
        best_ranges,
        suggested,
        probe,
        probe_hits: hits[probe],
        cases,
    })
}
