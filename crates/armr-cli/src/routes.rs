//! A user can share this local report rather than uploading their APK.
pub(crate) mod prepare;
use armr_types::Result;
use std::path::Path;
pub(super) fn inspect(path: &Path, list_imports: bool) -> Result<()> {
    let inv = armr_package::inspect_native_inventory(path, list_imports)?;
    println!("ARMR_ROUTE_REPORT version=1 archive={:?} execution=not_attempted upload=none signature=unverified",inv.kind);
    if inv.additional_case_resource_names != 0 {
        println!("scope=archive_metadata_only entries={} apk_bytes={} dex_present={} arm64_modules={} examined=0",inv.entries,inv.size_bytes,inv.dex_present,inv.native_count);
        println!(
            "host_staging=not_portable reason=case_distinct_resource_names additional_spellings={}",
            inv.additional_case_resource_names
        );
        if inv.dex_only_candidate {
            println!("managed_file_cap_bytes={} managed_entry_cap={} exceeds_file_cap={} exceeds_entry_cap={}",
                armr_package::MANAGED_APK_BYTES,armr_package::MANAGED_APK_ENTRIES,
                inv.size_bytes as u64 > armr_package::MANAGED_APK_BYTES,inv.entries > armr_package::MANAGED_APK_ENTRIES);
        }
        println!("No members were extracted or executed; signature, framework support, and gameplay are unverified.");
        return Ok(());
    }
    println!(
        "arm64_modules={} examined={} max_per_module_mib=16 max_total_mib=48",
        inv.native_count,
        inv.modules.len()
    );
    if inv.kind != armr_package::ArchiveKind::Apk {
        println!(
            "nested_members=not_inspected select_a_direct_apk_for_native_or_managed_inspection"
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
    if inv.dex_only_candidate {
        match armr_dex::inspect_owned_layout(path) {
            Ok((class,methods))=>println!("managed_pilot=layout_candidate activity={class:?} checked_method_bodies={methods} runtime_types=unverified display=none"),
            Err(e)=>println!("managed_pilot=not_admitted reason={:?}",e.message),
        }
    } else {
        println!("managed_pilot=not_applicable scope=direct_dex_only_apk");
    }
    println!("Static report only. An external library may be supplied by Android or the runtime; filename presence does not establish symbols or versions. Dynamic loading, actual execution, device drivers, audio and Google services are not verified.");
    Ok(())
}
