use aws_lc_rs::encoding::AsBigEndian;
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use crate::config::push::PushConfig;

/// VAPID (RFC 8292) signing material: an EC P-256 key pair and the subject claim.
#[derive(Clone)]
pub struct VapidKeys {
    private_key_bytes: Vec<u8>,
    public_key_bytes: Vec<u8>,
    subject: String,
    public_key_b64: String,
}

#[derive(Debug, thiserror::Error)]
pub enum VapidError {
    #[error("VAPID keys are not configured")]
    NotConfigured,
    #[error("VAPID public key is invalid: {0}")]
    InvalidPublicKey(String),
    #[error("VAPID private key is invalid: {0}")]
    InvalidPrivateKey(String),
    #[error("VAPID signing failed: {0}")]
    Sign(String),
}

impl VapidKeys {
    /// Builds the signing material from the `VAPID_PUBLIC_KEY` / `VAPID_PRIVATE_KEY` env values.
    /// The public key is an uncompressed P-256 point (65 bytes, base64url) and the private key a
    /// 32-byte scalar (base64url) or a PKCS#8/SEC1 document.
    pub fn from_config(config: &PushConfig) -> Result<Self, VapidError> {
        let public = config
            .public_key
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or(VapidError::NotConfigured)?;
        let private = config
            .private_key
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or(VapidError::NotConfigured)?;

        let public_bytes = decode_b64(public)
            .ok_or_else(|| VapidError::InvalidPublicKey("not valid base64url".to_owned()))?;
        if public_bytes.len() != 65 || public_bytes[0] != 0x04 {
            return Err(VapidError::InvalidPublicKey(
                "expected a 65-byte uncompressed P-256 point".to_owned(),
            ));
        }

        let private_bytes = decode_b64(private)
            .ok_or_else(|| VapidError::InvalidPrivateKey("not valid base64url".to_owned()))?;

        let parsed = parse_key_pair(&private_bytes, &public_bytes)
            .map_err(|error| VapidError::InvalidPrivateKey(error.to_owned()))?;

        let public_slice: &[u8] = parsed.public_key().as_ref();
        let derived_public = public_slice.to_vec();

        Ok(Self {
            private_key_bytes: private_bytes,
            public_key_bytes: derived_public,
            subject: config.subject.clone(),
            public_key_b64: URL_SAFE_NO_PAD.encode(&public_bytes),
        })
    }

    /// Generates a fresh key pair as base64url strings suitable for the env variables.
    pub fn generate() -> Result<(String, String), VapidError> {
        let pair = EcdsaKeyPair::generate(&ECDSA_P256_SHA256_FIXED_SIGNING)
            .map_err(|error| VapidError::Sign(error.to_string()))?;
        let raw = pair
            .private_key()
            .as_be_bytes()
            .map_err(|error| VapidError::Sign(error.to_string()))?;
        let raw_bytes: &[u8] = raw.as_ref();
        let public_bytes: &[u8] = pair.public_key().as_ref();

        Ok((URL_SAFE_NO_PAD.encode(public_bytes), URL_SAFE_NO_PAD.encode(raw_bytes)))
    }

    pub fn public_key_b64(&self) -> &str {
        &self.public_key_b64
    }

    pub fn subject(&self) -> &str {
        &self.subject
    }

    pub fn public_key_bytes(&self) -> &[u8] {
        &self.public_key_bytes
    }

    /// Builds a signed VAPID JWT (ES256) for the given push-service audience.
    pub fn jwt(&self, audience: &str, now_unix: i64, exp_unix: i64) -> Result<String, VapidError> {
        let header = URL_SAFE_NO_PAD.encode(b"{\"typ\":\"JWT\",\"alg\":\"ES256\"}");
        let claims = serde_json::json!({
            "aud": audience,
            "exp": exp_unix,
            "iat": now_unix,
            "sub": self.subject,
        });
        let payload = URL_SAFE_NO_PAD.encode(claims.to_string());
        let signing_input = format!("{header}.{payload}");

        let key_pair = parse_key_pair(&self.private_key_bytes, &self.public_key_bytes)
            .map_err(|error| VapidError::Sign(error.to_owned()))?;

        let rng = SystemRandom::new();
        let signature = key_pair
            .sign(&rng, signing_input.as_bytes())
            .map_err(|error| VapidError::Sign(error.to_string()))?;
        let signature_bytes: &[u8] = signature.as_ref();
        let signature_b64 = URL_SAFE_NO_PAD.encode(signature_bytes);

        Ok(format!("{signing_input}.{signature_b64}"))
    }
}

fn parse_key_pair(
    private_bytes: &[u8],
    public_bytes: &[u8],
) -> Result<EcdsaKeyPair, &'static str> {
    EcdsaKeyPair::from_private_key_and_public_key(
        &ECDSA_P256_SHA256_FIXED_SIGNING,
        private_bytes,
        public_bytes,
    )
    .or_else(|_| EcdsaKeyPair::from_private_key_der(&ECDSA_P256_SHA256_FIXED_SIGNING, private_bytes))
    .map_err(|_| "not a valid P-256 key pair")
}

fn decode_b64(value: &str) -> Option<Vec<u8>> {
    if let Ok(decoded) = URL_SAFE_NO_PAD.decode(value.as_bytes()) {
        return Some(decoded);
    }
    if let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(value.as_bytes()) {
        return Some(decoded);
    }
    base64::engine::general_purpose::URL_SAFE.decode(value.as_bytes()).ok()
}

/// The audience (`aud`) of a push subscription is the origin of its endpoint URL.
pub fn audience_of(endpoint: &str) -> Option<String> {
    let parsed = url::Url::parse(endpoint).ok()?;
    let host = parsed.host_str()?;
    let port = parsed.port().map(|port| format!(":{port}")).unwrap_or_default();

    Some(format!("{}://{host}{port}", parsed.scheme()))
}
