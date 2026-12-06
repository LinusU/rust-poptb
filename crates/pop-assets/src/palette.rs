//! 256-entry colour palettes (`pal0-?.dat` and friends).

use crate::{Result, format_err};

/// 256 RGB colours. On disk each entry is four bytes: R, G, B, unused.
#[derive(Debug, Clone)]
pub struct Palette {
    pub colors: [[u8; 3]; 256],
}

impl Palette {
    pub fn parse(data: &[u8]) -> Result<Self> {
        if data.len() < 1024 {
            return Err(format_err(
                "palette",
                format!("{} bytes, expected 1024", data.len()),
            ));
        }
        let mut colors = [[0u8; 3]; 256];
        for (i, c) in colors.iter_mut().enumerate() {
            c.copy_from_slice(&data[i * 4..i * 4 + 3]);
        }
        Ok(Self { colors })
    }

    pub fn rgb(&self, index: u8) -> [u8; 3] {
        self.colors[index as usize]
    }

    /// Expands 8-bit indexed pixels into RGBA. `transparent` names the index
    /// (if any) that becomes fully transparent.
    pub fn to_rgba(&self, indexed: &[u8], transparent: Option<u8>) -> Vec<u8> {
        let mut out = Vec::with_capacity(indexed.len() * 4);
        for &i in indexed {
            let [r, g, b] = self.rgb(i);
            let a = if Some(i) == transparent { 0 } else { 255 };
            out.extend_from_slice(&[r, g, b, a]);
        }
        out
    }
}
