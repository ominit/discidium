use rune::native_surface::ColorInfo;

use super::*;

#[test]
#[ignore = "checks the capture readback path with a local GPU"]
fn gpu_capture_keeps_colors_orientation_and_size_across_resizes() {
    let gpu = std::sync::Arc::new(rune::render::Gpu::test_headless().unwrap());
    rune::render::surface_gpu(&gpu);
    let surface = NativeSurface::new();
    for width in [8, 12, 12] {
        let row = [
            [0, 0, 255, 255].repeat(width / 2),
            [255, 0, 0, 255].repeat(width / 2),
        ]
        .concat();
        let frame = ByteFrame::new(
            u32::try_from(width).unwrap(),
            4,
            Format::Bgra,
            ColorInfo::default(),
            [row.repeat(4), vec![]],
        );
        surface
            .push_bytes_oriented(frame, 1, Orient::ROTATE_90_CW)
            .unwrap();
        let (_, reference) = latest(&surface, None).unwrap().unwrap();
        let result = readback::picture(&surface.latest_video_frame().unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(
            (result.width, result.height),
            (reference.width, reference.height)
        );
        for (got, expected) in result.planes.iter().zip(&reference.planes) {
            assert_eq!(got.len(), expected.len());
            assert!(
                got.iter().zip(expected).all(|(a, b)| a.abs_diff(*b) <= 2),
                "{got:?} != {expected:?}"
            );
        }
    }
}

fn camera() -> ByteFrame {
    ByteFrame::new(
        4,
        2,
        Format::Nv12Video,
        ColorInfo {
            matrix: SourceMatrix::Bt601,
            ..ColorInfo::default()
        },
        [vec![20, 21, 22, 23, 24, 25, 26, 27], vec![80, 90, 100, 110]],
    )
}

#[test]
fn only_the_newest_frame_is_sent_and_preview_mirroring_stays_local() {
    let surface = NativeSurface::new();
    assert_eq!(latest(&surface, None).unwrap(), None);
    surface.push_bytes(camera(), 0).unwrap();
    surface.set_mirrored(true);
    let (id, first) = latest(&surface, None).unwrap().unwrap();
    assert_eq!(id, 0);
    assert_eq!(first.planes, camera().planes);
    assert_eq!(latest(&surface, Some(id)).unwrap(), None);
    surface.push_bytes(camera(), 1).unwrap();
    surface.push_bytes(camera(), 2).unwrap();
    assert_eq!(latest(&surface, Some(id)).unwrap(), Some((2, first)));
    surface.clear();
    assert_eq!(latest(&surface, Some(2)).unwrap(), None);
}

#[test]
fn orientation_moves_chroma_pairs_with_their_luma() {
    let surface = NativeSurface::new();
    for (orient, size, y, uv) in [
        (
            Orient::ROTATE_90_CW,
            [2, 4],
            [24, 20, 25, 21, 26, 22, 27, 23],
            [80, 90, 100, 110],
        ),
        (
            Orient::ROTATE_270_CW,
            [2, 4],
            [23, 27, 22, 26, 21, 25, 20, 24],
            [100, 110, 80, 90],
        ),
        (
            Orient::FLIP_H,
            [4, 2],
            [23, 22, 21, 20, 27, 26, 25, 24],
            [100, 110, 80, 90],
        ),
    ] {
        surface.push_bytes_oriented(camera(), 5, orient).unwrap();
        let (_, image) = latest(&surface, None).unwrap().unwrap();
        assert_eq!([image.width, image.height], size);
        assert_eq!(image.turn, Turn::Upright);
        assert_eq!(image.planes, [y.to_vec(), uv.to_vec()]);
    }
}

#[test]
fn packed_rows_skip_padding_and_average_all_four_pixels_for_chroma() {
    for (format, red, blue) in [
        (Format::Bgra, [0, 0, 255, 255], [255, 0, 0, 255]),
        (Format::Bgrx, [0, 0, 255, 0], [255, 0, 0, 0]),
        (Format::Rgbx, [255, 0, 0, 0], [0, 0, 255, 0]),
    ] {
        let surface = NativeSurface::new();
        let row = [red, red, red, blue, blue].concat();
        let pixels = [row.clone(), vec![1; 4], row].concat();
        let frame = ByteFrame::new(5, 2, format, ColorInfo::default(), [pixels, vec![]]);
        surface
            .push_strided_bytes(frame.with_stride_bytes(24), 7)
            .unwrap();
        let (_, image) = latest(&surface, None).unwrap().unwrap();
        assert_eq!([image.width, image.height], [4, 2]);
        assert_eq!(
            image.planes,
            [
                vec![81, 81, 81, 41, 81, 81, 81, 41],
                vec![90, 240, 165, 175]
            ]
        );
    }
}

#[test]
fn vp8_uses_video_range_bt601_even_for_full_range_and_hd_cameras() {
    let surface = NativeSurface::new();
    let mut full = camera();
    full.format = Format::Nv12Full;
    full.planes = [[0, 255].repeat(4), vec![128; 4]];
    surface.push_bytes(full, 9).unwrap();
    let (_, image) = latest(&surface, None).unwrap().unwrap();
    assert_eq!(image.planes, [[16, 235].repeat(4), vec![128; 4]]);
    assert!(!image.full_range);
    let mut red = camera();
    red.color.matrix = SourceMatrix::Bt709;
    red.planes = [vec![63; 8], [102, 240].repeat(2)];
    surface.push_bytes(red, 10).unwrap();
    let (_, image) = latest(&surface, Some(9)).unwrap().unwrap();
    assert_eq!(image.planes, [vec![82; 8], [90, 240].repeat(2)]);
    assert_eq!(image.matrix, Matrix::Bt601);
}
