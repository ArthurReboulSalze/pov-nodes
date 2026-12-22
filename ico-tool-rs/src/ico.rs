//! Écrivain ICO avec transparence garantie sous Windows.
//!
//! Entrées DIB 32 bits pour TOUTES les tailles (XOR BGRA fond-up + masque
//! AND 1 bpp, bit à 1 si alpha=0). Raison du tout-DIB : la convention
//! « PNG embarqué à 256 px » n'est pas lue par tous les extracteurs — le
//! shell Windows de l'utilisateur rapportait alors 128 px comme plus
//! grande taille. De plus Pillow encode tout en PNG et perd l'alpha sous
//! 256 px.

use std::io;
use std::path::Path;

use image::{imageops::FilterType, RgbaImage};

const HEADER: u32 = 40; // taille de BITMAPINFOHEADER

fn push_u16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}

fn push_u32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}

fn push_i32(v: &mut Vec<u8>, x: i32) {
    v.extend_from_slice(&x.to_le_bytes());
}

/// Image rognée -> RGBA d'une taille donnée (LANCZOS, comme ailleurs).
/// Proportions préservées : l'image tient dans le carré, centrée, le reste
/// est transparent (une icône ne doit jamais être déformée). `fill` : elle
/// couvre le carré et le débord est coupé, centré (mode « remplir »).
fn resized(source: &RgbaImage, size: u32, fill: bool) -> RgbaImage {
    if fill {
        let scale = (size as f32 / source.width() as f32)
            .max(size as f32 / source.height() as f32);
        let w = ((source.width() as f32 * scale).round() as u32).max(size);
        let h = ((source.height() as f32 * scale).round() as u32).max(size);
        let big = image::imageops::resize(source, w, h, FilterType::Lanczos3);
        return image::imageops::crop_imm(&big, (w - size) / 2, (h - size) / 2, size, size)
            .to_image();
    }
    let scale = (size as f32 / source.width() as f32)
        .min(size as f32 / source.height() as f32);
    let w = ((source.width() as f32 * scale).round() as u32).max(1).min(size);
    let h = ((source.height() as f32 * scale).round() as u32).max(1).min(size);
    let small = image::imageops::resize(source, w, h, FilterType::Lanczos3);
    let mut canvas = RgbaImage::new(size, size);
    let x = (size - w) / 2;
    let y = (size - h) / 2;
    image::imageops::overlay(&mut canvas, &small, x as i64, y as i64);
    canvas
}

/// XOR : pixels BGRA, rangées du bas vers le haut.
fn xor_data(img: &RgbaImage) -> Vec<u8> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let mut out = Vec::with_capacity(w * h * 4);
    for y in (0..h).rev() {
        for x in 0..w {
            let p = img.get_pixel(x as u32, y as u32).0;
            out.extend_from_slice(&[p[2], p[1], p[0], p[3]]); // B G R A
        }
    }
    out
}

/// AND : 1 bpp, rangées du bas vers le haut, bit à 1 si alpha = 0,
/// chaque rangée alignée sur 4 octets.
fn and_mask(img: &RgbaImage) -> Vec<u8> {
    let w = img.width() as usize;
    let h = img.height() as usize;
    let row_bytes = (w + 31) / 32 * 4;
    let mut out = vec![0u8; row_bytes * h];
    for y in 0..h {
        let src_y = h - 1 - y;
        for x in 0..w {
            if img.get_pixel(x as u32, src_y as u32).0[3] == 0 {
                let row = &mut out[y * row_bytes..(y + 1) * row_bytes];
                row[x / 8] |= 0x80 >> (x % 8);
            }
        }
    }
    out
}

/// Données d'une entrée DIB : entête 40 octets + XOR + AND.
fn dib_entry(img: &RgbaImage) -> Vec<u8> {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let xor = xor_data(img);
    let mask = and_mask(img);
    let mut out = Vec::with_capacity(HEADER as usize + xor.len() + mask.len());
    push_u32(&mut out, HEADER);
    push_i32(&mut out, w);
    push_i32(&mut out, h * 2); // XOR + AND : hauteur doublée
    push_u16(&mut out, 1); // planes
    push_u16(&mut out, 32); // bpp
    push_u32(&mut out, 0); // BI_RGB
    push_u32(&mut out, (xor.len() + mask.len()) as u32);
    out.extend_from_slice(&[0; 16]); // biXpels, biYpels, biClrUsed, biClrImportant
    out.extend_from_slice(&xor);
    out.extend_from_slice(&mask);
    out
}

/// Écrit un .ico multi-tailles. Les tailles > 256 sont ignorées (limite du
/// format) ainsi que les tailles supérieures à la source (pas
/// d'agrandissement). Toutes les entrées sont des DIB 32 bits : alpha
/// universellement respecté, y compris à 256 px. En `fill`, c'est le petit
/// côté de la source qui limite, puisqu'il doit couvrir le carré.
pub fn write_ico(
    path: &Path,
    source: &RgbaImage,
    sizes: &[u32],
    fill: bool,
) -> io::Result<()> {
    let max_side = if fill {
        source.width().min(source.height())
    } else {
        source.width().max(source.height())
    };
    let mut sizes: Vec<u32> = sizes
        .iter()
        .copied()
        .filter(|&s| s <= 256 && s <= max_side)
        .collect();
    sizes.sort_unstable();
    sizes.dedup();
    if sizes.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "aucune taille valide"));
    }

    // frames : (largeur, données)
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::with_capacity(sizes.len());
    for &s in &sizes {
        let img = resized(source, s, fill);
        frames.push((s, dib_entry(&img)));
    }

    let count = frames.len() as u16;
    let mut file = Vec::new();
    file.extend_from_slice(&[0, 0, 1, 0]); // ICONDIR : reserved, type=1
    push_u16(&mut file, count);

    let mut offset = 6 + 16 * frames.len() as u32;
    for &(w, ref data) in &frames {
        file.push(if w < 256 { w as u8 } else { 0 });
        file.push(if w < 256 { w as u8 } else { 0 }); // carré
        file.push(0); // couleurs
        file.push(0); // réservé
        push_u16(&mut file, 1); // planes
        push_u16(&mut file, 32); // bpp
        push_u32(&mut file, data.len() as u32);
        push_u32(&mut file, offset);
        offset += data.len() as u32;
    }
    for (_, data) in &frames {
        file.extend_from_slice(data);
    }
    std::fs::write(path, file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    /// Carré opaque 24-40 dans une image 64×64 transparente.
    fn synth() -> RgbaImage {
        let mut img = RgbaImage::new(64, 64);
        for y in 24..40 {
            for x in 24..40 {
                img.put_pixel(x, y, Rgba([220, 30, 30, 255]));
            }
        }
        img
    }

    /// Carré opaque plein dans une image 256×256 transparente.
    fn synth256() -> RgbaImage {
        let mut img = RgbaImage::new(256, 256);
        for y in 64..192 {
            for x in 64..192 {
                img.put_pixel(x, y, Rgba([220, 30, 30, 255]));
            }
        }
        img
    }

    fn parse_ico(bytes: &[u8]) -> Vec<(u32, u32, usize, usize)> {
        // -> (largeur, bpp, offset, taille) par entrée
        assert_eq!(&bytes[0..4], &[0, 0, 1, 0]);
        let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
        let mut out = Vec::new();
        for i in 0..count {
            let off = 6 + i * 16;
            // 0 dans le champ largeur signifie 256
            let w = if bytes[off] == 0 { 256 } else { bytes[off] as u32 };
            let planes = u16::from_le_bytes([bytes[off + 4], bytes[off + 5]]);
            let bpp = u16::from_le_bytes([bytes[off + 6], bytes[off + 7]]);
            let size = u32::from_le_bytes([
                bytes[off + 8], bytes[off + 9], bytes[off + 10], bytes[off + 11],
            ]) as usize;
            let data_off = u32::from_le_bytes([
                bytes[off + 12], bytes[off + 13], bytes[off + 14], bytes[off + 15],
            ]) as usize;
            assert_eq!(planes, 1);
            out.push((w, bpp as u32, data_off, size));
        }
        out
    }

    #[test]
    fn dib_entries_have_alpha_and_mask() {
        let dir = std::env::temp_dir().join("ico_tool_test_ico");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.ico");
        write_ico(&path, &synth(), &[16, 32, 48, 256], false).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let entries = parse_ico(&bytes);
        // 256 est ignoré : pas d'agrandissement au-delà de la source 64×64
        assert_eq!(entries.len(), 3);

        for &(w, bpp, off, size) in &entries {
            if w < 256 {
                // DIB : entête 40 octets, hauteur doublée, XOR+AND
                assert_eq!(bpp, 32);
                let hdr = &bytes[off..off + 40];
                let bi_size = u32::from_le_bytes(hdr[0..4].try_into().unwrap());
                let bi_h = i32::from_le_bytes(hdr[8..12].try_into().unwrap());
                assert_eq!(bi_size, 40);
                assert_eq!(bi_h, (w * 2) as i32);
                let xor_len = (w * w * 4) as usize;
                let row = ((w + 31) / 32 * 4) as usize;
                let mask_len = row * w as usize;
                assert_eq!(size, 40 + xor_len + mask_len);
                let xor = &bytes[off + 40..off + 40 + xor_len];
                let mask = &bytes[off + 40 + xor_len..off + size];

                let w = w as usize;
                let cx = w / 2; // centre de l'image : dans le carré rouge
                let xor_row_of = |y: usize| (w - 1 - y) * w * 4; // XOR fond-up
                let mask_row_of = |y: usize| (w - 1 - y) * row; // AND fond-up

                // pixel centre : opaque, dominé par le rouge (le LANCZOS
                // peut mélanger un peu de bord à petite taille)
                let px = &xor[xor_row_of(w / 2) + cx * 4..xor_row_of(w / 2) + cx * 4 + 4];
                assert_eq!(px[3], 255);
                assert!(px[0] < 80, "canal B attendu faible, reçu {px:?}");
                assert!(px[2] > 160, "canal R attendu fort, reçu {px:?}");
                // coin haut-gauche (0,0) : transparent
                let corner = &xor[xor_row_of(0)..xor_row_of(0) + 4];
                assert_eq!(corner[3], 0);
                // AND : bit à 1 pour le coin (alpha 0), 0 pour le centre
                assert_eq!(mask[mask_row_of(0)] & 0x80, 0x80);
                assert_eq!(mask[mask_row_of(w / 2) + cx / 8] & (0x80 >> (cx % 8)), 0);
            } else {
                // PNG : signature
                assert_eq!(bpp, 32);
                assert_eq!(&bytes[off..off + 4], b"\x89PNG");
            }
        }
    }

    #[test]
    fn sizes_above_256_are_ignored() {
        let dir = std::env::temp_dir().join("ico_tool_test_ico");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test2.ico");
        write_ico(&path, &synth(), &[16, 512], false).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let entries = parse_ico(&bytes);
        let ws: Vec<u32> = entries.iter().map(|e| e.0).collect();
        assert_eq!(ws, vec![16]);
    }

    #[test]
    fn entry_256_is_dib_when_source_allows() {
        let dir = std::env::temp_dir().join("ico_tool_test_ico");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test3.ico");
        write_ico(&path, &synth256(), &[256], false).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let entries = parse_ico(&bytes);
        assert_eq!(entries.len(), 1);
        let (w, bpp, off, size) = entries[0];
        assert_eq!(w, 256);
        assert_eq!(bpp, 32);
        // DIB 256 : 40 + XOR (256*256*4) + masque (256 rangées de 32 o)
        assert_eq!(size, 40 + 256 * 256 * 4 + 32 * 256);
        let bi_size = u32::from_le_bytes(bytes[off..off + 4].try_into().unwrap());
        assert_eq!(bi_size, 40);
    }

    #[test]
    fn non_square_source_is_letterboxed_not_stretched() {
        // source 100×50 (ratio 2:1) -> contenu 32×16 centré sur canevas 32×32
        let mut img = RgbaImage::new(100, 50);
        for y in 0..50 {
            for x in 0..100 {
                img.put_pixel(x, y, Rgba([30, 160, 220, 255]));
            }
        }
        let fitted = resized(&img, 32, false);
        assert_eq!((fitted.width(), fitted.height()), (32, 32));
        for y in 0..32 {
            let row_opaque = (8..24).contains(&y);
            for x in 0..32 {
                let a = fitted.get_pixel(x, y).0[3];
                if row_opaque {
                    assert_eq!(a, 255, "ligne {y} : doit être opaque");
                } else {
                    assert_eq!(a, 0, "ligne {y} : doit être transparente");
                }
            }
        }
        // et via write_ico : le canevas DIB reste carré 32×32 (hauteur doublée)
        let dir = std::env::temp_dir().join("ico_tool_test_ico");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test_ratio.ico");
        write_ico(&path, &img, &[32], false).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let entries = parse_ico(&bytes);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0, 32);
        let off = entries[0].2;
        let bi_w = i32::from_le_bytes(bytes[off + 4..off + 8].try_into().unwrap());
        let bi_h = i32::from_le_bytes(bytes[off + 8..off + 12].try_into().unwrap());
        assert_eq!(bi_w, 32);
        assert_eq!(bi_h, 64);
    }

    #[test]
    fn fill_covers_the_square_and_never_upscales() {
        // source 100×50 opaque : en « remplir », aucun pixel transparent, et
        // la limite sans agrandissement est le petit côté (50)
        let img = RgbaImage::from_pixel(100, 50, Rgba([30, 160, 220, 255]));
        let filled = resized(&img, 32, true);
        assert_eq!((filled.width(), filled.height()), (32, 32));
        assert!(filled.pixels().all(|p| p.0[3] == 255));

        let dir = std::env::temp_dir().join("ico_tool_test_ico");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test_fill.ico");
        write_ico(&path, &img, &[16, 32, 48, 64], true).unwrap();
        let entries = parse_ico(&std::fs::read(&path).unwrap());
        let ws: Vec<u32> = entries.iter().map(|e| e.0).collect();
        assert_eq!(ws, vec![16, 32, 48]);
    }
}
