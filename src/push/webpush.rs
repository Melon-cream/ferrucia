use aws_lc_rs::aead::{AES_128_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use aws_lc_rs::agreement::{self, ECDH_P256, PrivateKey as AgreementPrivateKey, UnparsedPublicKey};
use aws_lc_rs::hkdf::{HKDF_SHA256, KeyType, Salt};
use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

const RECORD_SIZE: u32 = 4096;
const CEK_INFO: &[u8] = b"Content-Encoding: aes128gcm\0";
const NONCE_INFO: &[u8] = b"Content-Encoding: nonce\0";

#[derive(Debug, thiserror::Error)]
pub enum PushCryptoError {
    #[error("the subscription key is invalid: {0}")]
    InvalidKey(String),
    #[error("encryption failed: {0}")]
    Encrypt(String),
    #[error("randomness failed: {0}")]
    Random(String),
}

/// Encrypts a push payload with RFC 8291 (`aes128gcm` content coding) using the subscription's
/// `p256dh` (uncompressed P-256 point, base64url) and `auth` secret (16 bytes, base64url).
///
/// Returns the complete request body (86-byte header followed by the encrypted record).
pub fn encrypt_payload(
    p256dh: &str,
    auth_secret: &str,
    plaintext: &[u8],
) -> Result<Vec<u8>, PushCryptoError> {
    let rng = SystemRandom::new();
    let as_private = AgreementPrivateKey::generate(&ECDH_P256)
        .map_err(|error| PushCryptoError::Random(error.to_string()))?;
    let mut salt = [0u8; 16];
    rng.fill(&mut salt)
        .map_err(|error| PushCryptoError::Random(error.to_string()))?;

    encrypt_payload_with(p256dh, auth_secret, plaintext, &as_private, &salt)
}

/// Same as [`encrypt_payload`], with the ephemeral key and salt supplied by the caller.
pub fn encrypt_payload_with(
    p256dh: &str,
    auth_secret: &str,
    plaintext: &[u8],
    as_private: &AgreementPrivateKey,
    salt: &[u8; 16],
) -> Result<Vec<u8>, PushCryptoError> {
    let ua_public = URL_SAFE_NO_PAD
        .decode(p256dh.as_bytes())
        .map_err(|error| PushCryptoError::InvalidKey(error.to_string()))?;
    let auth = URL_SAFE_NO_PAD
        .decode(auth_secret.as_bytes())
        .map_err(|error| PushCryptoError::InvalidKey(error.to_string()))?;
    if ua_public.len() != 65 || ua_public[0] != 0x04 {
        return Err(PushCryptoError::InvalidKey(
            "p256dh must be a 65-byte uncompressed P-256 point".to_owned(),
        ));
    }
    if auth.len() != 16 {
        return Err(PushCryptoError::InvalidKey("auth must be 16 bytes".to_owned()));
    }

    let as_public = as_private
        .compute_public_key()
        .map_err(|error| PushCryptoError::Encrypt(error.to_string()))?;
    let as_public_slice: &[u8] = as_public.as_ref();
    let as_public_bytes = as_public_slice.to_vec();

    let peer = UnparsedPublicKey::new(&ECDH_P256, &ua_public);
    let shared_secret = agreement::agree(
        as_private,
        peer,
        PushCryptoError::InvalidKey("ECDH failed".to_owned()),
        |secret| Ok::<Vec<u8>, PushCryptoError>(secret.to_vec()),
    )?;

    // RFC 8291 section 3.3: IKM = HKDF-Expand(HKDF-Extract(auth_secret, ecdh_secret), key_info)
    let mut key_info = Vec::with_capacity(16 + 65 + 65);
    key_info.extend_from_slice(b"WebPush: info\0");
    key_info.extend_from_slice(&ua_public);
    key_info.extend_from_slice(&as_public_bytes);

    let prk_key = Salt::new(HKDF_SHA256, auth.as_slice()).extract(&shared_secret);
    let key_info_slices: [&[u8]; 1] = [key_info.as_slice()];
    let ikm = prk_key
        .expand(&key_info_slices, KeyLen(32))
        .map_err(|error| PushCryptoError::Encrypt(error.to_string()))?;
    let mut ikm_bytes = [0u8; 32];
    ikm.fill(&mut ikm_bytes)
        .map_err(|error| PushCryptoError::Encrypt(error.to_string()))?;

    // RFC 8188 sections 2.2 and 2.3: PRK = HKDF-Extract(salt, IKM); CEK and NONCE use the
    // "Content-Encoding: aes128gcm" / "Content-Encoding: nonce" info strings. The record sequence
    // number is zero for the single record sent here.
    let prk = Salt::new(HKDF_SHA256, salt).extract(&ikm_bytes);

    let cek_infos: [&[u8]; 1] = [CEK_INFO];
    let cek_okm = prk
        .expand(&cek_infos, KeyLen(16))
        .map_err(|error| PushCryptoError::Encrypt(error.to_string()))?;
    let mut cek = [0u8; 16];
    cek_okm
        .fill(&mut cek)
        .map_err(|error| PushCryptoError::Encrypt(error.to_string()))?;
    let nonce_infos: [&[u8]; 1] = [NONCE_INFO];
    let nonce_okm = prk
        .expand(&nonce_infos, KeyLen(12))
        .map_err(|error| PushCryptoError::Encrypt(error.to_string()))?;
    let mut nonce_bytes = [0u8; 12];
    nonce_okm
        .fill(&mut nonce_bytes)
        .map_err(|error| PushCryptoError::Encrypt(error.to_string()))?;

    let unbound = UnboundKey::new(&AES_128_GCM, &cek)
        .map_err(|error| PushCryptoError::Encrypt(error.to_string()))?;
    let key = LessSafeKey::new(unbound);

    // aes128gcm record: plaintext || 0x02 (last record marker), then the 16-byte tag.
    let mut record = Vec::with_capacity(plaintext.len() + 1 + 16);
    record.extend_from_slice(plaintext);
    record.push(0x02);
    key.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce_bytes),
        Aad::empty(),
        &mut record,
    )
    .map_err(|error| PushCryptoError::Encrypt(error.to_string()))?;

    // Header: salt(16) || rs(4) || idlen(1) || keyid(65)
    let mut body = Vec::with_capacity(16 + 4 + 1 + 65 + record.len());
    body.extend_from_slice(salt);
    body.extend_from_slice(&RECORD_SIZE.to_be_bytes());
    body.push(as_public_bytes.len() as u8);
    body.extend_from_slice(&as_public_bytes);
    body.extend_from_slice(&record);

    Ok(body)
}

struct KeyLen(usize);

impl KeyType for KeyLen {
    fn len(&self) -> usize {
        self.0
    }
}
