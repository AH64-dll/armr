//! JNI 1.6 table layout for the live host. Registration and environment
//! creation must select the same import for each slot.
use armr_jni::table::SLOT_COUNT;
use std::borrow::Cow;

pub enum Slot {
    Reserved,
    Implemented(&'static str),
    Unsupported(usize),
}
impl Slot {
    pub fn name(&self) -> Cow<'static, str> {
        match self {
            Self::Reserved => Cow::Borrowed(""),
            Self::Implemented(name) => Cow::Borrowed(name),
            Self::Unsupported(n) => Cow::Owned(format!("__isomr_jni_unsupported_{n}")),
        }
    }
}
pub fn slot(vm: bool, n: usize) -> Option<Slot> {
    if vm {
        return Some(match n {
            0..=2 => Slot::Reserved,
            3 => Slot::Implemented("__isomr_jvm_destroy"),
            4 => Slot::Implemented("__isomr_jvm_attach"),
            5 => Slot::Implemented("__isomr_jvm_detach"),
            6 => Slot::Implemented("__isomr_jvm_get_env"),
            7 => Slot::Implemented("__isomr_jvm_attach_daemon"),
            _ => return None,
        });
    }
    if n >= SLOT_COUNT {
        return None;
    }
    Some(Slot::Implemented(match n {
        0..=3 => return Some(Slot::Reserved),
        4 => "__isomr_jni_get_version",
        6 => "__isomr_jni_find_class",
        7 => "__isomr_jni_from_reflected_method",
        9 => "__isomr_jni_to_reflected_method",
        13 => "__isomr_jni_throw",
        14 => "__isomr_jni_throw_new",
        15 => "__isomr_jni_exception_occurred",
        17 => "__isomr_jni_exception_clear",
        18 => "__isomr_jni_fatal_error",
        19 => "__isomr_jni_push_local_frame",
        20 => "__isomr_jni_pop_local_frame",
        21 => "__isomr_jni_new_global_ref",
        22 => "__isomr_jni_delete_global_ref",
        23 => "__isomr_jni_delete_local_ref",
        24 => "__isomr_jni_is_same_object",
        25 => "__isomr_jni_new_local_ref",
        28 => "__isomr_jni_new_object",
        29 => "__isomr_jni_new_object_v",
        30 => "__isomr_jni_new_object_a",
        31 => "__isomr_jni_get_object_class",
        32 => "__isomr_jni_is_instance_of",
        33 => "__isomr_jni_get_method_id",
        34 => "__isomr_jni_call_object_method",
        35 => "__isomr_jni_call_object_method_v",
        36 => "__isomr_jni_call_object_method_a",
        37 => "__isomr_jni_call_boolean_method",
        38 => "__isomr_jni_call_boolean_method_v",
        39 => "__isomr_jni_call_boolean_method_a",
        40 => "__isomr_jni_call_byte_method",
        41 => "__isomr_jni_call_int_method_v",
        42 => "__isomr_jni_call_byte_method_a",
        43 => "__isomr_jni_call_char_method",
        44 => "__isomr_jni_call_int_method_v",
        45 => "__isomr_jni_call_char_method_a",
        46 => "__isomr_jni_call_short_method",
        47 => "__isomr_jni_call_int_method_v",
        48 => "__isomr_jni_call_short_method_a",
        49 => "__isomr_jni_call_int_method",
        50 => "__isomr_jni_call_int_method_v",
        51 => "__isomr_jni_call_int_method_a",
        52 => "__isomr_jni_call_long_method",
        53 => "__isomr_jni_call_long_method_v",
        54 => "__isomr_jni_call_long_method_a",
        55 => "__isomr_jni_call_float_method",
        56 => "__isomr_jni_call_float_method_v",
        57 => "__isomr_jni_call_float_method_a",
        58 => "__isomr_jni_call_double_method",
        59 => "__isomr_jni_call_double_method_v",
        60 => "__isomr_jni_call_double_method_a",
        61 => "__isomr_jni_call_void_method",
        62 => "__isomr_jni_call_void_method_v",
        63 => "__isomr_jni_call_void_method_a",
        94 => "__isomr_jni_get_field_id",
        95 => "__isomr_jni_get_object_field",
        100 => "__isomr_jni_get_int_field",
        101 => "__isomr_jni_get_long_field",
        102 => "__isomr_jni_get_float_field",
        103 => "__isomr_jni_get_double_field",
        113 => "__isomr_jni_get_static_method_id",
        114 => "__isomr_jni_call_static_object_method",
        115 => "__isomr_jni_call_static_object_method_v",
        116 => "__isomr_jni_call_static_object_method_a",
        117 => "__isomr_jni_call_static_boolean_method",
        118 => "__isomr_jni_call_static_boolean_method_v",
        119 => "__isomr_jni_call_static_boolean_method_a",
        120 => "__isomr_jni_call_static_int_method",
        121 => "__isomr_jni_call_static_int_method_v",
        122 => "__isomr_jni_call_static_byte_method_a",
        123 => "__isomr_jni_call_static_int_method",
        124 => "__isomr_jni_call_static_int_method_v",
        125 => "__isomr_jni_call_static_char_method_a",
        126 => "__isomr_jni_call_static_int_method",
        127 => "__isomr_jni_call_static_int_method_v",
        128 => "__isomr_jni_call_static_short_method_a",
        129 => "__isomr_jni_call_static_int_method",
        130 => "__isomr_jni_call_static_int_method_v",
        131 => "__isomr_jni_call_static_int_method_a",
        132 => "__isomr_jni_call_static_long_method",
        133 => "__isomr_jni_call_static_long_method_v",
        134 => "__isomr_jni_call_static_long_method_a",
        141 => "__isomr_jni_call_static_void_method",
        142 => "__isomr_jni_call_static_void_method_v",
        143 => "__isomr_jni_call_static_void_method_a",
        144 => "__isomr_jni_get_static_field_id",
        145 => "__isomr_jni_get_static_object_field",
        150 => "__isomr_jni_get_static_int_field",
        163 => "__isomr_jni_new_string",
        164 => "__isomr_jni_get_string_length",
        165 => "__isomr_jni_get_string_chars",
        166 => "__isomr_jni_release_string_chars",
        167 => "__isomr_jni_new_string_utf",
        168 => "__isomr_jni_get_string_utf_length",
        169 => "__isomr_jni_get_string_utf_chars",
        170 => "__isomr_jni_release_string_utf_chars",
        171 => "__isomr_jni_get_array_length",
        172 => "__isomr_jni_new_object_array",
        173 => "__isomr_jni_get_object_array_element",
        174 => "__isomr_jni_set_object_array_element",
        176 => "__isomr_jni_new_byte_array",
        179 => "__isomr_jni_new_int_array",
        180 => "__isomr_jni_new_long_array",
        184 => "__isomr_jni_get_byte_array_elements",
        187 => "__isomr_jni_get_int_array_elements",
        188 => "__isomr_jni_get_long_array_elements",
        192 => "__isomr_jni_release_byte_array_elements",
        195 => "__isomr_jni_release_int_array_elements",
        196 => "__isomr_jni_release_long_array_elements",
        200 => "__isomr_jni_get_byte_array_region",
        203 => "__isomr_jni_get_int_array_region",
        204 => "__isomr_jni_get_long_array_region",
        208 => "__isomr_jni_set_byte_array_region",
        211 => "__isomr_jni_set_int_array_region",
        212 => "__isomr_jni_set_long_array_region",
        215 => "__isomr_jni_register_natives",
        216 => "__isomr_jni_unregister_natives",
        219 => "__isomr_jni_get_java_vm",
        222 => "__isomr_jni_get_primitive_array_critical",
        223 => "__isomr_jni_release_primitive_array_critical",
        226 => "__isomr_jni_new_weak_global_ref",
        227 => "__isomr_jni_delete_weak_global_ref",
        228 => "__isomr_jni_exception_check",
        _ => return Some(Slot::Unsupported(n)),
    }))
}

#[test]
fn complete_jni_16_layout() {
    let mut names = std::collections::HashSet::new();
    let mut implemented = 0;
    for n in 0..SLOT_COUNT {
        let entry = slot(false, n).unwrap();
        if n < 4 {
            assert!(matches!(entry, Slot::Reserved));
            continue;
        }
        if matches!(entry, Slot::Implemented(_)) {
            implemented += 1;
        }
        // Byte, char and short slots share the integer call adapters.
        if !names.insert(entry.name()) {
            assert!(matches!(
                n,
                44 | 47 | 50 | 123 | 124 | 126 | 127 | 129 | 130
            ));
        }
    }
    assert_eq!(implemented, 121);
    assert_eq!(names.len(), 220);
    assert_eq!(slot(false, 4).unwrap().name(), "__isomr_jni_get_version");
    assert_eq!(
        slot(false, 167).unwrap().name(),
        "__isomr_jni_new_string_utf"
    );
    assert_eq!(
        slot(false, 232).unwrap().name(),
        "__isomr_jni_unsupported_232"
    );
    assert!(slot(false, 233).is_none());
    for n in 0..8 {
        let entry = slot(true, n).unwrap();
        assert_eq!(matches!(entry, Slot::Reserved), n < 3);
    }
    assert!(slot(true, 8).is_none());
}
