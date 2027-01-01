//! A user can share this local report rather than uploading their APK.
pub(crate) mod prepare;
use armr_types::Result;
use std::path::Path;
pub(super) fn inspect(path: &Path, list_imports: bool) -> Result<()> {
    let inv = armr_package::inspect_native_inventory(path, list_imports)?;
    println!("ARMR_ROUTE_REPORT version=1 archive={:?} execution=not_attempted upload=none signature=unverified",inv.kind);
    if inv.additional_case_resource_names != 0 {
        println!(
            "scope=archive_read_only entries={} apk_bytes={} dex_present={}",
            inv.entries, inv.size_bytes, inv.dex_present
        );
        println!(
            "host_staging=not_portable reason=case_distinct_resource_names additional_spellings={}",
            inv.additional_case_resource_names
        );
    }
    println!(
        "arm64_modules={} examined={} max_per_module_mib={} max_total_mib={}",
        inv.native_count,
        inv.modules.len(),
        armr_package::NATIVE_INVENTORY_MEMBER_MIB,
        armr_package::NATIVE_INVENTORY_TOTAL_MIB
    );
    if inv.kind != armr_package::ArchiveKind::Apk {
        println!(
            "nested_members=not_inspected select_a_direct_apk_for_native_or_managed_inspection"
        );
    }
    if inv.kind == armr_package::ArchiveKind::Apk {
        println!(
            "dex_apk_root_members={} dex_root_plain_bytes={} dex_root_packed_bytes={} dex_metadata=read_only dex_header_validation=not_performed execution=not_attempted",
            inv.dex_root_member_count, inv.dex_root_plain_bytes, inv.dex_root_packed_bytes
        );
    }
    for item in inv.modules {
        match item.metadata {
            Ok(m) => {
                println!("module={:?} metadata=checked needed_count={} supplied_by_name={:?} external_by_name={:?} strong_imports={} weak_imports={} static_tls={} unhandled_relocation_types={:?}",
                    item.name,m.needed_count,m.needed_in_apk,m.needed_external,m.strong_imports,m.weak_imports,m.static_tls,m.unsupported_relocations);
                if list_imports {
                    println!(
                        "symbols_listed={} symbols_total={}",
                        m.import_labels.len(),
                        m.strong_imports + m.weak_imports
                    );
                    for (symbol, weak, version) in m.import_labels {
                        println!(
                            "  import={symbol:?} binding={} version={version:?}",
                            if weak { "weak" } else { "strong" }
                        );
                    }
                }
            }
            Err(reason) => println!(
                "module={:?} metadata=not_established reason={reason:?}",
                item.name
            ),
        }
    }
    if inv.additional_case_resource_names != 0 {
        println!("resource_backend=case_sensitive_archive_required host_staging=refused");
        if inv.kind == armr_package::ArchiveKind::Apk && !inv.dex_present {
            println!("native_virtual_asset_staging=requires_verified_native_only_preflight numbered_backing_files=true");
        }
    }
    if inv.dex_present && inv.native_count != 0 {
        println!("managed_native_calls=unsupported reason=shared_managed_native_runtime_required");
    }
    if inv.kind == armr_package::ArchiveKind::Apk && inv.dex_present {
        // The managed interpreter reads the APK in place, even when native host
        // staging would have to reject case-distinct sibling resources.
        println!("managed_archive_envelope_bytes={} managed_archive_envelope_entries={} exceeds_archive_envelope_bytes={} exceeds_archive_envelope_entries={}",
            armr_package::MANAGED_APK_ARCHIVE_BYTES,armr_package::MANAGED_APK_ARCHIVE_ENTRIES,
            inv.size_bytes as u64 > armr_package::MANAGED_APK_ARCHIVE_BYTES,inv.entries > armr_package::MANAGED_APK_ARCHIVE_ENTRIES);
        match armr_dex::inspect_owned_layout(path) {
            Ok((class,methods))=>println!("managed_pilot=layout_candidate scope=bounded_managed_dex activity={class:?} checked_method_bodies={methods} runtime_types=unverified display=none native_libraries_loaded=0 general_android_jni=not_supported"),
            Err(e)=>println!("managed_pilot=not_admitted scope=bounded_managed_dex reason={:?}",e.message),
        }
    } else {
        println!("managed_pilot=not_applicable scope=direct_apk_with_root_dex");
    }
    println!("Static report only. Archive envelope limits do not set the bounded DEX/ELF pilot budgets; optional owned-fixture JNI diagnostics do not enable general Android JNI/Activity execution. An external library may be supplied by Android or the runtime; filename presence does not establish symbols or versions. DEX root-member sizes/counts are read-only archive metadata, not validation or execution. No Google Play services provider is supplied or verified; offline missing-service/unavailable results are a provider-boundary fallback, not sign-in, integrity, DRM, or account support. Dynamic loading, actual execution, device drivers and audio are not verified.");
    Ok(())
}
