//! Compact storage for extended grapheme clusters.
//!
//! Most extended clusters are a base plus one or two combining marks, a few
//! bytes long. Storing them inline avoids one heap allocation per cell while
//! keeping the slot small. `INLINE` bytes fit inline; longer clusters are
//! stored in a boxed string. UTF-8 validity is an invariant of both
//! variants: the inline bytes always come from a `&str` prefix.

/// Maximum UTF-8 payload retained while extending a printed cell.
pub(crate) const MAX_CLUSTER_BYTES: usize = 256;

/// Bytes stored inline. The enum's tag occupies the remaining bytes of the
/// slot, so this is chosen so the whole `Option<Grapheme>` stays 24 bytes on
/// 64-bit targets (one tag byte plus 23 bytes of payload).
pub(crate) const INLINE: usize = 22;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Grapheme {
    Inline { len: u8, bytes: [u8; INLINE] },
    Heap(Box<str>),
}

impl Grapheme {
    /// Stores `text`, which must be a multi-scalar cluster. Returns `None`
    /// for a single scalar, which the cell itself already represents.
    pub(crate) fn new(text: &str) -> Option<Self> {
        text.chars().nth(1)?;
        Some(Self::from_str(text))
    }

    /// Stores `text` without the single-scalar check (reflow copies an
    /// existing cluster back into a row).
    pub(crate) fn from_str(text: &str) -> Self {
        if text.len() <= INLINE {
            let mut bytes = [0; INLINE];
            bytes[..text.len()].copy_from_slice(text.as_bytes());
            Self::Inline {
                len: text.len() as u8,
                bytes,
            }
        } else {
            Self::Heap(text.into())
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        match self {
            // SAFETY-free by construction: inline bytes are a prefix of a
            // valid `&str` copied in `from_str`, so they are valid UTF-8.
            Self::Inline { len, bytes } => std::str::from_utf8(&bytes[..*len as usize])
                .expect("inline grapheme is valid UTF-8"),
            Self::Heap(text) => text,
        }
    }

    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Inline { len, .. } => *len as usize,
            Self::Heap(text) => text.len(),
        }
    }

    /// Appends one scalar, spilling to the heap when it no longer fits.
    pub(crate) fn push(&mut self, ch: char) {
        match self {
            Self::Inline { len, bytes } => {
                let start = *len as usize;
                let end = start + ch.len_utf8();
                if end <= INLINE {
                    ch.encode_utf8(&mut bytes[start..end]);
                    *len = end as u8;
                } else {
                    let mut owned = String::with_capacity(end);
                    owned.push_str(
                        std::str::from_utf8(&bytes[..start])
                            .expect("inline grapheme is valid UTF-8"),
                    );
                    owned.push(ch);
                    *self = Self::Heap(owned.into());
                }
            }
            Self::Heap(text) => {
                let mut owned = String::with_capacity(text.len() + ch.len_utf8());
                owned.push_str(text);
                owned.push(ch);
                *self = Self::Heap(owned.into());
            }
        }
    }
}

impl std::fmt::Display for Grapheme {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_stays_24_bytes() {
        assert_eq!(std::mem::size_of::<Option<Grapheme>>(), 24);
        assert_eq!(std::mem::align_of::<Option<Grapheme>>(), 8);
    }

    #[test]
    fn round_trips_at_every_boundary() {
        for length in [2usize, 21, 22, 23, 24, 64, 256] {
            // Multi-byte scalars near each boundary keep UTF-8 validity.
            let text: String = std::iter::repeat_n('é', length / 2).collect();
            let stored = Grapheme::from_str(&text);
            assert_eq!(stored.as_str(), text, "length {length}");
            assert_eq!(stored.len(), text.len());
            match stored {
                Grapheme::Inline { .. } => assert!(text.len() <= INLINE),
                Grapheme::Heap(_) => assert!(text.len() > INLINE),
            }
        }
    }

    #[test]
    fn push_spills_to_heap_and_keeps_text() {
        let mut stored = Grapheme::from_str("e");
        for _ in 0..30 {
            stored.push('\u{301}');
        }
        assert!(matches!(stored, Grapheme::Heap(_)));
        assert_eq!(stored.as_str(), format!("e{}", "\u{301}".repeat(30)));
    }

    #[test]
    fn single_scalar_is_not_stored() {
        assert!(Grapheme::new("x").is_none());
        assert!(Grapheme::new("e\u{301}").is_some());
    }
}
