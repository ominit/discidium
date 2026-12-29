mod readback;

use discidium_core::voice::Turn;
use discidium_video::{Matrix, Picture};
use rune::NativeSurface;
use rune::native_surface::{
    ByteFrame, ColorGamut, Format, Matrix as SourceMatrix, Orient, Transfer,
};

pub(crate) fn latest(
    surface: &NativeSurface,
    previous: Option<u64>,
) -> Result<Option<(u64, Picture)>, String> {
    let Some(frame) = surface.latest_video_frame() else {
        return Ok(None);
    };
    let id = frame.id();
    if previous == Some(id) {
        return Ok(None);
    }
    if frame.display_size().iter().any(|side| *side < 2) {
        return Err("The captured image is too small to stream".into());
    }
    let color = frame.color();
    let format = frame.format();
    let packed = matches!(format, Format::Bgra | Format::Bgrx | Format::Rgbx);
    if let Some(view) = frame.as_strided_bytes()
        && !frame.display().is_cropped()
        && frame.sample_aspect().is_square()
        && color.gamut == ColorGamut::Srgb
        && matches!(color.transfer, Transfer::Srgb | Transfer::Bt709)
        && color.matrix != SourceMatrix::Bt2020
        && (packed || matches!(format, Format::Nv12Video | Format::Nv12Full))
    {
        let [pixels, _] = &view.frame.planes;
        let size = frame.coded_size();
        let picture = if format == Format::Rgbx {
            rgb::<false>(size, pixels, view.stride_bytes)?
        } else if packed {
            rgb::<true>(size, pixels, view.stride_bytes)?
        } else {
            nv12(view.frame)?
        };
        return Ok(Some((id, upright(picture, frame.orient())?)));
    }
    Ok(readback::picture(&frame)?.map(|picture| (id, picture)))
}

fn picture([width, height]: [u32; 2], planes: [Vec<u8>; 2]) -> Picture {
    Picture {
        width,
        height,
        turn: Turn::Upright,
        matrix: Matrix::Bt601,
        full_range: false,
        planes,
    }
}

fn length(n: u32) -> Result<usize, String> {
    usize::try_from(n).map_err(|error| error.to_string())
}

fn sample(value: i32) -> u8 {
    u8::try_from(value.clamp(0, 255)).unwrap_or_default()
}

fn blocks(pair: &mut [u8]) -> impl Iterator<Item = (&mut [u8; 2], &mut [u8; 2])> {
    let (top, bottom) = pair.split_at_mut(pair.len() / 2);
    top.as_chunks_mut::<2>()
        .0
        .iter_mut()
        .zip(bottom.as_chunks_mut::<2>().0)
}

fn rgb<const BGR: bool>(
    [width, height]: [u32; 2],
    pixels: &[u8],
    stride: usize,
) -> Result<Picture, String> {
    let size = [width & !1, height & !1];
    let [w, h] = size;
    let width = length(w)?;
    let count = width * length(h)?;
    let mut luma = vec![0; count];
    let mut chroma = Vec::with_capacity(count / 2);
    let mut rows = pixels.chunks(stride);
    let mut row = || {
        rows.next()
            .and_then(|bytes| bytes.get(..width * 4))
            .map(|bytes| bytes.as_chunks::<4>().0.as_chunks::<2>().0)
            .ok_or("Incomplete row of captured pixels")
    };
    for pair in luma.chunks_exact_mut(width * 2) {
        for ((a, b), (y1, y2)) in row()?.iter().zip(row()?).zip(blocks(pair)) {
            let (mut red, mut green, mut blue) = (0, 0, 0);
            for (pixel, y) in a.iter().chain(b).zip(y1.iter_mut().chain(y2)) {
                let [first, g, third, _] = pixel.map(i32::from);
                let (r, b) = if BGR { (third, first) } else { (first, third) };
                *y = sample(16 + ((16_829 * r + 33_039 * g + 6_416 * b + 32_768) >> 16));
                red += r;
                green += g;
                blue += b;
            }
            let u = -9_714 * red - 19_071 * green + 28_785 * blue;
            let v = 28_785 * red - 24_103 * green - 4_682 * blue;
            chroma.push(sample(128 + ((u + 131_072) >> 18)));
            chroma.push(sample(128 + ((v + 131_072) >> 18)));
        }
    }
    Ok(picture(size, [luma, chroma]))
}

fn nv12(frame: &ByteFrame) -> Result<Picture, String> {
    let mut output = picture([frame.width, frame.height], frame.planes.clone());
    let full = frame.format == Format::Nv12Full;
    let bt709 = frame.color.matrix == SourceMatrix::Bt709;
    let [yy, yu, yv, uu, uv, vu, vv] = match (full, bt709) {
        (false, false) => return Ok(output),
        (true, false) => [14_071, 0, 0, 14_393, 0, 0, 14_393],
        (false, true) => [16_384, 1_627, 3_141, 16_218, -1_813, -1_187, 16_112],
        (true, true) => [14_071, 1_429, 2_759, 14_246, -1_593, -1_043, 14_153],
    };
    let width = length(frame.width)?;
    let [luma, chroma] = &mut output.planes;
    let rows = luma
        .chunks_exact_mut(width * 2)
        .zip(chroma.chunks_exact_mut(width));
    let black = if full { 0 } else { 16 };
    for (pair, chroma) in rows {
        for ((a, b), [cb, cr]) in blocks(pair).zip(chroma.as_chunks_mut::<2>().0) {
            let u = i32::from(*cb) - 128;
            let v = i32::from(*cr) - 128;
            let adjust = yu * u + yv * v + 8192;
            for y in a.iter_mut().chain(b) {
                *y = sample(16 + ((yy * (i32::from(*y) - black) + adjust) >> 14));
            }
            *cb = sample(128 + ((uu * u + uv * v + 8192) >> 14));
            *cr = sample(128 + ((vu * u + vv * v + 8192) >> 14));
        }
    }
    Ok(output)
}

fn upright(mut picture: Picture, orient: Orient) -> Result<Picture, String> {
    if orient == Orient::UP {
        return Ok(picture);
    }
    let width = length(picture.width)?;
    let height = length(picture.height)?;
    let [y, uv] = &mut picture.planes;
    *y = rotate::<1>(y, width, height, orient)?;
    *uv = rotate::<2>(uv, width / 2, height / 2, orient)?;
    [picture.width, picture.height] = orient.upright([picture.width, picture.height]);
    Ok(picture)
}

fn rotate<const N: usize>(
    plane: &[u8],
    width: usize,
    height: usize,
    orient: Orient,
) -> Result<Vec<u8>, String> {
    let [a, b, c, d] = orient.0;
    let (cols, rows) = if orient.swaps() {
        (height, width)
    } else {
        (width, height)
    };
    let mut result = Vec::with_capacity(plane.len());
    let (samples, _) = plane.as_chunks::<N>();
    for y in 0..rows {
        for x in 0..cols {
            let (col, row) = if orient.swaps() { (y, x) } else { (x, y) };
            let col = if a + b < 0 { width - 1 - col } else { col };
            let row = if c + d < 0 { height - 1 - row } else { row };
            let value = samples
                .get(row * width + col)
                .ok_or("Incomplete capture plane")?;
            result.extend_from_slice(value);
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests;
