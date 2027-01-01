//! HMAC-SHA-1, for the codes of authenticator apps and for nothing else (SPEC.md section 14.14).
//!
//! SHA-1 is broken for whoever can choose two texts with the same digest. That does not help against HMAC, whose
//! key the attacker does not know, and the common apps read codes of no other kind. Everything else in Doom uses
//! SHA-256, and no program can reach this.

const BLOCK: usize = 64;
const DIGEST: usize = 20;

fn compress(state: &mut [u32; 5], block: &[u8; BLOCK]) {
    let mut w = [0u32; 80];
    for (word, bytes) in w.iter_mut().zip(block.chunks_exact(4)) {
        *word = bytes.iter().fold(0, |n, b| n << 8 | u32::from(*b));
    }
    for i in 16..80 {
        let before = |back: usize| w.get(i - back).copied().unwrap_or_default();
        let next = (before(3) ^ before(8) ^ before(14) ^ before(16)).rotate_left(1);
        w.get_mut(i).into_iter().for_each(|word| *word = next);
    }
    let [mut a, mut b, mut c, mut d, mut e] = *state;
    for (i, word) in w.iter().enumerate() {
        let (f, k) = match i {
            0..20 => (b & c | !b & d, 0x5a82_7999),
            20..40 => (b ^ c ^ d, 0x6ed9_eba1),
            40..60 => (b & c | b & d | c & d, 0x8f1b_bcdc),
            _ => (b ^ c ^ d, 0xca62_c1d6u32),
        };
        let next = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*word);
        (a, b, c, d, e) = (next, a, b.rotate_left(30), c, d);
    }
    for (s, new) in state.iter_mut().zip([a, b, c, d, e]) {
        *s = s.wrapping_add(new);
    }
}

fn sha1(parts: &[&[u8]]) -> [u8; DIGEST] {
    let mut state = [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476, 0xc3d2_e1f0];
    // Never more than a key or a digest, and a number.
    let mut text = parts.concat();
    let bits = (text.len() as u64).wrapping_mul(8);
    text.push(0x80);
    while text.len() % BLOCK != BLOCK - 8 {
        text.push(0);
    }
    text.extend(bits.to_be_bytes());
    for block in text.chunks_exact(BLOCK) {
        block.first_chunk().into_iter().for_each(|block| compress(&mut state, block));
    }
    let mut out = [0; DIGEST];
    for (to, from) in out.iter_mut().zip(state.iter().flat_map(|word| word.to_be_bytes())) {
        *to = from;
    }
    out
}

pub(crate) fn hmac(key: &[u8], text: &[u8]) -> [u8; DIGEST] {
    let mut block = [0u8; BLOCK];
    let digest;
    let short = if key.len() > BLOCK {
        digest = sha1(&[key]);
        digest.as_slice()
    } else {
        key
    };
    for (to, from) in block.iter_mut().zip(short) {
        *to = *from;
    }
    let inner = sha1(&[&block.map(|b| b ^ 0x36), text]);
    sha1(&[&block.map(|b| b ^ 0x5c), &inner])
}

#[cfg(test)]
mod tests {
    use super::*;
    use doom_code::hex;

    /// RFC 3174, section 7.3, and the two short ones that everybody knows.
    #[test]
    fn digests() {
        let million = "a".repeat(1_000_000);
        for (text, digest) in [
            ("", "da39a3ee5e6b4b0d3255bfef95601890afd80709"),
            ("abc", "a9993e364706816aba3e25717850c26c9cd0d89d"),
            (
                "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
                "84983e441c3bd26ebaae4aa1f95129e5e54670f1",
            ),
            (million.as_str(), "34aa973cd4c4daa4f61eeb2bdbad27316534016f"),
            (&"01234567".repeat(80), "dea356a2cddd90c7a7ecedc5ebb563934f460452"),
        ] {
            assert_eq!(hex(&sha1(&[text.as_bytes()])), digest);
        }
        // Around the length at which the padding needs a block of its own.
        for n in 50..70 {
            let text = vec![b'x'; n];
            let (a, b) = text.split_at(n / 2);
            assert_eq!(sha1(&[&text]), sha1(&[a, b]), "{n}");
        }
    }

    /// RFC 2202, section 3.
    #[test]
    fn keyed_digests() {
        let numbers: Vec<u8> = (1..=25).collect();
        for (key, text, digest) in [
            (vec![0x0b; 20], b"Hi There".to_vec(), "b617318655057264e28bc0b6fb378c8ef146be00"),
            (
                b"Jefe".to_vec(),
                b"what do ya want for nothing?".to_vec(),
                "effcdf6ae5eb2fa2d27416d5f184df9c259a7c79",
            ),
            (vec![0xaa; 20], vec![0xdd; 50], "125d7342b9ac11cd91a39af48aa17b4f63f175d3"),
            (numbers, vec![0xcd; 50], "4c9007f4026250c6bc8414f9bf50c86c2d7235da"),
            (vec![0x0c; 20], b"Test With Truncation".to_vec(), "4c1a03424b55e07fe7f27be1d58bb9324a9a5a04"),
            (
                vec![0xaa; 80],
                b"Test Using Larger Than Block-Size Key - Hash Key First".to_vec(),
                "aa4ae5e15272d00e95705637ce8a3b55ed402112",
            ),
            (
                vec![0xaa; 80],
                b"Test Using Larger Than Block-Size Key and Larger Than One Block-Size Data".to_vec(),
                "e8e99d0f45237d786d6bbaa7965c7808bbff1a91",
            ),
        ] {
            assert_eq!(hex(&hmac(&key, &text)), digest);
        }
    }
}
