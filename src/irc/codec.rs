use encoding_rs::{EncoderResult, Encoding, ISO_2022_JP, UTF_8};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodingName {
    Utf8,
    Iso2022Jp,
}

impl EncodingName {
    pub fn parse(raw: &str) -> Result<Self, CodecError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "utf-8" | "utf8" => Ok(Self::Utf8),
            "iso-2022-jp" | "iso2022jp" => Ok(Self::Iso2022Jp),
            _ => Err(CodecError::UnknownEncoding(raw.to_owned())),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Utf8 => "utf-8",
            Self::Iso2022Jp => "iso-2022-jp",
        }
    }

    fn encoding(&self) -> &'static Encoding {
        match self {
            Self::Utf8 => UTF_8,
            Self::Iso2022Jp => ISO_2022_JP,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CodecError {
    #[error("unknown encoding `{0}`")]
    UnknownEncoding(String),
    #[error("failed to decode bytes as {encoding}")]
    Decode { encoding: &'static str },
    #[error("failed to encode text as {encoding}: unmappable character U+{codepoint:04X}")]
    Encode {
        encoding: &'static str,
        codepoint: u32,
    },
}

/// Decodes raw IRC bytes with the network's encoding. Malformed input is an error; no U+FFFD
/// replacement character is ever inserted (FR-011).
pub fn decode(encoding: EncodingName, bytes: &[u8]) -> Result<String, CodecError> {
    match encoding {
        EncodingName::Utf8 => std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|_| CodecError::Decode {
                encoding: encoding.as_str(),
            }),
        EncodingName::Iso2022Jp => encoding
            .encoding()
            .decode_without_bom_handling_and_without_replacement(bytes)
            .map(|decoded| decoded.into_owned())
            .ok_or(CodecError::Decode {
                encoding: encoding.as_str(),
            }),
    }
}

/// Encodes text with the network's encoding. Any unmappable character fails the whole encode so
/// the caller aborts the send (FR-011).
pub fn encode(encoding: EncodingName, text: &str) -> Result<Vec<u8>, CodecError> {
    match encoding {
        EncodingName::Utf8 => Ok(text.as_bytes().to_vec()),
        EncodingName::Iso2022Jp => {
            let mut encoder = ISO_2022_JP.new_encoder();
            let mut out: Vec<u8> = Vec::with_capacity(text.len() + 8);
            let mut rest = text;

            loop {
                let reserve = encoder
                    .max_buffer_length_from_utf8_without_replacement(rest.len())
                    .unwrap_or(rest.len() + 16)
                    .max(8);
                out.reserve(reserve);
                let (result, read) = encoder.encode_from_utf8_to_vec_without_replacement(rest, &mut out, true);
                rest = &rest[read..];

                match result {
                    EncoderResult::InputEmpty => break,
                    EncoderResult::OutputFull => continue,
                    EncoderResult::Unmappable(character) => {
                        return Err(CodecError::Encode {
                            encoding: encoding.as_str(),
                            codepoint: character as u32,
                        });
                    }
                }
            }

            Ok(out)
        }
    }
}

pub fn encode_line(encoding: EncodingName, text: &str) -> Result<Vec<u8>, CodecError> {
    let mut bytes = encode(encoding, text)?;
    bytes.extend_from_slice(b"\r\n");

    Ok(bytes)
}
