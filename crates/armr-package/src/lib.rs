//! Read-only inspection of locally supplied packages and profiles.
//! Import is intentionally separate from inspection: no APK code is loaded here.
#![forbid(unsafe_code)]
mod archive;
mod asset_index;
mod virtual_asset_index;
pub use asset_index::{
    reserved_asset_index_path, AssetIndex, AssetIndexBuilder, StoredAsset, ASSET_INDEX_CAP,
    ASSET_INDEX_NAME,
};
pub use virtual_asset_index::{
    VirtualAssetEntry, VirtualAssetIndex, VIRTUAL_ASSET_DATA_NAME, VIRTUAL_ASSET_INDEX_NAME,
    VIRTUAL_ASSET_MEMBER_CAP,
};
mod compat;
pub use compat::{inspect_compat, CompatInspection};
mod profile;
mod profile_edit;
pub use archive::{inspect, is_dex_file_name, Abi, ArchiveInfo, ArchiveKind, InspectionLimits};
pub use profile::{
    find_library_root, launch_directory, load_launch_profile, load_profile, parse_render_timeout,
    relative_path_safe, resolve_inside, valid_render_timeout, GameDriver, GameProfile,
    ImportExtract,
};
pub use profile_edit::copy_edit_profile;

#[cfg(feature = "import-apk")]
mod stage;
#[cfg(feature = "import-apk")]
pub use stage::{manifest_from_apk, stage_apk, stage_virtual_native_payload, StageReceipt};
#[cfg(feature = "import-apk")]
mod universal;
#[cfg(feature = "import-apk")]
pub use universal::stage_universal_apk;
#[cfg(feature = "import-apk")]
mod preflight;
#[cfg(feature = "import-apk")]
pub use preflight::{
    inspect_apk_preflight, inspect_native_virtual_preflight, ApkCodeKind, ApkPreflight,
    MetadataCheck,
};

mod manifest;
pub use manifest::{
    parse_binary_manifest, read_text_layout, read_weighted_layout, AndroidTextLayout, ManifestInfo,
    MetadataReference, NativeActivityInfo, NativeActivityRoute, WeightedChild, WeightedLayout,
};
mod native_activity;
pub use native_activity::validate_native_activity_payload;

mod resources;
pub use resources::{
    parse_package_resources, parse_string_resources, PackageResources, ResourceLocale,
    ResourceText, StringResources, MAX_RESOURCE_TABLE,
};

#[cfg(feature = "import-apk")]
mod dex_admission;
#[cfg(feature = "import-apk")]
pub use dex_admission::inspect_dex_admission;
#[cfg(feature = "import-apk")]
mod dex_metadata;
#[cfg(feature = "import-apk")]
pub use dex_metadata::{
    activity_lifecycle_phase, exact_owned_instance_native, managed_call_signature,
    managed_class_initializer_opcode, managed_object_constructor_plan,
    managed_program_parts_with_native_jint, ordinary_call_signature,
    ordinary_initializer_composition_opcode, owned_instance_signature, parse_dex_metadata,
    verify_managed_activity_layer_constructor, verify_managed_object_constructor, DexClass,
    DexField, DexMetadata, DexMethod, ManagedActivityBase, ManagedBody, ManagedCallSignature,
    ManagedConstructorChild, ManagedConstructorPlan, ManagedFamilyCall, ManagedFamilyDispatch,
    ManagedFamilyTarget, ManagedField, ManagedFieldKind, ManagedInterfaceTargets,
    ManagedObjectClass, ManagedObjectField, ManagedObjectMethod, ManagedObjectNativeMethod,
    ManagedObjectType, ManagedOrdinaryVirtual, ManagedProgram, ManagedRef, ManagedStaticSlot,
    DEX_METADATA_FILES, DEX_METADATA_FILE_CAP, DEX_METADATA_TOTAL_CAP,
};

#[cfg(feature = "import-apk")]
mod managed_opcodes;
#[cfg(feature = "import-apk")]
pub use managed_opcodes::{managed_instruction_width, managed_item_span};

#[cfg(feature = "import-apk")]
mod managed_apk;
#[cfg(feature = "import-apk")]
pub use managed_apk::{
    owned_instance_catalog_export_addresses, owned_managed_activity,
    owned_managed_activity_for_package, owned_mixed_activity_auto_for_package,
    owned_mixed_activity_for_package, owned_static_jint_export, owned_static_jint_export_addresses,
    owned_static_jint_graph_export_addresses, owned_static_primitive_catalog_export_addresses,
    owned_static_primitive_catalog_graph_export_addresses, owned_static_primitive_export_addresses,
    owned_static_primitive_graph_export_addresses,
    owned_static_primitive_multi_graph_export_addresses, OwnedMixedActivity,
    OwnedStaticJintExportError, MANAGED_APK_ADVERTISED_BYTES, MANAGED_APK_ARCHIVE_BYTES,
    MANAGED_APK_ARCHIVE_ENTRIES, MANAGED_APK_BYTES, MANAGED_APK_CENTRAL_BYTES, MANAGED_APK_ENTRIES,
    OWNED_STATIC_JINT_MAX_LIBRARIES, OWNED_STATIC_JINT_MAX_METHODS,
};

#[cfg(feature = "import-apk")]
mod static_primitive;
#[cfg(feature = "import-apk")]
pub use static_primitive::{
    static_primitive_signature, StaticPrimitiveSignature, StaticPrimitiveType, StaticPrimitiveValue,
};

#[cfg(feature = "import-apk")]
mod native_inventory;
#[cfg(feature = "import-apk")]
pub use native_inventory::{
    inspect_native_inventory, NativeInventory, NativeInventoryItem, NativeMetadata,
    NATIVE_INVENTORY_MEMBER_MIB, NATIVE_INVENTORY_TOTAL_MIB,
};
