use app::irc::codec::{CodecError, EncodingName, decode, encode, encode_line};

#[test]
fn utf8_round_trip() {
    let encoding = EncodingName::parse("utf-8").expect("utf-8");
    let text = "こんにちは Hello ｱｲ";
    let bytes = encode(encoding, text).expect("encoded");
    assert_eq!(decode(encoding, &bytes).expect("decoded"), text);
}

#[test]
fn iso2022jp_decodes_mixed_japanese_and_ascii() {
    let encoding = EncodingName::parse("iso-2022-jp").expect("iso-2022-jp");
    let bytes = b"\x1b$B$3$s$K$A$O\x1b(BHello";

    assert_eq!(decode(encoding, bytes).expect("decoded"), "こんにちはHello");
}

#[test]
fn iso2022jp_decodes_halfwidth_katakana() {
    let encoding = EncodingName::parse("iso-2022-jp").expect("iso-2022-jp");
    let bytes = b"\x1b(I\x31\x32\x1b(B";

    assert_eq!(decode(encoding, bytes).expect("decoded"), "ｱｲ");
}

#[test]
fn iso2022jp_rejects_eight_bit_katakana_bytes() {
    let encoding = EncodingName::parse("iso-2022-jp").expect("iso-2022-jp");

    assert!(matches!(
        decode(encoding, b"\x1b(I\xB0\xB1\x1b(B"),
        Err(CodecError::Decode { .. })
    ));
}

#[test]
fn iso2022jp_encodes_japanese_text() {
    let encoding = EncodingName::parse("iso-2022-jp").expect("iso-2022-jp");
    let bytes = encode(encoding, "日本語").expect("encoded");
    let line = encode_line(encoding, "PRIVMSG #rust :日本語").expect("line");

    assert!(bytes.starts_with(b"\x1b$"));
    assert!(line.ends_with(b"\r\n"));
    assert_eq!(
        decode(encoding, &line[..line.len() - 2]).expect("decoded"),
        "PRIVMSG #rust :日本語"
    );
}

#[test]
fn malformed_input_is_an_error_and_never_replaced() {
    let utf8 = EncodingName::parse("utf-8").expect("utf-8");
    assert!(matches!(
        decode(utf8, &[0xff, 0xfe]),
        Err(CodecError::Decode { .. })
    ));

    let jis = EncodingName::parse("iso-2022-jp").expect("iso-2022-jp");
    match decode(jis, b"\x1b$B\x80\x80") {
        Err(CodecError::Decode { .. }) => {}
        Ok(text) => assert!(!text.contains('\u{fffd}')),
        Err(other) => panic!("unexpected error: {other}"),
    }
}

#[test]
fn unmappable_character_aborts_encode() {
    let encoding = EncodingName::parse("iso-2022-jp").expect("iso-2022-jp");
    let result = encode(encoding, "ok \u{1f600}");

    assert!(matches!(result, Err(CodecError::Encode { .. })));
}

#[test]
fn unknown_encoding_names_are_rejected() {
    assert!(matches!(
        EncodingName::parse("shift-jis"),
        Err(CodecError::UnknownEncoding(_))
    ));
}

#[test]
fn fullwidth_space_only_message_survives_codec() {
    let encoding = EncodingName::parse("iso-2022-jp").expect("iso-2022-jp");
    let bytes = encode(encoding, "\u{3000}").expect("encoded");

    assert_eq!(decode(encoding, &bytes).expect("decoded"), "\u{3000}");
}
