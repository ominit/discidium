use qrcodegen::QrCodeEcc;

use super::*;

#[test]
fn runs_cover_every_module() {
    let qr = QrCode::encode_text("https://discord.com/ra/abc", QrCodeEcc::Low).unwrap();
    for y in 0..qr.size() {
        let drawn: Vec<bool> = runs(&qr, y)
            .into_iter()
            .flat_map(|(dark, length)| std::iter::repeat_n(dark, usize::from(length)))
            .collect();
        let expected: Vec<bool> = (0..qr.size()).map(|x| qr.get_module(x, y)).collect();
        assert_eq!(drawn, expected);
    }
}
