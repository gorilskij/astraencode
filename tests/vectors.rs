//! Every test vector decodes to its text, and every text encodes to its stream.

#[test]
fn vectors() {
    let file = include_str!("vectors.txt");
    let mut text = None;
    let mut count = 0;
    for line in file.lines() {
        if let Some(t) = line.strip_prefix("T ") {
            text = Some(t);
        } else if let Some(b) = line.strip_prefix("B ") {
            let text = text.take().expect("a text before each stream");
            let bits: Vec<bool> = b.chars().map(|c| c == '1').collect();
            assert_eq!(astraencode::decode(&bits).as_deref(), Ok(text), "decoding the stream of {text:?}");
            assert_eq!(astraencode::encode(text), bits, "encoding {text:?}");
            count += 1;
        }
    }
    assert!(count > 50, "only {count} vectors");
}

#[test]
fn rejects_other_versions_and_garbage() {
    assert_eq!(astraencode::decode(&[true, false, true]), Err(astraencode::DecodeError::Version));
    assert_eq!(astraencode::decode(&[]), Err(astraencode::DecodeError::Version));
    // Random bits either decode to some text or are rejected; they never hang or panic.
    let mut x: u64 = 0x2545F4914F6CDD1D;
    for _ in 0..200 {
        let bits: Vec<bool> = [false, true].into_iter().chain((0..60).map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x & 1 == 1
        })).collect();
        let _ = astraencode::decode(&bits);
    }
}
