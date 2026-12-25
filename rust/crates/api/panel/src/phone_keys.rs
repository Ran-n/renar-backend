/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:57:56.523455
+ Revised: 	2026/12/25 17:57:56.523455
*/

//! The key of a paired phone: P-256, made in the phone and never out of it. It signs with it what
//! the server asks, so nothing that opens the panel is ever stored there.

use data_encoding::BASE64URL_NOPAD;
use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature, VerifyingKey};
use p256::pkcs8::DecodePublicKey;

const PREFIX: &str = "renar-admin-phone";

/// Bytes a phone sent as text.
pub fn bytes(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=');
    BASE64URL_NOPAD.decode(text.as_bytes()).ok()
}

/// Whether these bytes (DER) are a key a phone can sign with.
pub fn is_key(der: &[u8]) -> bool {
    VerifyingKey::from_public_key_der(der).is_ok()
}

/// What a phone signs. The host is in it, so another server can't pass this one's challenge on.
fn signed_text((host, phone_id): (&str, i32), challenge: &str) -> Vec<u8> {
    [PREFIX, host, &phone_id.to_string(), challenge]
        .join("\0")
        .into_bytes()
}

/// Whether the key signed this challenge, for this host and this phone.
pub fn has_signed(
    key: &[u8],
    (host, phone_id): (&str, i32),
    challenge: &str,
    signature: &[u8],
) -> bool {
    let key = VerifyingKey::from_public_key_der(key);
    let signature = Signature::from_der(signature);
    let (Ok(key), Ok(signature)) = (key, signature) else {
        return false;
    };
    let text = signed_text((host, phone_id), challenge);
    key.verify(&text, &signature).is_ok()
}

#[cfg(test)]
mod tests {
    use p256::ecdsa::SigningKey;
    use p256::ecdsa::signature::Signer;
    use p256::pkcs8::EncodePublicKey;

    use super::*;

    fn phone() -> (SigningKey, Vec<u8>) {
        let key = SigningKey::from_slice(&[7; 32]).expect("a made-up key");
        let der = key.verifying_key().to_public_key_der().expect("its form");
        (key, der.as_bytes().to_vec())
    }

    #[test]
    fn only_the_phones_own_signature_of_the_whole_text_passes() {
        let (key, der) = phone();
        let text = b"renar-admin-phone\0panel.example.com:8443\x007\0a challenge";
        let signature: Signature = key.sign(text);
        let signature = signature.to_der().as_bytes().to_vec();
        let host = "panel.example.com:8443";
        let signed = |whom, challenge| has_signed(&der, whom, challenge, &signature);
        assert!(signed((host, 7), "a challenge"));
        assert!(!signed(("evil.example.com", 7), "a challenge"));
        assert!(!signed((host, 8), "a challenge"));
        assert!(!signed((host, 7), "another"));
        assert!(!has_signed(&der, (host, 7), "a challenge", b"no signature"));
        assert!(!has_signed(b"no key", (host, 7), "a challenge", &signature));
        let other = SigningKey::from_slice(&[8; 32]).expect("a made-up key");
        let other = other.verifying_key().to_public_key_der().expect("its form");
        assert!(!has_signed(
            other.as_bytes(),
            (host, 7),
            "a challenge",
            &signature
        ));
    }

    #[test]
    fn only_keys_of_this_kind_are_keys() {
        let (_, der) = phone();
        assert!(is_key(&der) && !is_key(b"") && !is_key(&der[1..]));
        let mut off_the_curve = der;
        if let Some(last) = off_the_curve.last_mut() {
            *last ^= 1;
        }
        assert!(!is_key(&off_the_curve));
    }

    #[test]
    fn text_is_read_with_and_without_its_filling() {
        assert_eq!(bytes("_-8"), Some(vec![0xff, 0xef]));
        assert_eq!(bytes("_-8="), Some(vec![0xff, 0xef]));
        assert_eq!(bytes("no text!"), None);
    }
}
