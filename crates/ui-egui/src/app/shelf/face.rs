//! Restrict automatic tone adjustment to the detected face. Sample both cheeks
//! rather than assuming a particular skin colour or tinting clothing.
use super::Piece;

pub(super) fn adjust(piece: &Piece, target: [f32; 3], strength: f32) -> Result<Piece, String> {
    let [left, top, w, h] = piece.face.ok_or("얼굴이 감지되지 않았어요. 피부색 기억을 이용하세요.")?;
    let x0 = left.max(0.) as usize;
    let y0 = top.max(0.) as usize;
    let x1 = (left + w).ceil().min(piece.width as f32) as usize;
    let y1 = (top + h).ceil().min(piece.height as f32) as usize;
    let at = |x: usize, y: usize| (y * piece.width as usize + x) * 4;
    let mut sum = [0f64; 3];
    let mut n = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            let dx = ((x as f32 - left) / w - 0.5).abs();
            let dy = (y as f32 - top) / h;
            let i = at(x, y);
            let p = &piece.pixels[i..i + 4];
            if (0.17..0.31).contains(&dx) && (0.48..0.61).contains(&dy) && p[3] > 192 {
                for k in 0..3 {
                    sum[k] += f64::from(p[k]);
                }
                n += 1;
            }
        }
    }
    if n < 6 {
        return Err("볼의 색상을 읽기 어려워요. 피부색을 직접 지정하세요.".into());
    }
    let sample = sum.map(|c| (c / f64::from(n)) as f32);
    let mut result = piece.clone();
    let data = std::sync::Arc::make_mut(&mut result.pixels);
    for y in y0..y1 {
        for x in x0..x1 {
            let dx = ((x as f32 - left) / w - 0.5) * 2.1;
            let dy = ((y as f32 - top) / h - 0.51) * 2.;
            let edge = ((1. - dx * dx - dy * dy) * 4.).clamp(0., 1.);
            let i = at(x, y);
            let p = &mut data[i..i + 4];
            if edge == 0. || p[3] == 0 {
                continue;
            }
            let dist: f32 = (0..3).map(|k| (f32::from(p[k]) - sample[k]).powi(2)).sum();
            let weight = strength * edge * (-dist / 5500.).exp();
            for k in 0..3 {
                p[k] = (f32::from(p[k]) + (target[k] - sample[k]).clamp(-70., 70.) * weight).round().clamp(0., 255.) as u8;
            }
        }
    }
    Ok(result)
}
