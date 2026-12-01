//! Decodes two tiny clips made by ffmpeg's libvpx encoders (64 by 36,
//! five frames of its test pattern), in IVF: a 32-byte header, then each
//! frame's size and time before its bytes.

use flaq_vpx::{Codec, Decoder};

fn frames(ivf: &[u8]) -> Vec<&[u8]> {
    let (mut out, mut at) = (Vec::new(), 32);
    while at + 12 <= ivf.len() {
        let n = u32::from_le_bytes(ivf[at..at + 4].try_into().unwrap()) as usize;
        out.push(&ivf[at + 12..at + 12 + n]);
        at += 12 + n;
    }
    out
}

fn decodes(codec: Codec, ivf: &[u8]) {
    let mut decoder = Decoder::new(codec, 2).expect("the decoder opens");
    let mut pictures = 0;
    for frame in frames(ivf) {
        assert!(decoder.decode(frame), "{codec:?} decodes");
        while let Some(p) = decoder.picture() {
            assert_eq!((p.width, p.height), (64, 36));
            let row = &p.planes[0][..p.width];
            assert!(row.iter().any(|y| *y != row[0]), "a pattern, not a flat picture");
            pictures += 1;
        }
    }
    assert_eq!(pictures, 5);
    assert!(!decoder.decode(b"not a frame") || decoder.picture().is_none());
}

#[test]
fn vp8() {
    decodes(Codec::Vp8, include_bytes!("tiny-vp8.ivf"));
}

#[test]
fn vp9() {
    decodes(Codec::Vp9, include_bytes!("tiny-vp9.ivf"));
}
