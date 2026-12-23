//! Every type choice in the interface. The faces are embedded from
//! `assets/fonts`, where their licenses lie beside them.

use atomos::renderer::{Font, FontParameters};

const SPECIAL_ELITE: &[u8] = include_bytes!("../../assets/fonts/SpecialElite-Regular.ttf");
const COURIER_PRIME: &[u8] = include_bytes!("../../assets/fonts/CourierPrime-Regular.ttf");
const COURIER_PRIME_BOLD: &[u8] = include_bytes!("../../assets/fonts/CourierPrime-Bold.ttf");
const SAIRA_STENCIL: &[u8] = include_bytes!("../../assets/fonts/SairaStencilOne-Regular.ttf");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    /// Body text: Courier Prime.
    Typed,
    /// Anything read at a glance, above all numbers: Courier Prime Bold,
    /// monospaced so that columns align.
    Figures,
    /// A worn typewriter for dossier headings, telegrams and the tape.
    Worn,
    /// Stencil for the title, plates, stamps and signs.
    Stencil,
}

pub fn font(face: Face) -> Font {
    Font::Bytes(match face {
        Face::Typed => COURIER_PRIME,
        Face::Figures => COURIER_PRIME_BOLD,
        Face::Worn => SPECIAL_ELITE,
        Face::Stencil => SAIRA_STENCIL,
    })
}

pub fn parameters(face: Face, size: f32) -> FontParameters {
    let mut p = FontParameters::new(size);
    // The regular cut is light on textured paper at small sizes.
    if face == Face::Typed {
        p.weight = (size * 0.02).min(0.3);
    }
    p
}

/// A close estimate of the width of `text`, for layout without a GPU.
pub fn width(text: &str, face: Face, size: f32) -> f32 {
    let each = match face {
        Face::Typed | Face::Figures => 0.6,
        Face::Worn => 0.58,
        Face::Stencil => 0.64,
    };
    text.chars().count() as f32 * size * each
}

#[cfg(test)]
mod tests {
    use super::*;

    fn be16(data: &[u8], at: usize) -> usize {
        usize::from(u16::from_be_bytes([data[at], data[at + 1]]))
    }

    fn table(font: &[u8], tag: &[u8]) -> usize {
        (0..be16(font, 4))
            .map(|i| 12 + i * 16)
            .find(|&at| &font[at..at + 4] == tag)
            .map(|at| be16(font, at + 8) << 16 | be16(font, at + 10))
            .expect("table")
    }

    /// Whether the font's Unicode BMP map (format 4) has a glyph for `c`.
    fn has(font: &[u8], c: char) -> bool {
        let cmap = table(font, b"cmap");
        let c = c as usize;
        (0..be16(font, cmap + 2)).any(|i| {
            let at =
                cmap + (be16(font, cmap + 4 + i * 8 + 4) << 16) + be16(font, cmap + 4 + i * 8 + 6);
            if be16(font, at) != 4 {
                return false;
            }
            let segments = be16(font, at + 6) / 2;
            let ends = at + 14;
            let starts = ends + segments * 2 + 2;
            (0..segments).any(|s| {
                let (start, end) = (be16(font, starts + s * 2), be16(font, ends + s * 2));
                if c < start || c > end {
                    return false;
                }
                let delta = be16(font, starts + segments * 2 + s * 2);
                let offset_at = starts + segments * 4 + s * 2;
                let offset = be16(font, offset_at);
                if offset == 0 {
                    (c + delta) & 0xFFFF != 0
                } else {
                    be16(font, offset_at + offset + (c - start) * 2) != 0
                }
            })
        })
    }

    #[test]
    fn every_face_has_every_character_the_interface_writes() {
        // Printable ASCII covers the interface, the simulation's refusals and
        // the nation names. Add anything else here before using it.
        for (name, font) in [
            ("Special Elite", SPECIAL_ELITE),
            ("Courier Prime", COURIER_PRIME),
            ("Courier Prime Bold", COURIER_PRIME_BOLD),
            ("Saira Stencil One", SAIRA_STENCIL),
        ] {
            let missing: String = (' '..='~').filter(|&c| !has(font, c)).collect();
            assert!(missing.is_empty(), "{name} lacks {missing:?}");
        }
    }
}
