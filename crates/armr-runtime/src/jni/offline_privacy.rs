//! Scalar privacy defaults for a host with no external provider.
//! An unknown choice is never permission to request ads or track a user.

const CONSENT: &str = "com/google/android/ump/ConsentInformation";
const AD_INFO: &str = "com/google/android/gms/ads/identifier/AdvertisingIdClient$Info";
const WRAPPER: &str = "com/king/usdk/adinfo/AdvertisingId$AdvertisingInfo";

pub(super) fn method(class: &str, name: &str, signature: &str) -> Option<u32> {
    match (class, name, signature) {
        (CONSENT, "getConsentStatus", "()I") => Some(0), // ConsentStatus.UNKNOWN
        (CONSENT, "canRequestAds" | "isConsentFormAvailable", "()Z") => Some(0),
        (AD_INFO | WRAPPER, "isLimitAdTrackingEnabled", "()Z") => Some(1),
        (WRAPPER, "isValid", "()Z") => Some(0),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn absence_never_implies_permission_or_identity() {
        for (class, name, signature, expected) in [
            (CONSENT, "getConsentStatus", "()I", 0),
            (CONSENT, "canRequestAds", "()Z", 0),
            (CONSENT, "isConsentFormAvailable", "()Z", 0),
            (AD_INFO, "isLimitAdTrackingEnabled", "()Z", 1),
            (WRAPPER, "isLimitAdTrackingEnabled", "()Z", 1),
            (WRAPPER, "isValid", "()Z", 0),
        ] {
            assert_eq!(method(class, name, signature), Some(expected));
            assert_eq!(method("example/Unrelated", name, signature), None);
            assert_eq!(method(class, name, "(I)Z"), None);
        }
        assert_eq!(
            method(CONSENT, "getPrivacyOptionsRequirementStatus", "()I"),
            None
        );
        assert_eq!(method(AD_INFO, "isValid", "()Z"), None);
    }
}
