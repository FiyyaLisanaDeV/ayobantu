//! Pure-Rust QR code renderer for dynamic QRIS payloads (`T2.5`).
//!
//! Renders an EMVCo `qr_string` into:
//! - Crisp scalable **SVG** (`shape-rendering="crispEdges"`, quiet zone included) for Web SSR & API.
//! - High-resolution lossless grayscale **PNG** (`image/png`) for single-phone *"Simpan Gambar QRIS"*
//!   and *"Scan dari Galeri"* flows.

use std::io::Cursor;

use image::codecs::png::PngEncoder;
use image::{ColorType, ImageBuffer, ImageEncoder, Luma};
use qrcode::render::svg;
use qrcode::{Color, EcLevel, QrCode};

use crate::error::PaymentError;

/// Default quiet zone (in QR modules) surrounding the symbol for reliable scanning.
pub const DEFAULT_QR_QUIET_ZONE_MODULES: usize = 4;

/// Default target width/height (px) for high-resolution downloadable QRIS PNG images.
pub const DEFAULT_QR_PNG_MIN_SIZE_PX: u32 = 1024;

/// Default SVG dimension (px) when rendered inline or embedded in HTML.
pub const DEFAULT_QR_SVG_SIZE_PX: u32 = 320;

/// Standard 8-byte PNG signature magic bytes.
pub const PNG_MAGIC_BYTES: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// Builds a QR code matrix using Medium error correction (ideal balance for QRIS payloads).
fn encode_qr(qr_string: &str) -> Result<QrCode, PaymentError> {
    let trimmed = qr_string.trim();
    if trimmed.is_empty() {
        return Err(PaymentError::Validation(
            "Payload QRIS tidak boleh kosong untuk dirender.".into(),
        ));
    }

    QrCode::with_error_correction_level(trimmed.as_bytes(), EcLevel::M).map_err(|err| {
        PaymentError::Validation(format!(
            "Payload QRIS tidak dapat di-encode menjadi QR: {err}"
        ))
    })
}

/// Renders a QRIS payload string into a crisp scalable SVG document.
pub fn render_qr_svg(qr_string: &str) -> Result<String, PaymentError> {
    let code = encode_qr(qr_string)?;
    let svg_doc = code
        .render::<svg::Color<'_>>()
        .min_dimensions(DEFAULT_QR_SVG_SIZE_PX, DEFAULT_QR_SVG_SIZE_PX)
        .quiet_zone(true)
        .dark_color(svg::Color("#000000"))
        .light_color(svg::Color("#FFFFFF"))
        .build();

    Ok(svg_doc)
}

/// Renders a QRIS payload string into a crisp high-resolution lossless PNG byte vector.
///
/// The resulting PNG has a minimum dimension of [`DEFAULT_QR_PNG_MIN_SIZE_PX`] (or higher if
/// the QR matrix is dense) with a clean white quiet zone of [`DEFAULT_QR_QUIET_ZONE_MODULES`].
pub fn render_qr_png(qr_string: &str) -> Result<Vec<u8>, PaymentError> {
    render_qr_png_with_min_size(qr_string, DEFAULT_QR_PNG_MIN_SIZE_PX)
}

/// Renders a QRIS payload string into a PNG byte vector with a caller-specified minimum pixel size.
pub fn render_qr_png_with_min_size(
    qr_string: &str,
    min_size_px: u32,
) -> Result<Vec<u8>, PaymentError> {
    if min_size_px == 0 {
        return Err(PaymentError::Validation(
            "Ukuran minimum gambar QR PNG harus lebih besar dari 0 piksel.".into(),
        ));
    }

    let code = encode_qr(qr_string)?;
    let module_count = code.width();
    let total_modules = module_count
        .checked_add(DEFAULT_QR_QUIET_ZONE_MODULES * 2)
        .ok_or_else(|| PaymentError::Validation("Dimensi matriks QR meluap.".into()))?;
    let total_modules_u32 = u32::try_from(total_modules)
        .map_err(|_| PaymentError::Validation("Dimensi matriks QR terlalu besar.".into()))?;

    let scale = min_size_px.div_ceil(total_modules_u32).max(1);
    let img_size = total_modules_u32
        .checked_mul(scale)
        .ok_or_else(|| PaymentError::Validation("Dimensi gambar QR PNG meluap.".into()))?;

    let mut buffer: ImageBuffer<Luma<u8>, Vec<u8>> =
        ImageBuffer::from_pixel(img_size, img_size, Luma([255u8]));

    let quiet = u32::try_from(DEFAULT_QR_QUIET_ZONE_MODULES)
        .map_err(|_| PaymentError::Validation("Quiet zone QR tidak valid.".into()))?;

    for y in 0..module_count {
        for x in 0..module_count {
            if code[(x, y)] == Color::Dark {
                let px_x =
                    (u32::try_from(x).unwrap_or(0).saturating_add(quiet)).saturating_mul(scale);
                let px_y =
                    (u32::try_from(y).unwrap_or(0).saturating_add(quiet)).saturating_mul(scale);

                for dy in 0..scale {
                    for dx in 0..scale {
                        buffer.put_pixel(
                            px_x.saturating_add(dx),
                            px_y.saturating_add(dy),
                            Luma([0u8]),
                        );
                    }
                }
            }
        }
    }

    let mut png_bytes: Vec<u8> = Vec::new();
    let mut cursor = Cursor::new(&mut png_bytes);
    let encoder = PngEncoder::new(&mut cursor);
    encoder
        .write_image(buffer.as_raw(), img_size, img_size, ColorType::L8.into())
        .map_err(|err| PaymentError::Gateway(format!("Gagal mengenkode gambar QR PNG: {err}")))?;

    Ok(png_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emvco::SAMPLE_STATIC_QRIS;

    #[test]
    fn renders_crisp_svg_for_valid_qris_payload() {
        let svg_out = render_qr_svg(SAMPLE_STATIC_QRIS)
            .unwrap_or_else(|e| panic!("render_qr_svg should succeed: {e}"));
        assert!(svg_out.starts_with("<?xml") || svg_out.starts_with("<svg"));
        assert!(svg_out.contains("<svg"));
        assert!(svg_out.contains("</svg>"));
        assert!(svg_out.contains("#000000"));
        assert!(svg_out.contains("#FFFFFF"));
        assert!(!svg_out.to_ascii_lowercase().contains("<script"));
    }

    #[test]
    fn renders_high_res_png_with_valid_magic_bytes() {
        let png_bytes = render_qr_png(SAMPLE_STATIC_QRIS)
            .unwrap_or_else(|e| panic!("render_qr_png should succeed: {e}"));
        assert!(png_bytes.len() > 100);
        assert_eq!(&png_bytes[..8], &PNG_MAGIC_BYTES);

        // Verify PNG IHDR width/height bytes match high-res target (>= 1024px).
        let width =
            u32::from_be_bytes([png_bytes[16], png_bytes[17], png_bytes[18], png_bytes[19]]);
        let height =
            u32::from_be_bytes([png_bytes[20], png_bytes[21], png_bytes[22], png_bytes[23]]);
        assert_eq!(width, height);
        assert!(width >= DEFAULT_QR_PNG_MIN_SIZE_PX);
    }

    #[test]
    fn rejects_empty_qr_string_and_zero_min_size() {
        assert!(matches!(
            render_qr_svg("   "),
            Err(PaymentError::Validation(_))
        ));
        assert!(matches!(
            render_qr_png(""),
            Err(PaymentError::Validation(_))
        ));
        assert!(matches!(
            render_qr_png_with_min_size(SAMPLE_STATIC_QRIS, 0),
            Err(PaymentError::Validation(_))
        ));
    }
}
