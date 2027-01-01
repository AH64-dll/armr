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
    let classify = |reachable| managed_program_parts_inner(&parts, name, false, reachable).unwrap();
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
