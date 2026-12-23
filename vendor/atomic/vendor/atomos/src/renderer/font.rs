//! [`Font`] — points `draw_text` at a specific font, either one already
//! known to the system/renderer or bytes/a file to load.

use std::hash::{Hash, Hasher};
use std::{path::PathBuf, sync::Arc};

/// An OpenType feature tag and its value. Zero disables the feature.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FontFeature(pub [u8; 4], pub u32);

/// A font source for `draw_text`. Whichever variant is used, the renderer
/// registers it with its `FontSystem` at most once and caches the result,
/// so passing the same `Font` on every call is cheap.
#[derive(Clone)]
pub enum Font {
    /// A font family name already known to the system (or previously
    /// registered via [`Font::Bytes`]/[`Font::File`]), e.g. `"monospace"`.
    Named(String),
    /// Font file bytes embedded in the binary (typically via
    /// `include_bytes!`). `'static` because the renderer keeps the bytes
    /// registered for its own lifetime.
    Bytes(&'static [u8]),
    /// A font file to load from disk.
    File(PathBuf),
    /// Immutable data for one face in a font file or collection.
    Loaded(Arc<Vec<u8>>, u32),
    /// OpenType settings applied by the shaper to this face.
    Features(Arc<Font>, Arc<[FontFeature]>),
}

/// Manual `Hash`: `Bytes` hashes by pointer identity + length, not content
/// — a `draw_text` call on an `Automatic` layer re-hashes its `Font` every
/// frame (see `DrawCommand`'s `Hash` impl), and a real embedded font file
/// can be megabytes; hashing its full contents every frame would be a real
/// cost for no benefit (a given `&'static [u8]` from `include_bytes!`
/// always has the same address for the same call site).
impl Font {
    pub fn with_features(self, features: Arc<[FontFeature]>) -> Self {
        if features.is_empty() {
            self
        } else {
            Self::Features(Arc::new(self), features)
        }
    }

    pub(super) fn source_and_features(&self) -> (&Font, &[FontFeature]) {
        match self {
            Self::Features(source, features) => (source.source_and_features().0, features),
            _ => (self, &[]),
        }
    }
}

impl Hash for Font {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match self {
            Font::Named(name) => {
                state.write_u8(0);
                name.hash(state);
            }
            Font::Bytes(bytes) => {
                state.write_u8(1);
                bytes.as_ptr().hash(state);
                bytes.len().hash(state);
            }
            Font::File(path) => {
                state.write_u8(2);
                path.hash(state);
            }
            Font::Loaded(data, index) => {
                state.write_u8(3);
                Arc::as_ptr(data).hash(state);
                index.hash(state);
            }
            Font::Features(source, features) => {
                state.write_u8(4);
                source.hash(state);
                features.hash(state);
            }
        }
    }
}

impl std::fmt::Debug for Font {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Named(name) => f.debug_tuple("Named").field(name).finish(),
            Self::Bytes(bytes) => f.debug_tuple("Bytes").field(&bytes.len()).finish(),
            Self::File(path) => f.debug_tuple("File").field(path).finish(),
            Self::Loaded(data, index) => f
                .debug_struct("Loaded")
                .field("bytes", &data.len())
                .field("index", index)
                .finish(),
            Self::Features(source, features) => f
                .debug_tuple("Features")
                .field(source)
                .field(features)
                .finish(),
        }
    }
}

// Equality follows the same immutable-source identity used by Hash and the
// registered-font cache. Never compare whole font binaries on hot cache hits.
impl PartialEq for Font {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Bytes(a), Self::Bytes(b)) => a.as_ptr() == b.as_ptr() && a.len() == b.len(),
            (Self::Named(a), Self::Named(b)) => a == b,
            (Self::File(a), Self::File(b)) => a == b,
            (Self::Loaded(a, i), Self::Loaded(b, j)) => i == j && Arc::ptr_eq(a, b),
            (Self::Features(a, f), Self::Features(b, g)) => a == b && f == g,
            _ => false,
        }
    }
}
impl Eq for Font {}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn embedded_font_equality_and_hash_share_source_identity() {
        let a: &'static [u8] = Box::leak(vec![1, 2, 3].into_boxed_slice());
        let b: &'static [u8] = Box::leak(vec![1, 2, 3].into_boxed_slice());
        assert_eq!(Font::Bytes(a), Font::Bytes(a));
        assert_ne!(Font::Bytes(a), Font::Bytes(b));
        let hash = |font: Font| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            font.hash(&mut h);
            h.finish()
        };
        assert_eq!(hash(Font::Bytes(a)), hash(Font::Bytes(a)));
        assert_eq!(Font::Named("mono".into()), Font::Named("mono".into()));
    }
}
