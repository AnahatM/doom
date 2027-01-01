//! A QR code (ISO/IEC 18004) as an SVG picture, for the address that an authenticator app reads. Bytes, the
//! lowest level of correction, and versions 1 to 10, which is all that such an address needs.

/// For each version: code words of correction in one block, and the code words of data in each block. A screen
/// needs little correction, and a smaller picture is easier to read.
const BLOCKS: [(usize, &[usize]); 10] = [
    (7, &[19]),
    (10, &[34]),
    (15, &[55]),
    (20, &[80]),
    (26, &[108]),
    (18, &[68, 68]),
    (20, &[78, 78]),
    (24, &[97, 97]),
    (30, &[116, 116]),
    (18, &[68, 68, 69, 69]),
];
/// Where the middle of an alignment pattern can be. The first is always 6.
const ALIGNED: [&[usize]; 10] =
    [&[], &[18], &[22], &[26], &[30], &[34], &[22, 38], &[24, 42], &[26, 46], &[28, 50]];

/// A product in the field of 256 elements that the correction calculates in.
fn times(mut a: u8, mut b: u8) -> u8 {
    let mut out = 0;
    while b != 0 {
        if b & 1 != 0 {
            out ^= a;
        }
        let high = a & 0x80 != 0;
        a <<= 1;
        if high {
            a ^= 0x1d;
        }
        b >>= 1;
    }
    out
}

/// The code words that correct a block.
fn correction(data: &[u8], count: usize) -> Vec<u8> {
    let mut generator = vec![1u8];
    let mut root = 1;
    for _ in 0..count {
        let moved = std::iter::once(0).chain(generator.iter().map(|c| times(*c, root)));
        let mut next: Vec<u8> = generator.iter().copied().chain([0]).collect();
        next.iter_mut().zip(moved).for_each(|(c, m)| *c ^= m);
        generator = next;
        root = times(root, 2);
    }
    let mut rest = vec![0u8; count];
    for b in data {
        let factor = b ^ rest.first().copied().unwrap_or_default();
        rest.rotate_left(1);
        rest.last_mut().into_iter().for_each(|last| *last = 0);
        rest.iter_mut().zip(generator.iter().skip(1)).for_each(|(r, g)| *r ^= times(*g, factor));
    }
    rest
}

/// All code words of a text in the order in which they stand in the picture, and its version.
fn words(text: &[u8]) -> Option<(usize, Vec<u8>)> {
    // The kind of the text takes 4 bits and its length 8, or 16 from version 10 on.
    let room = |version: usize, blocks: &[usize]| {
        blocks.iter().sum::<usize>().checked_sub(if version < 10 { 2 } else { 3 })
    };
    let (version, (count, blocks)) =
        (1..).zip(BLOCKS).find(|(version, (_, blocks))| room(*version, blocks) >= Some(text.len()))?;
    let mut bits: Vec<bool> = Vec::new();
    let mut push = |value: usize, n: usize| bits.extend((0..n).rev().map(|i| value >> i & 1 == 1));
    push(0b0100, 4);
    push(text.len(), if version < 10 { 8 } else { 16 });
    text.iter().for_each(|b| push(usize::from(*b), 8));
    push(0, 4);
    let mut data: Vec<u8> = bits.chunks(8).map(|c| c.iter().fold(0, |n, b| n << 1 | u8::from(*b))).collect();
    let all = blocks.iter().sum();
    data.truncate(all);
    let fill = [0xec, 0x11].into_iter().cycle().take(all.saturating_sub(data.len()));
    data.extend(fill);
    let mut rest = data.as_slice();
    let mut parts: Vec<(&[u8], Vec<u8>)> = Vec::new();
    for size in blocks {
        let (block, after) = rest.split_at_checked(*size)?;
        parts.push((block, correction(block, count)));
        rest = after;
    }
    let mut out = Vec::new();
    for i in 0..blocks.iter().copied().max()? {
        out.extend(parts.iter().filter_map(|(data, _)| data.get(i)));
    }
    for i in 0..count {
        out.extend(parts.iter().filter_map(|(_, fix)| fix.get(i)));
    }
    Some((version, out))
}

/// The squares of a picture. `None` is one that nothing was put on yet.
struct Grid {
    size: usize,
    squares: Vec<Option<bool>>,
}

impl Grid {
    fn set(&mut self, x: usize, y: usize, dark: bool) {
        if x < self.size && y < self.size {
            self.squares.get_mut(y * self.size + x).into_iter().for_each(|s| *s = Some(dark));
        }
    }

    fn get(&self, x: usize, y: usize) -> Option<bool> {
        self.squares.get(y * self.size + x).copied().flatten()
    }

    /// The square with a frame in one of the corners, and the light line around it.
    fn finder(&mut self, left: usize, top: usize) {
        for (dx, dy) in (0..9).flat_map(|x| (0..9).map(move |y| (x, y))) {
            let ring = usize::max(4usize.abs_diff(dx), 4usize.abs_diff(dy));
            if let (Some(x), Some(y)) = ((left + dx).checked_sub(1), (top + dy).checked_sub(1)) {
                self.set(x, y, !matches!(ring, 2 | 4));
            }
        }
    }

    /// Everything that is the same for all texts of one version.
    fn new(version: usize) -> Grid {
        let size = 17 + 4 * version;
        let mut g = Grid { size, squares: vec![None; size * size] };
        for i in 0..size {
            g.set(6, i, i % 2 == 0);
            g.set(i, 6, i % 2 == 0);
        }
        g.finder(0, 0);
        g.finder(size - 7, 0);
        g.finder(0, size - 7);
        let middles: Vec<usize> = match ALIGNED.get(version - 1) {
            Some([]) | None => Vec::new(),
            Some(rest) => std::iter::once(6).chain(rest.iter().copied()).collect(),
        };
        let last = middles.last().copied().unwrap_or_default();
        for (x, y) in middles.iter().flat_map(|x| middles.iter().map(move |y| (*x, *y))) {
            // The corners are taken.
            if [(6, 6), (6, last), (last, 6)].contains(&(x, y)) {
                continue;
            }
            for (dx, dy) in (0..5).flat_map(|a| (0..5).map(move |b| (a, b))) {
                let ring = usize::max(2usize.abs_diff(dx), 2usize.abs_diff(dy));
                g.set(x + dx - 2, y + dy - 2, ring != 1);
            }
        }
        g.notes(version);
        g
    }

    /// The level of correction and the pattern below, with a code of their own, and the version of large ones.
    fn notes(&mut self, version: usize) {
        let remainder = |value: usize, by: usize, bits: u32| {
            let mut rest = value << bits;
            while rest.checked_ilog2() >= Some(bits) {
                rest ^= by << (rest.ilog2() - bits);
            }
            value << bits | rest
        };
        let size = self.size;
        // Level L is 1, and the pattern is number 0.
        let form = remainder(0b01000, 0x537, 10) ^ 0x5412;
        let bit = |i: usize| form >> i & 1 == 1;
        for i in 0..15 {
            // Down beside the corner at the top, around it, and once more at the two others.
            let down = [0, 1, 2, 3, 4, 5, 7, 8].get(i).copied();
            let left = [7, 5, 4, 3, 2, 1, 0].get(i.wrapping_sub(8)).copied();
            down.into_iter().for_each(|y| self.set(8, y, bit(i)));
            left.into_iter().for_each(|x| self.set(x, 8, bit(i)));
            if i < 8 {
                self.set(size - 1 - i, 8, bit(i));
            } else {
                self.set(8, size - 15 + i, bit(i));
            }
        }
        self.set(8, size - 8, true);
        if version >= 7 {
            let number = remainder(version, 0x1f25, 12);
            for i in 0..18 {
                let (a, b, dark) = (size - 11 + i % 3, i / 3, number >> i & 1 == 1);
                self.set(a, b, dark);
                self.set(b, a, dark);
            }
        }
    }

    /// Puts the bits in columns of two from right to left, up and down in turns. Each second square is turned
    /// over, so that no large area has one colour.
    fn fill(&mut self, words: &[u8]) {
        let mut bits = words.iter().flat_map(|w| (0..8).rev().map(move |i| w >> i & 1 == 1));
        let mut up = true;
        // The line in column 6 is skipped.
        for right in (0..self.size).rev().filter(|x| *x != 6).step_by(2) {
            let left = right.saturating_sub(1);
            for i in 0..self.size {
                let y = if up { self.size - 1 - i } else { i };
                for x in [right, left] {
                    if self.get(x, y).is_none() {
                        let dark = bits.next().unwrap_or_default();
                        self.set(x, y, dark ^ (x + y).is_multiple_of(2));
                    }
                }
            }
            up = !up;
        }
    }
}

fn grid(text: &str) -> Option<Grid> {
    let (version, words) = words(text.as_bytes())?;
    let mut grid = Grid::new(version);
    grid.fill(&words);
    Some(grid)
}

/// The picture with the light frame that readers need, for a page. `None` if the text is too long.
pub(crate) fn svg(text: &str) -> Option<String> {
    let grid = grid(text)?;
    let mut path = String::new();
    for y in 0..grid.size {
        let mut x = 0;
        while x < grid.size {
            let run = (x..grid.size).take_while(|x| grid.get(*x, y) == Some(true)).count();
            if run > 0 {
                path.push_str(&format!("M{} {}h{run}v1h-{run}z", x + 4, y + 4));
            }
            x += run + 1;
        }
    }
    let size = grid.size + 8;
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {size} {size}\" width=\"240\" height=\"240\" \
         role=\"img\" aria-label=\"QR code with the same key\" shape-rendering=\"crispEdges\">\
         <path fill=\"#fff\" d=\"M0 0h{size}v{size}h-{size}z\"/><path fill=\"#000\" d=\"{path}\"/></svg>"
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// The squares as lines of 0 and 1, and their digest.
    fn digest(text: &str) -> (usize, String) {
        let grid = grid(text).unwrap();
        let line = |y| (0..grid.size).map(|x| char::from(b'0' + u8::from(grid.get(x, y).unwrap()))).collect();
        let lines: Vec<String> = (0..grid.size).map(line).collect();
        (grid.size, doom_code::sha256_hex(lines.join("\n").as_bytes()).chars().take(16).collect())
    }

    /// What another program made of the same texts, for every version, with level L and pattern 0.
    #[test]
    fn the_same_pictures_as_others_make() {
        for (length, size, wanted) in [
            (14, 21, "32f4563bab51269a"),
            (17, 21, "191c1acdb0406c33"),
            (29, 25, "b12fbc882d84f2e0"),
            (32, 25, "85424a7e8f7bab21"),
            (50, 29, "02afa7ef74f6c561"),
            (53, 29, "0fddf713e22b90cd"),
            (75, 33, "15c26f54754a68c9"),
            (78, 33, "ab320a3d0862044d"),
            (103, 37, "f00ccd2b34263677"),
            (106, 37, "dac260f24d94f489"),
            (131, 41, "1f3b63eda0ac5596"),
            (134, 41, "3e893654b82f20dd"),
            (151, 45, "a094230277442b08"),
            (154, 45, "4283556a0ad5b496"),
            (189, 49, "b14a01b536b99c8e"),
            (192, 49, "27740d5d4caec59d"),
            (227, 53, "dceffd1c8832288f"),
            (230, 53, "4c8410b110a20981"),
            (268, 57, "c5fb88795ad14db7"),
            (271, 57, "7910a4a10ec41973"),
        ] {
            let text: String = (0..length).map(|i| char::from(b'a' + (i * 7 % 26) as u8)).collect();
            assert_eq!(digest(&text), (size, wanted.to_string()), "{length}");
        }
        assert!(grid(&"a".repeat(271)).is_some() && grid(&"a".repeat(272)).is_none());
    }

    #[test]
    fn a_picture_holds_nothing_of_the_text() {
        let picture = svg("otpauth://totp/a:b\"><script>x</script>").unwrap();
        assert!(!picture.contains("script") && !picture.contains("otpauth"));
        assert!(picture.starts_with("<svg ") && picture.ends_with("</svg>"));
    }
}
