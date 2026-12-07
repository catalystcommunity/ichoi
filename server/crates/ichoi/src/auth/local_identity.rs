//! Read stored local-RP keys. The v0.16.7 SDK used text for suites and times.
//! Keep the original bundle on disk so a rollback can still read it.

use anyhow::{ensure, Context};
use liblinkkeys::{
    crypto::{self, AeadSuite, SigningAlgorithm},
    generated::decode_signed_local_rp_descriptor,
    local_rp,
    timestamp::{now_whole_seconds, parse_rfc3339, whole_seconds},
};
use linkkeys_local_rp::{local_rp_identity_from_bytes, LocalRpKeyMaterial};
use serde::Deserialize;

#[derive(Deserialize)]
struct LegacyDescriptor {
    app_name: String,
    local_domain_hint: Option<String>,
    signing_public_key: [u8; 32],
    encryption_public_key: [u8; 32],
    fingerprint: String,
    supported_suites: Vec<String>,
    created_at: String,
    expires_at: String,
}

pub(super) fn decode(bundle: &[u8]) -> anyhow::Result<LocalRpKeyMaterial> {
    if let Ok(identity) = local_rp_identity_from_bytes(bundle) {
        return Ok(identity);
    }
    // The SDK kept the LKI1 header and both private keys at the same offsets.
    let (header, body) = bundle
        .split_at_checked(72)
        .context("short local RP bundle")?;
    ensure!(&header[..4] == b"LKI1", "unknown local RP bundle");
    ensure!(
        u32::from_be_bytes(header[68..72].try_into()?) as usize == body.len(),
        "invalid local RP descriptor length"
    );
    let signed = decode_signed_local_rp_descriptor(body)?;
    let legacy: LegacyDescriptor = ciborium::from_reader(signed.descriptor.as_slice())?;
    let signed_input =
        local_rp::envelope_signature_input(local_rp::CTX_LOCAL_RP_DESCRIPTOR, &signed.descriptor);
    crypto::verify_with_algorithm(
        SigningAlgorithm::Ed25519,
        &signed_input,
        &signed.signature,
        &legacy.signing_public_key,
    )?;

    let suites = legacy
        .supported_suites
        .iter()
        .map(|name| {
            AeadSuite::all_supported()
                .into_iter()
                .find(|suite| suite.kdf_label() == name)
                .with_context(|| format!("unknown local RP suite {name}"))
        })
        .collect::<anyhow::Result<_>>()?;
    let descriptor = local_rp::build_local_rp_descriptor(
        &legacy.app_name,
        legacy.local_domain_hint.as_deref(),
        &legacy.signing_public_key,
        &legacy.encryption_public_key,
        suites,
        whole_seconds(parse_rfc3339(&legacy.created_at)?),
        whole_seconds(parse_rfc3339(&legacy.expires_at)?),
    );
    ensure!(
        descriptor.fingerprint == legacy.fingerprint,
        "local RP fingerprint mismatch"
    );
    let signing_private_key: [u8; 32] = header[4..36].try_into()?;
    let descriptor = local_rp::sign_local_rp_descriptor(&descriptor, &signing_private_key)?;
    local_rp::verify_local_rp_descriptor(&descriptor, now_whole_seconds(), 0)?;
    Ok(LocalRpKeyMaterial {
        signing_private_key,
        encryption_private_key: header[36..68].try_into()?,
        signing_public_key: legacy.signing_public_key,
        encryption_public_key: legacy.encryption_public_key,
        descriptor,
        fingerprint: legacy.fingerprint,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ciborium::{cbor, Value};
    use liblinkkeys::{generated, timestamp::Rfc3339};
    use linkkeys_local_rp::{generate_local_rp_identity, GenerateLocalRpIdentityConfig};

    #[test]
    fn reads_the_signed_text_descriptor_with_the_original_keys() {
        let now = now_whole_seconds();
        let keys =
            generate_local_rp_identity(GenerateLocalRpIdentityConfig::new("Ichoi", now)).unwrap();
        let original = generated::decode_local_rp_descriptor(&keys.descriptor.descriptor).unwrap();
        let old = cbor!({
            "app_name" => "Ichoi",
            "created_at" => original.created_at.to_rfc3339(),
            "expires_at" => original.expires_at.to_rfc3339(),
            "fingerprint" => keys.fingerprint.clone(),
            "supported_suites" => ["aes-256-gcm", "chacha20-poly1305"],
            "signing_public_key" => Value::Bytes(keys.signing_public_key.to_vec()),
            "encryption_public_key" => Value::Bytes(keys.encryption_public_key.to_vec())
        })
        .unwrap();
        let mut descriptor = vec![];
        ciborium::into_writer(&old, &mut descriptor).unwrap();
        let input =
            local_rp::envelope_signature_input(local_rp::CTX_LOCAL_RP_DESCRIPTOR, &descriptor);
        let signature = crypto::sign_with_algorithm(
            SigningAlgorithm::Ed25519,
            &input,
            &keys.signing_private_key,
        )
        .unwrap();
        let body =
            generated::encode_signed_local_rp_descriptor(&generated::SignedLocalRpDescriptor {
                descriptor,
                signature,
            })
            .unwrap();
        let mut bundle = b"LKI1".to_vec();
        bundle.extend(keys.signing_private_key);
        bundle.extend(keys.encryption_private_key);
        bundle.extend((body.len() as u32).to_be_bytes());
        bundle.extend(body);
        assert!(local_rp_identity_from_bytes(&bundle).is_err());
        let restored = decode(&bundle).unwrap();
        assert_eq!(restored.fingerprint, keys.fingerprint);
        assert_eq!(restored.signing_private_key, keys.signing_private_key);
        assert_eq!(restored.encryption_private_key, keys.encryption_private_key);
        assert_eq!(restored.descriptor, keys.descriptor);
        *bundle.last_mut().unwrap() ^= 1;
        assert!(decode(&bundle).is_err());
    }
}
