// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The text in a picture, read by Windows itself (`Windows.Media.Ocr`, built into Windows 10 and
//! 11): on this computer, without the network, in the languages of the user that Windows has the
//! part for. Background threads only.

use std::path::Path;

use arke_core::thumbs::Thumbnail;
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode,
    ExifOrientationMode, SoftwareBitmap,
};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Storage::{FileAccessMode, StorageFile};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::core::{Array, HSTRING};

use crate::error::PlatformError;

/// Pictures smaller than this on their long side are doubled: the small letters of a screenshot
/// are read better so.
const SMALL: u32 = 2000;
/// Never larger than this on a side, 100 MB of pixels at most (the engine's own cap is 10000).
const LARGEST: u32 = 5000;

/// The text in the picture file `path`, line by line; empty when there is none.
/// [`PlatformError::Unsupported`]: Windows has no reader for the user's languages.
pub fn read_file(path: &Path) -> Result<String, PlatformError> {
    in_com(|| {
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?;
        let stream = file.OpenAsync(FileAccessMode::Read)?.join()?;
        let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
        let (width, height) = (decoder.PixelWidth()?.max(1), decoder.PixelHeight()?.max(1));
        let scale = scale_for(width.max(height));
        let sized = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
        let transform = BitmapTransform::new()?;
        transform.SetScaledWidth(sized(width))?;
        transform.SetScaledHeight(sized(height))?;
        let pixels = decoder
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Straight,
                &transform,
                ExifOrientationMode::RespectExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )?
            .join()?;
        let mut bgra: Array<u8> = pixels.DetachPixelData()?;
        // The size as it is seen: a photo taken sideways is turned.
        let turned = decoder.OrientedPixelWidth()? != width;
        let (width, height) = if turned {
            (sized(height), sized(width))
        } else {
            (sized(width), sized(height))
        };
        read(&mut bgra, width, height)
    })
}

/// [`read_file`] for a picture in memory: a page of a scanned PDF.
pub fn read_picture(picture: &Thumbnail) -> Result<String, PlatformError> {
    let mut bgra = picture.rgba.clone();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    in_com(|| read(&mut bgra, picture.width, picture.height))
}

fn in_com<T>(work: impl FnOnce() -> Result<T, PlatformError>) -> Result<T, PlatformError> {
    // SAFETY: this background thread's own COM init; CoUninitialize only on success.
    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let result = work();
    if com.is_ok() {
        // SAFETY: pairs with the successful CoInitializeEx above.
        unsafe { CoUninitialize() };
    }
    result
}

fn scale_for(longest: u32) -> f64 {
    if longest < SMALL {
        2.
    } else {
        (f64::from(LARGEST) / f64::from(longest)).min(1.)
    }
}

fn read(bgra: &mut [u8], width: u32, height: u32) -> Result<String, PlatformError> {
    // On white: black letters on nothing would be black on black.
    for pixel in bgra.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        if alpha < 255 {
            for part in &mut pixel[..3] {
                let over = u16::from(*part) * alpha + 255 * (255 - alpha);
                *part = (over / 255) as u8;
            }
            pixel[3] = 255;
        }
    }
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        // No engine comes back as a null, which is an error here.
        .map_err(|_none| PlatformError::Unsupported)?;
    let writer = DataWriter::new()?;
    writer.WriteBytes(bgra)?;
    let side = |side: u32| i32::try_from(side).map_err(|_large| PlatformError::Unsupported);
    let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
        &writer.DetachBuffer()?,
        BitmapPixelFormat::Bgra8,
        side(width)?,
        side(height)?,
        BitmapAlphaMode::Premultiplied,
    )?;
    let found = engine.RecognizeAsync(&bitmap)?.join()?;
    let mut text = String::new();
    for line in found.Lines()? {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&line.Text()?.to_string_lossy());
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_pictures_are_doubled_and_huge_ones_made_smaller() {
        assert!((scale_for(800) - 2.).abs() < f64::EPSILON);
        assert!((scale_for(3000) - 1.).abs() < f64::EPSILON);
        assert!((scale_for(10_000) - 0.5).abs() < f64::EPSILON);
    }

    /// The real reader, on a blank picture: no text, or no reader on this computer.
    #[test]
    fn a_blank_picture_has_no_text() {
        let blank = Thumbnail {
            width: 200,
            height: 100,
            rgba: vec![0; 200 * 100 * 4],
        };
        match read_picture(&blank) {
            Ok(text) => assert_eq!(text, ""),
            Err(PlatformError::Unsupported) => {}
            Err(e) => panic!("{e}"),
        }
    }
}
