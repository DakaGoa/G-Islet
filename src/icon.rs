// G-Islet's icon, drawn in code (no image files): a black rounded square with two white eyes, like
// the closed island. Also used by build.rs (through `include!`), so it uses only `std`.

/// RGBA pixels, `size` × `size`, straight (not premultiplied) alpha.
pub fn icon_rgba(size: u32) -> Vec<u8> {
    let s = size as f32;
    let px = 2.0 / s; // one pixel in -1..1 units, for soft edges
    let cover = |dist: f32| (0.5 - dist / px).clamp(0.0, 1.0);
    // Signed distance to a rounded rectangle centred at (cx, cy).
    let rounded = |u: f32, v: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32| {
        let (qx, qy) = ((u - cx).abs() - (hw - r), (v - cy).abs() - (hh - r));
        (qx.max(0.0).hypot(qy.max(0.0))) + qx.max(qy).min(0.0) - r
    };
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (u, v) = ((x as f32 + 0.5) * px - 1.0, (y as f32 + 0.5) * px - 1.0);
            let body = cover(rounded(u, v, 0.0, 0.0, 0.94, 0.94, 0.42));
            let eye = cover(rounded(u, v, -0.27, -0.02, 0.13, 0.2, 0.13)).max(cover(rounded(u, v, 0.27, -0.02, 0.13, 0.2, 0.13)));
            let c = (18.0 + (255.0 - 18.0) * eye) as u8;
            out.extend_from_slice(&[c, c, c, (body * 255.0).round() as u8]);
        }
    }
    out
}
