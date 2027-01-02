//! Direct ManagedProgram fixture built in Rust. No APK import is in the timed segment.
use super::{run_program_input_mode, ManagedRun, Surface, UserInput};
use armr_package::{ManagedBody, ManagedProgram, ManagedRef};
use armr_types::Result;
use std::{collections::BTreeMap, time::Instant};

const CLASS: &str = "bench/HotActivity";
const ACTIVITY: &str = "android/app/Activity";
const REF_CTOR: usize = 0;
const REF_SUPER_CREATE: usize = 1;
const REF_HELPER: usize = 2;
const REF_FINISH: usize = 3;
const LOOP_COUNT: u16 = 128;
const EXPECTED: u16 = 8384;

fn reference(class: &str, name: &str, signature: &str) -> ManagedRef {
    ManagedRef {
        class: class.into(),
        name: name.into(),
        signature: signature.into(),
    }
}

fn body(
    owner: &str,
    private: bool,
    is_static: bool,
    registers: usize,
    inputs: usize,
    insns: Vec<u16>,
) -> ManagedBody {
    ManagedBody {
        tries: vec![],
        owner: owner.into(),
        private,
        is_static,
        registers,
        inputs,
        outputs: 2,
        insns,
    }
}

fn test_program() -> ManagedProgram {
    let refs = vec![
        reference(ACTIVITY, "<init>", "()V"),
        reference(ACTIVITY, "onCreate", "(Landroid/os/Bundle;)V"),
        reference(CLASS, "mix", "(I)I"),
        reference(ACTIVITY, "finish", "()V"),
    ];
    let constructor = body(
        CLASS,
        false,
        false,
        1,
        1,
        vec![0x1070, REF_CTOR as u16, 0, 0x000e],
    );
    // mix(v0) -> v0 + 1: const/16, add-int, return.
    let mix = body(CLASS, true, true, 2, 1, vec![0x0013, 1, 0x0090, 1, 0x000f]);
    let mut helpers = BTreeMap::new();
    helpers.insert(
        REF_HELPER,
        (
            mix,
            armr_package::ManagedCallSignature {
                params: vec![armr_package::ManagedObjectType::Int],
                result: armr_package::ManagedObjectType::Int,
            },
        ),
    );
    // onCreate: call super, sum mix(128..1), finish only if the sum is wrong.
    let on_create = body(
        CLASS,
        false,
        false,
        8,
        2,
        vec![
            0x206f,
            REF_SUPER_CREATE as u16,
            0x0076,
            0x0013,
            LOOP_COUNT,
            0x0113,
            0,
            0x1071,
            REF_HELPER as u16,
            0,
            0x020a,
            0x0190,
            0x0201,
            0x0313,
            1,
            0x0091,
            0x0300,
            0x0039,
            0xfff6,
            0x0313,
            EXPECTED,
            0x0191,
            0x0301,
            0x0138,
            5,
            0x106e,
            REF_FINISH as u16,
            0x0006,
            0x000e,
        ],
    );
    ManagedProgram {
        used_calls: Default::default(),
        manifest_package: None,
        manifest_min_sdk: None,
        manifest_target_sdk: None,
        version_name: None,
        version_name_unresolved: false,
        layouts: BTreeMap::new(),
        version: 0,
        explicit_window_theme: None,
        fields: vec![],
        field_symbolic_owners: vec![],
        instance_slots: 0,
        activity_ref_types: Vec::new(),
        class_literals: BTreeMap::new(),
        activity_interfaces: Default::default(),
        interface_dispatch: Default::default(),
        ordinary_virtual_dispatch: Default::default(),
        ordinary_super_dispatch: Default::default(),
        ordinary_static_dispatch: Default::default(),
        app_objects: vec![],
        object_methods: BTreeMap::new(),
        native_objects: BTreeMap::new(),
        static_slots: Vec::new(),
        class_initializers: BTreeMap::new(),
        ordinary_initializer_helpers: BTreeMap::new(),
        class: CLASS.into(),
        strings: vec![],
        types: vec![],
        resources: None,
        activity_bases: vec![],
        base_constructors: vec![],
        family_dispatch: None,
        family_lifecycles: Default::default(),
        native_jint: Default::default(),
        native_jint_public: Default::default(),
        refs,
        constructor,
        on_create,
        on_destroy: None,
        on_click: None,
        on_new_intent: None,
        foreground: [None, None, None, None],
        helpers,
        helper_access: Default::default(),
    }
}

fn no_input(_: &Surface) -> Result<Option<UserInput>> {
    Ok(None)
}

fn run_mode(cache: bool) -> Result<ManagedRun> {
    run_program_input_mode(test_program(), &[], false, no_input, cache)
}

#[test]
fn helper_layout_modes_match_semantics() {
    let a = run_mode(false).expect("uncached helper layout run");
    let b = run_mode(true).expect("cached helper layout run");
    assert!(!a.finished, "uncached run produced the wrong helper sum");
    assert!(!b.finished, "cached run produced the wrong helper sum");
    assert_eq!(a.steps, b.steps);
    assert_eq!(a.logs, b.logs);
}

const WARMUP: usize = 8;
const SAMPLES: usize = 21;

fn timed_launch(cache: bool) -> f64 {
    let program = test_program();
    let start = Instant::now();
    let run =
        run_program_input_mode(program, &[], false, no_input, cache).expect("benchmark guest run");
    let elapsed = start.elapsed().as_secs_f64() * 1e6;
    assert!(
        !run.finished,
        "benchmark guest computed the wrong helper sum"
    );
    elapsed
}

fn median(samples: &mut [f64]) -> f64 {
    samples.sort_by(|a, b| a.total_cmp(b));
    let mid = samples.len() / 2;
    if samples.len() % 2 == 0 {
        (samples[mid - 1] + samples[mid]) / 2.0
    } else {
        samples[mid]
    }
}

#[test]
#[ignore = "manual release-mode CPU benchmark; run with --release --include-ignored --nocapture"]
fn bench_helper_layout_paired_release() {
    for _ in 0..WARMUP {
        let _ = timed_launch(false);
        let _ = timed_launch(true);
    }
    let mut a = Vec::with_capacity(SAMPLES);
    let mut b = Vec::with_capacity(SAMPLES);
    for i in 0..SAMPLES {
        if i % 2 == 0 {
            a.push(timed_launch(false));
            b.push(timed_launch(true));
        } else {
            b.push(timed_launch(true));
            a.push(timed_launch(false));
        }
    }
    let ma = median(&mut a);
    let mb = median(&mut b);
    println!(
        "sample: cargo test -p armr-dex --release helper_layout -- --include-ignored --nocapture"
    );
    println!(
        "cache_helpers=false: median {:.3} us/launch, spread {:.3}..{:.3} us, n={SAMPLES}",
        ma,
        a[0],
        a[a.len() - 1]
    );
    println!(
        "cache_helpers=true: median {:.3} us/launch, spread {:.3}..{:.3} us, n={SAMPLES}",
        mb,
        b[0],
        b[b.len() - 1]
    );
}

/// Before changing layout admission, measure its materiality inside the actual
/// original SDK/D8 APK parse+validate call. This is a share-of-work observation,
/// NOT an A/B optimization or frame-rate benchmark. Both use the unchanged
/// production checker. APK bytes are read normally from the same warm local
/// file; the layout-only scope holds one already parsed program.
#[test]
#[ignore = "release-only actual APK admission measurement; set ARMR_BENCH_APK"]
fn measure_real_layout_admission_share() {
    let apk = std::path::PathBuf::from(
        std::env::var_os("ARMR_BENCH_APK").expect("path to genuine source-built managed APK"),
    );
    let parsed = armr_package::owned_managed_activity(&apk).expect("parse genuine APK");
    let expected = super::inspect_owned_identity_layout(&apk).expect("actual layout admission");
    let all = || {
        let start = Instant::now();
        let actual = super::inspect_owned_identity_layout(std::hint::black_box(&apk))
            .expect("actual APK parse and layout admission");
        let elapsed = start.elapsed().as_nanos();
        assert_eq!(actual, expected);
        elapsed
    };
    let layout = || {
        let start = Instant::now();
        let result = super::validate_program_layouts(std::hint::black_box(&parsed), false);
        let elapsed = start.elapsed().as_nanos();
        result.expect("same actual parsed layout admission");
        elapsed
    };
    for _ in 0..3 {
        let _ = all();
        let _ = layout();
    }
    let mut whole = Vec::with_capacity(31);
    let mut layout_only = Vec::with_capacity(31);
    for i in 0..31 {
        if i % 2 == 0 {
            whole.push(all());
            layout_only.push(layout());
        } else {
            layout_only.push(layout());
            whole.push(all());
        }
    }
    let middle = |samples: &[u128]| {
        let mut sorted = samples.to_vec();
        sorted.sort_unstable();
        sorted[sorted.len() / 2]
    };
    println!(
        "ARMR_APK_LAYOUT_SHARE actual_package={:?} class={:?} method_bodies={} whole_median_ns={} layout_median_ns={} whole_raw_ns={:?} layout_raw_ns={:?}",
        expected.0, expected.1, expected.2, middle(&whole), middle(&layout_only), whole, layout_only
    );
}
