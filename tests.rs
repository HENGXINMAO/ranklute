use crate::{html, tune::*};
use serde_json::json;
fn sample() -> Batch {
    serde_json::from_str(include_str!("sample.json")).unwrap()
}
fn row(id: &str, t: f64, v: f64) -> Chunk {
    Chunk {
        id: id.to_string(),
        term_similarity: t,
        vector_similarity: v,
    }
}
fn case(name: &str, target: &str, k: usize, chunks: Vec<Chunk>) -> Case {
    Case {
        name: name.to_string(),
        target: target.to_string(),
        k,
        minimum: 0.,
        response: Response {
            code: 0,
            data: Data { chunks },
        },
    }
}
fn one(c: Case) -> Report {
    solve(&Batch { cases: vec![c] }, None).unwrap()
}
#[test]
fn sample_has_two_windows_with_an_interior_failure() {
    let r = solve(&sample(), Some(7000)).unwrap();
    assert_eq!(
        r.best_ranges,
        [Range { lo: 5000, hi: 5200 }, Range { lo: 5400, hi: 5833 }]
    );
    assert_eq!(r.suggested, Some(5616));
    assert_eq!((r.probe_hits, r.best_hits), (2, 4));
    assert_eq!(r.cases[1].top_at_probe, ["pricing"]);
    assert!(r.cases[3].top_at_probe.is_empty());
    assert_eq!(solve(&sample(), Some(5300)).unwrap().probe_hits, 3);
    assert_eq!(solve(&sample(), None).unwrap().probe_hits, 4);
}
#[test]
fn equal_scores_have_a_stable_winner_in_any_input_order() {
    let mut b = sample();
    b.cases = vec![case(
        "t",
        "Z",
        1,
        vec![row("Z", 0.5, 0.5), row("A", 0.5, 0.5)],
    )];
    for _ in 0..2 {
        let r = solve(&b, None).unwrap();
        assert_eq!(r.cases[0].top_at_probe, ["A"]);
        assert_eq!(
            r.cases[0].bands,
            [Band {
                lo: 0,
                hi: GRID,
                state: State::Outside,
                rank: Some(2)
            }]
        );
        assert_eq!(r.suggested, None);
        b.cases[0].response.data.chunks.reverse();
    }
}
#[test]
fn a_single_valid_grid_point_is_not_discarded() {
    let r = one(case(
        "needle",
        "A",
        1,
        vec![row("A", 0.5, 0.5), row("B", 1., 0.), row("C", 0., 1.)],
    ));
    assert_eq!(r.best_ranges, [Range { lo: 5000, hi: 5000 }]);
}
#[test]
fn endpoints_negative_cosine_and_threshold_equality() {
    let mut c = case("threshold", "t", 1, vec![row("t", 1., -1.)]);
    c.minimum = 1.;
    assert_eq!(one(c).best_ranges, [Range { lo: GRID, hi: GRID }]);
    let mut c = case("start", "x", 3, vec![row("x", 0., 1.)]);
    c.minimum = 1.;
    assert_eq!(one(c).best_ranges, [Range { lo: 0, hi: 0 }]);
}
#[test]
fn missing_is_different_from_filtered_and_unranked() {
    let r = one(case("no candidates", "X", 1, vec![]));
    assert_eq!(r.cases[0].bands[0].state, State::Missing);
    assert_eq!(r.cases[0].bands[0].rank, None);
    assert_eq!(r.suggested, None);
    let mut c = case("below", "x", 1, vec![row("x", 0., 0.1)]);
    c.minimum = 0.2;
    let r = one(c);
    assert_eq!(r.cases[0].bands[0].state, State::Below);
    assert_eq!(r.cases[0].bands[0].rank, Some(1));
}
#[test]
fn incompatible_requirements_retain_both_equal_width_optima() {
    let mut a = case("left", "x", 1, vec![row("x", 0., 1.)]);
    a.minimum = 0.7;
    let mut b = case("right", "x", 1, vec![row("x", 1., 0.)]);
    b.minimum = 0.7;
    let r = solve(&Batch { cases: vec![a, b] }, None).unwrap();
    assert_eq!(r.best_hits, 1);
    assert_eq!(
        r.best_ranges,
        [Range { lo: 0, hi: 3000 }, Range { lo: 7000, hi: GRID }]
    );
    assert_eq!(r.suggested, Some(1500));
}
#[test]
fn validate_bounds_and_duplicates() {
    for n in 0..9 {
        let mut b = sample();
        match n {
            0 => b.cases.clear(),
            1 => b.cases[0].k = 0,
            2 => b.cases[1].response.code = 102,
            3 => b.cases[0].response.data.chunks.push(row("guide", 0., 0.)),
            4 => b.cases[1].name = b.cases[0].name.clone(),
            5 => b.cases[0].minimum = 1.01,
            6 => b.cases[0].response.data.chunks[0].term_similarity = -0.1,
            7 => b.cases[0].target = " ".into(),
            _ => b.cases[0].response.data.chunks[0].vector_similarity = -1.1,
        }
        assert!(solve(&b, None).is_err());
    }
    assert!(solve(&sample(), Some(10001)).is_err());
}
#[test]
fn wrapped_response_ignores_text_and_recomputes_combined_score() {
    let value = json!({"cases":[{"name":"</script><b>&","target":"a","k":1,"response":{"code":0,"data":{"total":7,"chunks":[
        {"id":"a","term_similarity":0.5000000005,"vector_similarity":0.7323851005515574,"similarity":0,"content":"do not export this"},
        {"id":"b","term_similarity":0.21,"vector_similarity":0.25,"similarity":1.0}
    ]}}}]});
    let b: Batch = serde_json::from_value(value).unwrap();
    let r = solve(&b, None).unwrap();
    assert_eq!(r.cases[0].top_at_probe, ["a"]);
    assert_eq!(r.cases[0].term_micros, Some(500000));
    assert_eq!(r.cases[0].vector_micros, Some(732385));
    let page = html(&serde_json::to_string(&r).unwrap());
    assert!(!page.contains("do not export this"));
    assert!(!page.contains("</script><b>"));
    assert!(page.contains("\\u003c/script\\u003e"));
}

// Independent oracle: sort every candidate from scratch for every weight.
// Input scores in hundredths allow using a different integer scale.
#[test]
fn sweep_matches_ordinary_sort_for_every_weight() {
    let mut seed = 987654321u32;
    let mut random = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 10) as i64
    };
    let mut count = 0;
    let mut totals = vec![0; GRID + 1];
    let mut cases = vec![];
    for n in 0..40 {
        let size = (random() % 16 + 2) as usize;
        let k = (random() % 5 + 1) as usize;
        let floor = random() % 81;
        let points: Vec<_> = (0..size)
            .map(|i| (format!("d{i}"), random() % 101, random() % 201 - 100))
            .collect();
        let target = &points[random() as usize % size].0;
        let mut c = case(
            &format!("q{n}"),
            target,
            k,
            points
                .iter()
                .map(|(id, t, v)| row(id, *t as f64 / 100., *v as f64 / 100.))
                .collect(),
        );
        c.minimum = floor as f64 / 100.;
        cases.push(c);
        let b = Batch { cases };
        let rep = solve(&b, None).unwrap();
        cases = b.cases;
        let lane = &rep.cases[n];
        let mut cells = 0;
        for band in &lane.bands {
            assert_eq!(cells, band.lo);
            for (w, sum) in totals
                .iter_mut()
                .enumerate()
                .take(band.hi + 1)
                .skip(band.lo)
            {
                let mut sorted: Vec<_> = points
                    .iter()
                    .map(|(id, t, v)| (-(v * 10000 + (t - v) * w as i64), id))
                    .collect();
                sorted.sort();
                let idx = sorted.iter().position(|(_, id)| *id == target).unwrap();
                let state = if -sorted[idx].0 < floor * 10000 {
                    State::Below
                } else if idx >= k {
                    State::Outside
                } else {
                    *sum += 1;
                    State::Hit
                };
                assert_eq!((band.rank, &band.state), (Some(idx + 1), &state));
                cells += 1;
                count += 1;
            }
        }
        assert_eq!(cells, GRID + 1);
    }
    let r = solve(&Batch { cases }, None).unwrap();
    assert_eq!(r.best_hits, *totals.iter().max().unwrap());
    for (w, v) in totals.iter().enumerate() {
        assert_eq!(
            r.best_ranges.iter().any(|b| b.lo <= w && w <= b.hi),
            *v == r.best_hits
        );
    }
    assert_eq!(count, 400040);
}
