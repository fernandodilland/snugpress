use bytes::Bytes;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(all(feature = "gzip", feature = "zstd")),
    allow(dead_code, reason = "each one needs its feature")
)]
pub enum Encoding {
    Zstd,
    Gzip,
}

/// From the most to the least preferred.
pub const AVAILABLE: &[Encoding] = &[
    #[cfg(feature = "zstd")]
    Encoding::Zstd,
    #[cfg(feature = "gzip")]
    Encoding::Gzip,
];

#[derive(Clone, Copy, Debug)]
#[cfg_attr(
    not(all(feature = "gzip", feature = "zstd")),
    allow(dead_code, reason = "each one needs its feature")
)]
pub struct Levels {
    pub zstd: i32,
    /// `None` to choose it by the length of the body.
    pub gzip: Option<i32>,
}

impl Encoding {
    pub fn name(self) -> &'static str {
        match self {
            Self::Zstd => "zstd",
            Self::Gzip => "gzip",
        }
    }

    pub fn is(self, name: &str) -> bool {
        name.eq_ignore_ascii_case(self.name())
            || self == Self::Gzip && name.eq_ignore_ascii_case("x-gzip")
    }

    /// Returns `None` if the result is not smaller.
    #[cfg_attr(
        not(any(feature = "gzip", feature = "zstd")),
        allow(unused_variables, reason = "there is nothing to compress with")
    )]
    pub fn compress(self, body: &[u8], levels: Levels) -> Option<Bytes> {
        let compressed: Option<Vec<u8>> = match self {
            // The length goes along with the body, so the tables and the window are no
            // larger than it needs.
            #[cfg(feature = "zstd")]
            Self::Zstd => zstd::bulk::compress(body, levels.zstd).ok(),
            #[cfg(feature = "gzip")]
            Self::Gzip => gzip::compress(body, levels.gzip),
            #[cfg(not(all(feature = "gzip", feature = "zstd")))]
            _ => None,
        };
        let compressed = compressed.filter(|c| c.len() < body.len())?;
        // The buffer has room for the worst case, and a slow client could keep it for
        // a long time.
        Some(Bytes::copy_from_slice(&compressed))
    }
}

#[cfg(feature = "gzip")]
mod gzip {
    use libdeflater::{CompressionLvl, Compressor};
    use std::cell::RefCell;

    /// Up to this length, level 1 gives almost the same size as the rest.
    const SMALL: usize = 16 * 1024;
    /// How many levels each thread keeps the working memory of.
    const KEPT: usize = 2;

    thread_local! {
        static COMPRESSORS: RefCell<Vec<(i32, Compressor)>> = const { RefCell::new(Vec::new()) };
    }

    pub fn compress(body: &[u8], level: Option<i32>) -> Option<Vec<u8>> {
        let level = level.unwrap_or(if body.len() <= SMALL { 1 } else { 4 });
        COMPRESSORS.with_borrow_mut(|kept| {
            let known = kept.iter().position(|(l, _)| *l == level);
            let position = if let Some(position) = known {
                position
            } else {
                let new = Compressor::new(CompressionLvl::new(level).ok()?);
                if kept.len() == KEPT {
                    kept.remove(0);
                }
                kept.push((level, new));
                kept.len() - 1
            };
            let compressor = &mut kept[position].1;
            let mut compressed = vec![0; compressor.gzip_compress_bound(body.len())];
            let length = compressor.gzip_compress(body, &mut compressed).ok()?;
            compressed.truncate(length);
            Some(compressed)
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use proptest::prelude::*;

        fn from_scratch(body: &[u8], level: i32) -> Vec<u8> {
            let mut compressor = Compressor::new(CompressionLvl::new(level).unwrap());
            let mut out = vec![0; compressor.gzip_compress_bound(body.len())];
            let length = compressor.gzip_compress(body, &mut out).unwrap();
            out.truncate(length);
            out
        }

        proptest! {
            /// If the previous bodies had any influence, the bytes would differ.
            #[test]
            fn previous_bodies_leave_no_trace(
                bodies in prop::collection::vec(("[a-e]{0,9}", 0..4000_usize, 1..=9_i32), 1..12)
            ) {
                for (text, times, level) in bodies {
                    let body = text.repeat(times).into_bytes();
                    prop_assert_eq!(
                        compress(&body, Some(level)).unwrap(),
                        from_scratch(&body, level)
                    );
                }
            }
        }

        #[test]
        fn a_thread_keeps_few_compressors() {
            for level in 1..=9 {
                compress(b"text", Some(level)).unwrap();
            }
            assert_eq!(COMPRESSORS.with_borrow(Vec::len), KEPT);
        }

        #[test]
        fn the_level_depends_on_the_length() {
            let body = |length| -> Vec<u8> {
                (0_u32..)
                    .flat_map(|n| (n * n % 9973).to_string().into_bytes())
                    .take(length)
                    .collect()
            };
            let (small, large) = (body(SMALL), body(SMALL + 1));
            assert_eq!(compress(&small, None).unwrap(), from_scratch(&small, 1));
            assert_eq!(compress(&large, None).unwrap(), from_scratch(&large, 4));
        }
    }
}
