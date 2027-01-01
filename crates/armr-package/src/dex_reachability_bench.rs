//! Explicit same-binary paired package admission measurement on actual D8
//! input old and new modes can both admit. Never a frame-rate measurement.
use super::*;
use std::{hint::black_box, path::PathBuf, time::Instant};

#[test]
#[ignore = "manual release-only, set ARMR_REACHABLE_BENCH_DEX_DIR to actual small D8 fixture parts"]
fn measure_reachable_admission_paired() {
    if cfg!(debug_assertions) {
        panic!("use release mode for the explicit admission benchmark");
    }
    let dir =
        PathBuf::from(std::env::var_os("ARMR_REACHABLE_BENCH_DEX_DIR").expect("actual D8 parts"));
    let bytes = ["classes.dex", "classes2.dex", "classes3.dex"]
        .map(|name| std::fs::read(dir.join(name)).expect("read actual D8 part"));
    let parts = bytes.iter().map(Vec::as_slice).collect::<Vec<_>>();
    let name = "dev/armr/paperlantern/LanternActivity";
    let classify = |reachable| {
        managed_program_parts_index_mode(&parts, name, false, reachable, false, false).unwrap()
    };
    let eager = classify(false);
    let lazy = classify(true);
    assert_eq!(lazy.helpers.len(), 2);
    assert_eq!(eager.helpers.len(), 15);
    assert_eq!(
        lazy.class_initializers.len(),
        eager.class_initializers.len()
    );
    assert_eq!(lazy.on_create.insns, eager.on_create.insns);
    assert_eq!(lazy.constructor.insns, eager.constructor.insns);
    assert_eq!(
        lazy.on_destroy.as_ref().unwrap().insns,
        eager.on_destroy.as_ref().unwrap().insns
    );
    for (id, (body, result)) in &lazy.helpers {
        let (baseline, baseline_result) = &eager.helpers[id];
        assert_eq!(body.insns, baseline.insns);
        assert_eq!(result, baseline_result);
    }
    drop((eager, lazy));
    // Both modes share the new decoded-body cache. This isolates the
    // selection decision, rather than comparing unrelated host binaries.
    const PER_SAMPLE: usize = 256;
    let sample = |reachable| {
        let started = Instant::now();
        for _ in 0..PER_SAMPLE {
            let result = classify(black_box(reachable));
            black_box(result);
        }
        started.elapsed().as_nanos() as f64 / PER_SAMPLE as f64
    };
    for _ in 0..3 {
        black_box(sample(false));
        black_box(sample(true));
    }
    let mut eager_ns = Vec::new();
    let mut lazy_ns = Vec::new();
    let mut ratios = Vec::new();
    for n in 0..12 {
        let (e, r) = if n % 2 == 0 {
            (sample(false), sample(true))
        } else {
            let r = sample(true);
            (sample(false), r)
        };
        eager_ns.push(e);
        lazy_ns.push(r);
        ratios.push(r / e);
        println!(
            "ARMR_REACHABLE_ADMISSION pair={} eager_wall_ns={e:.2} reachable_wall_ns={r:.2}",
            n + 1
        );
    }
    let median = |mut values: Vec<f64>| {
        values.sort_by(f64::total_cmp);
        (values[5] + values[6]) / 2.0
    };
    let wins = ratios.iter().filter(|&&r| r < 1.0).count();
    println!(
        "ARMR_REACHABLE_ADMISSION summary pairs=12 calls_per_sample={PER_SAMPLE} eager_helpers=15 reachable_helpers=2 eager_median_wall_ns={:.2} reachable_median_wall_ns={:.2} paired_ratio_median={:.6} wins={wins}",
        median(eager_ns), median(lazy_ns), median(ratios)
    );
}

// Pool IDs are representation-dependent. Compare semantic operands and all
// non-index words instead of pretending the raw indices are identical.
fn normalized(body: &ManagedBody, p: &ManagedProgram) -> Vec<String> {
    let mut result = vec![format!(
        "{} {} {} {} {} {} {:?}",
        body.owner,
        body.private,
        body.is_static,
        body.registers,
        body.inputs,
        body.outputs,
        body.tries
            .iter()
            .map(|t| (&t.start, &t.end, &t.handlers))
            .collect::<Vec<_>>()
    )];
    let mut at = 0;
    while at < body.insns.len() {
        let (span, payload) = crate::managed_item_span(&body.insns, at).unwrap();
        let mut words = body.insns[at..at + span].to_vec();
        if !payload {
            let op = words[0] as u8;
            let value = match op {
                0x1a => Some(format!("string {:?}", p.strings[usize::from(words[1])])),
                0x1c | 0x1f | 0x20 | 0x22 | 0x23 => {
                    Some(format!("type {:?}", p.types[usize::from(words[1])]))
                }
                0x52..=0x6d => {
                    let id = usize::from(words[1]);
                    Some(format!(
                        "field {:?} {:?}",
                        p.field_symbolic_owners[id], p.fields[id]
                    ))
                }
                0x6e..=0x71 | 0x74..=0x77 => {
                    let r = &p.refs[usize::from(words[1])];
                    Some(format!(
                        "method {:?} {:?} {:?}",
                        r.class, r.name, r.signature
                    ))
                }
                _ => None,
            };
            if let Some(value) = value {
                words[1] = 0;
                result.push(value);
            }
        }
        result.push(format!("{words:?}"));
        at += span;
    }
    result
}

#[test]
#[ignore = "manual release-only, actual D8 parts via ARMR_REACHABLE_BENCH_DEX_DIR"]
fn measure_sparse_admission_paired() {
    assert!(!cfg!(debug_assertions), "use release mode");
    let dir =
        PathBuf::from(std::env::var_os("ARMR_REACHABLE_BENCH_DEX_DIR").expect("actual D8 parts"));
    let bytes = ["classes.dex", "classes2.dex", "classes3.dex"]
        .map(|n| std::fs::read(dir.join(n)).expect("actual D8 member"));
    let parts = bytes.iter().map(Vec::as_slice).collect::<Vec<_>>();
    let classify = |sparse| {
        managed_program_parts_index_mode(
            &parts,
            "dev/armr/paperlantern/LanternActivity",
            false,
            true,
            false,
            sparse,
        )
        .unwrap()
    };
    let eager = classify(false);
    let sparse = classify(true);
    assert_eq!(eager.helpers.len(), sparse.helpers.len());
    assert_eq!(eager.static_slots, sparse.static_slots);
    assert_eq!(eager.instance_slots, sparse.instance_slots);
    assert_eq!(
        normalized(&eager.constructor, &eager),
        normalized(&sparse.constructor, &sparse)
    );
    assert_eq!(
        normalized(&eager.on_create, &eager),
        normalized(&sparse.on_create, &sparse)
    );
    assert_eq!(
        normalized(eager.on_destroy.as_ref().unwrap(), &eager),
        normalized(sparse.on_destroy.as_ref().unwrap(), &sparse)
    );
    assert_eq!(
        eager.class_initializers.len(),
        sparse.class_initializers.len()
    );
    for (name, body) in &eager.class_initializers {
        assert_eq!(
            normalized(body, &eager),
            normalized(&sparse.class_initializers[name], &sparse)
        );
    }
    for (id, (body, result)) in &eager.helpers {
        let other = sparse
            .refs
            .iter()
            .position(|r| r == &eager.refs[*id])
            .unwrap();
        let (other_body, other_result) = &sparse.helpers[&other];
        assert_eq!(result, other_result);
        assert_eq!(normalized(body, &eager), normalized(other_body, &sparse));
    }
    let counts =
        |p: &ManagedProgram| (p.refs.len(), p.strings.len(), p.types.len(), p.fields.len());
    println!("ARMR_SPARSE_ADMISSION pool_order=methods,strings,types,fields eager={:?} sparse={:?} equivalent_selected_bodies=true", counts(&eager), counts(&sparse));
    drop((eager, sparse));
    const PER_SAMPLE: usize = 256;
    let sample = |sparse| {
        let started = Instant::now();
        for _ in 0..PER_SAMPLE {
            black_box(classify(black_box(sparse)));
        }
        started.elapsed().as_nanos() as f64 / PER_SAMPLE as f64
    };
    for _ in 0..3 {
        black_box(sample(false));
        black_box(sample(true));
    }
    let (mut eager_ns, mut sparse_ns, mut ratios) = (Vec::new(), Vec::new(), Vec::new());
    for n in 0..12 {
        let (e, s) = if n % 2 == 0 {
            (sample(false), sample(true))
        } else {
            let s = sample(true);
            (sample(false), s)
        };
        eager_ns.push(e);
        sparse_ns.push(s);
        ratios.push(s / e);
        println!(
            "ARMR_SPARSE_ADMISSION pair={} eager_wall_ns={e:.2} sparse_wall_ns={s:.2}",
            n + 1
        );
    }
    let median = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        (v[5] + v[6]) / 2.0
    };
    let wins = ratios.iter().filter(|&&r| r < 1.0).count();
    println!("ARMR_SPARSE_ADMISSION summary pairs=12 calls_per_sample={PER_SAMPLE} eager_median_wall_ns={:.2} sparse_median_wall_ns={:.2} paired_ratio_median={:.6} wins={wins}", median(eager_ns), median(sparse_ns), median(ratios));
}
