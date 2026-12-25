use discidium_voice::{Codec, Encoded, Turn};
use rust_h264::decoder::{ChromaFormat, Frame};
use rust_h264::nal::{NalUnitType, parse_annex_b, parse_sps_info};
use rust_h264::threading::ThreadedDecoder;
use tracing::debug;

use crate::{Matrix, Picture};

const MOST_PIXELS: u32 = 4_096 * 2_304;
const BT709: u8 = 1;
const THREADS: usize = 3;

#[derive(Debug, thiserror::Error)]
pub enum Problem {
    #[error(transparent)]
    H264(#[from] rust_h264::error::DecodeError),
    #[error(transparent)]
    Vp8(#[from] vp8_decoder::DecodeError),
    #[error("a picture of {0} by {1} is too large")]
    TooLarge(u32, u32),
    #[error("the picture has a color format this version can't show")]
    Format,
    #[error("the picture is incomplete")]
    Incomplete,
}

#[derive(Clone, Copy)]
struct Look {
    matrix: Matrix,
    full_range: bool,
}

const USUAL: Look = Look {
    matrix: Matrix::Bt601,
    full_range: false,
};

struct H264 {
    decoder: ThreadedDecoder,
    look: Look,
    unfinished: usize,
}

enum Inner {
    H264(Box<H264>),
    Vp8(Box<vp8_decoder::Decoder>),
}

impl Inner {
    fn new(codec: Codec) -> Self {
        match codec {
            Codec::H264 => Self::H264(Box::new(H264 {
                decoder: ThreadedDecoder::with_max_depth(THREADS, 1),
                look: USUAL,
                unfinished: 0,
            })),
            Codec::Vp8 => {
                let mut decoder = vp8_decoder::Decoder::new();
                decoder.set_max_pixels(u64::from(MOST_PIXELS));
                Self::Vp8(Box::new(decoder))
            }
        }
    }

    const fn codec(&self) -> Codec {
        match self {
            Self::H264(_) => Codec::H264,
            Self::Vp8(_) => Codec::Vp8,
        }
    }
}

#[derive(Default)]
pub struct Decoder(Option<Inner>);

impl Decoder {
    pub fn decode(&mut self, encoded: &Encoded, more: bool) -> Result<Option<Picture>, Problem> {
        let inner = match self.0.take() {
            Some(inner) if inner.codec() == encoded.codec => inner,
            Some(_) | None => Inner::new(encoded.codec),
        };
        match self.0.insert(inner) {
            Inner::H264(h264) => h264.decode(&encoded.data, encoded.turn, more),
            Inner::Vp8(vp8) => Ok(vp8
                .decode(&encoded.data)?
                .and_then(|picture| vp8_picture(&picture, encoded.turn))),
        }
    }
}

impl H264 {
    fn decode(&mut self, data: &[u8], turn: Turn, more: bool) -> Result<Option<Picture>, Problem> {
        let mut frames = Vec::new();
        let mut has_picture = false;
        for unit in parse_annex_b(data) {
            if unit.nal_unit_type == NalUnitType::Sps {
                let info = parse_sps_info(&unit)?;
                let (width, height) = (info.coded_width, info.coded_height);
                if width.saturating_mul(height) > MOST_PIXELS {
                    return Err(Problem::TooLarge(width, height));
                }
                self.look = Look {
                    matrix: if info.matrix == BT709 {
                        Matrix::Bt709
                    } else {
                        Matrix::Bt601
                    },
                    full_range: info.full_range,
                };
            }
            has_picture |= matches!(
                unit.nal_unit_type,
                NalUnitType::Slice | NalUnitType::SliceIdr
            );
            frames.extend(self.decoder.decode_nal(&unit)?);
        }
        self.unfinished += usize::from(has_picture);
        if !more {
            frames.extend(self.decoder.flush());
        }
        self.unfinished = self.unfinished.saturating_sub(frames.len());
        if !more && self.unfinished > 0 {
            return Err(Problem::Incomplete);
        }
        let newest = frames.pop();
        newest.map(|frame| self.picture(&frame, turn)).transpose()
    }

    fn picture(&self, frame: &Frame, turn: Turn) -> Result<Picture, Problem> {
        if frame.bit_depth != 8 || frame.chroma_format != ChromaFormat::Yuv420 {
            return Err(Problem::Format);
        }
        let stride = plane_size(frame.chroma_width());
        let look = self.look;
        let source = Planar {
            width: frame.width,
            height: frame.height,
            y: &frame.y,
            u: &frame.u,
            v: &frame.v,
            y_stride: plane_size(frame.width),
            uv_stride: stride,
        };
        source.picture(turn, look).ok_or(Problem::Incomplete)
    }
}

fn vp8_picture(picture: &vp8_decoder::Picture<'_>, turn: Turn) -> Option<Picture> {
    let source = Planar {
        width: picture.width,
        height: picture.height,
        y: picture.y,
        u: picture.u,
        v: picture.v,
        y_stride: picture.y_stride,
        uv_stride: picture.uv_stride,
    };
    let shown = source.picture(turn, USUAL);
    if shown.is_none() {
        debug!(picture.width, picture.height, "unusable picture");
    }
    shown
}

struct Planar<'a> {
    width: u32,
    height: u32,
    y: &'a [u8],
    u: &'a [u8],
    v: &'a [u8],
    y_stride: usize,
    uv_stride: usize,
}

fn plane_size(pixels: u32) -> usize {
    usize::try_from(pixels).unwrap_or(usize::MAX)
}

impl Planar<'_> {
    fn picture(&self, turn: Turn, look: Look) -> Option<Picture> {
        let (width, height) = (self.width & !1, self.height & !1);
        let (across, down) = (plane_size(width), plane_size(height));
        if across == 0 || down == 0 {
            return None;
        }
        let mut luma = Vec::with_capacity(across * down);
        for row in self.y.chunks(self.y_stride).take(down) {
            luma.extend_from_slice(row.get(..across)?);
        }
        let mut chroma = Vec::with_capacity(across * down / 2);
        let rows = self
            .u
            .chunks(self.uv_stride)
            .zip(self.v.chunks(self.uv_stride));
        for (u, v) in rows.take(down / 2) {
            let pairs = u.get(..across / 2)?.iter().zip(v.get(..across / 2)?);
            chroma.extend(pairs.flat_map(|(u, v)| [*u, *v]));
        }
        (luma.len() == across * down && chroma.len() == across * down / 2).then_some(Picture {
            width,
            height,
            turn,
            matrix: look.matrix,
            full_range: look.full_range,
            planes: [luma, chroma],
        })
    }
}

#[cfg(test)]
mod tests;
