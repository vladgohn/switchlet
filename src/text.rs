//! Labels, drawn by DirectWrite into plain alpha masks.

use crate::draw::Mask;
use std::mem::ManuallyDrop;
use windows::core::{Error, Interface, Result, BOOL, HSTRING};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Graphics::DirectWrite::*;

pub struct Font {
    factory: IDWriteFactory2,
    face: IDWriteFontFace1,
    units: f32,
    capital: f32,
}

impl Font {
    pub fn bold(family: &str) -> Result<Self> {
        unsafe {
            let factory: IDWriteFactory2 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut fonts: Option<IDWriteFontCollection> = None;
            let base: IDWriteFactory = factory.cast()?;
            base.GetSystemFontCollection(&mut fonts, false)?;
            let fonts = fonts.ok_or_else(|| Error::from_hresult(E_FAIL))?;
            let (mut index, mut exists) = (0, BOOL(0));
            fonts.FindFamilyName(&HSTRING::from(family), &mut index, &mut exists)?;
            if !exists.as_bool() {
                return Err(Error::new(E_FAIL, format!("font '{family}' is not installed")));
            }
            let font = fonts.GetFontFamily(index)?.GetFirstMatchingFont(
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_FONT_STRETCH_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
            )?;
            let face: IDWriteFontFace1 = font.CreateFontFace()?.cast()?;
            let mut metrics = DWRITE_FONT_METRICS::default();
            let plain: IDWriteFontFace = face.cast()?;
            plain.GetMetrics(&mut metrics);
            Ok(Self {
                factory,
                face,
                units: metrics.designUnitsPerEm as f32,
                capital: metrics.capHeight as f32,
            })
        }
    }

    /// Height of a capital letter at this font size.
    pub fn capital_height(&self, size: f32) -> f32 {
        self.capital * size / self.units
    }

    /// The mask is placed relative to the start of the baseline.
    pub fn mask(&self, text: &str, size: f32) -> Result<Mask> {
        unsafe {
            let chars: Vec<u32> = text.chars().map(|c| c as u32).collect();
            let n = chars.len();
            let mut glyphs = vec![0u16; n];
            self.face.GetGlyphIndices(chars.as_ptr(), n as u32, glyphs.as_mut_ptr())?;
            let mut metrics = vec![DWRITE_GLYPH_METRICS::default(); n];
            self.face.GetDesignGlyphMetrics(glyphs.as_ptr(), n as u32, metrics.as_mut_ptr(), false)?;
            let mut kerning = vec![0i32; n];
            let _ = self.face.GetKerningPairAdjustments(n as u32, glyphs.as_ptr(), kerning.as_mut_ptr());
            let advances: Vec<f32> = metrics
                .iter()
                .zip(&kerning)
                .map(|(m, k)| (m.advanceWidth as i32 + k) as f32 * size / self.units)
                .collect();
            let mut run = DWRITE_GLYPH_RUN {
                fontFace: ManuallyDrop::new(Some(self.face.cast()?)),
                fontEmSize: size,
                glyphCount: n as u32,
                glyphIndices: glyphs.as_ptr(),
                glyphAdvances: advances.as_ptr(),
                ..Default::default()
            };
            let analysis = self.factory.CreateGlyphRunAnalysis(
                &run,
                None,
                DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
                DWRITE_MEASURING_MODE_NATURAL,
                DWRITE_GRID_FIT_MODE_ENABLED,
                DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE,
                0.0,
                0.0,
            );
            ManuallyDrop::drop(&mut run.fontFace);
            let analysis = analysis?;
            let b = analysis.GetAlphaTextureBounds(DWRITE_TEXTURE_ALIASED_1x1)?;
            let (w, h) = (b.right - b.left, b.bottom - b.top);
            let mut data = vec![0u8; (w * h) as usize];
            if !data.is_empty() {
                analysis.CreateAlphaTexture(DWRITE_TEXTURE_ALIASED_1x1, &b, &mut data)?;
            }
            Ok(Mask { x: b.left, y: b.top, w, h, data })
        }
    }
}
