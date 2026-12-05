//! Builds the app icon (drawn in src/icon.rs) into an .ico and embeds it in g-islet.exe.
//! If the Windows resource compiler is missing, the build still succeeds, just without an icon.

use std::path::PathBuf;

include!("src/icon.rs");

/// A .ico file with uncompressed 32-bit images (bottom-up BGRA plus an empty AND mask).
fn ico(sizes: &[u32]) -> Vec<u8> {
    let images: Vec<Vec<u8>> = sizes
        .iter()
        .map(|&s| {
            let rgba = icon_rgba(s);
            let mut b = Vec::new();
            for v in [40u32, s, s * 2] {
                b.extend_from_slice(&v.to_le_bytes()); // header size, width, height (colour + mask)
            }
            b.extend_from_slice(&1u16.to_le_bytes()); // planes
            b.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
            b.extend_from_slice(&[0u8; 24]); // no compression, sizes and palette unused
            for y in (0..s).rev() {
                for x in 0..s {
                    let i = ((y * s + x) * 4) as usize;
                    b.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
                }
            }
            let mask_row = (s.div_ceil(32) * 4) as usize;
            b.extend(std::iter::repeat_n(0u8, mask_row * s as usize));
            b
        })
        .collect();
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (&s, img) in sizes.iter().zip(&images) {
        let side = if s >= 256 { 0 } else { s as u8 };
        out.extend_from_slice(&[side, side, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(img.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in images {
        out.extend(img);
    }
    out
}

fn main() {
    println!("cargo:rerun-if-changed=src/icon.rs");
    println!("cargo:rerun-if-changed=build.rs");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let ico_path = out.join("g-islet.ico");
    if std::fs::write(&ico_path, ico(&[16, 24, 32, 48, 64, 256])).is_err() {
        println!("cargo:warning=could not write the icon; building without it");
        return;
    }
    let rc = out.join("g-islet.rc");
    let _ = std::fs::write(&rc, format!("1 ICON \"{}\"\n", ico_path.display().to_string().replace('\\', "\\\\")));
    if let Err(e) = embed_resource::compile(&rc, embed_resource::NONE).manifest_optional() {
        println!("cargo:warning=app icon not embedded: {e}");
    }
}
