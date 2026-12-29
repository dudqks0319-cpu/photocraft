//! The helper lives beside the signed executable. Only the current layer's pixels
//! cross the pipes. The source path, clipboard and document remain untouched.
use super::{PhotocraftApp, Piece};
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};

pub(super) type Pending = Arc<Mutex<mpsc::Receiver<Result<Piece, String>>>>;

pub(super) fn start(app: &PhotocraftApp, ctx: egui::Context, single: bool) -> Result<Pending, String> {
    let state = app.session.active().ok_or("사진을 먼저 열어 주세요.")?;
    let layer = state.active_layer.and_then(|id| state.doc.layer(id)).and_then(|l| l.surface()).ok_or("인물이 있는 사진 레이어를 선택하세요.")?;
    let source = super::repair::Source::current(app).ok_or("마스크가 없는 원본 사진 레이어를 선택하세요.")?;
    let bounds = state.doc.bounds();
    let (w, h) = (bounds.width(), bounds.height());
    if w == 0 || h == 0 || w.max(h) > 32768 || u64::from(w) * u64::from(h) > 16_000_000 {
        return Err("자동 분리는 1,600만 화소 이하에서 사용할 수 있어요. 더 큰 사진은 필요한 부분을 먼저 잘라 주세요.".into());
    }
    let target = if single {
        let rect = state.doc.selection.as_ref().ok_or("먼저 네모로 원하는 사람의 얼굴이나 몸통을 선택하세요.")?.content_bounds().intersect(&bounds);
        if rect.is_empty() {
            return Err("사진 안에서 원하는 사람의 얼굴을 선택하세요.".into());
        }
        Some([rect.x0 - bounds.x0, rect.y0 - bounds.y0, rect.x1 - bounds.x0, rect.y1 - bounds.y0])
    } else {
        None
    };
    let helper = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("PortraitMask");
    if !helper.is_file() {
        return Err("인물 분리 도구가 없습니다. 주인공 찾기를 이용하세요.".into());
    }
    let surface = layer.clone();
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("portrait-mask".into())
        .spawn(move || {
            let rgba = photocraft_algo::selection::rgba8_image(&surface, bounds).into_flattened();
            let _ = tx.send(separate_with_source(&helper, w, h, rgba, target, Some(source)));
            ctx.request_repaint();
        })
        .map_err(|e| e.to_string())?;
    Ok(Arc::new(Mutex::new(rx)))
}

#[cfg(test)]
pub(super) fn separate(helper: &std::path::Path, w: u32, h: u32, pixels: Vec<u8>) -> Result<Piece, String> {
    separate_target(helper, w, h, pixels, None)
}

#[cfg(test)]
pub(super) fn separate_target(helper: &std::path::Path, w: u32, h: u32, pixels: Vec<u8>, target: Option<[i32; 4]>) -> Result<Piece, String> {
    separate_with_source(helper, w, h, pixels, target, None)
}

pub(super) fn separate_with_source(
    helper: &std::path::Path,
    w: u32,
    h: u32,
    mut pixels: Vec<u8>,
    target: Option<[i32; 4]>,
    source: Option<super::repair::Source>,
) -> Result<Piece, String> {
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 16_000_000 || pixels.len() != w as usize * h as usize * 4 {
        return Err("사진 크기를 확인하세요.".into());
    }
    let mut child = Command::new(helper)
        .args([w.to_string(), h.to_string()])
        .args(target.into_iter().flatten().map(|v| v.to_string()))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "인물 분리 도구를 실행할 수 없어요.")?;
    let Some(mut input) = child.stdin.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("사진을 전달할 수 없어요.".into());
    };
    let sent = input.write_all(&pixels);
    drop(input);
    let output = child.wait_with_output().map_err(|_| "인물 분리가 중단됐어요.")?;
    if output.status.code() == Some(6) {
        return Err("한 명을 구분하기 어려워요. 얼굴이나 몸통 안쪽만 작게 선택하세요.".into());
    }
    if output.status.code() == Some(3) {
        return Err("인물을 찾지 못했어요. 손으로 따기나 사물 선택을 이용하세요.".into());
    }
    if sent.is_err() || !output.status.success() || output.stdout.len() != 16 + pixels.len() / 4 {
        return Err("인물 분리에 실패했어요. 주인공 찾기로 다시 시도하세요.".into());
    }
    let mut face = [0f32; 4];
    for (dst, src) in face.iter_mut().zip(output.stdout[..16].chunks_exact(4)) {
        *dst = f32::from_le_bytes([src[0], src[1], src[2], src[3]]);
    }
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for (i, (p, &m)) in pixels.chunks_exact_mut(4).zip(&output.stdout[16..]).enumerate() {
        p[3] = ((u16::from(p[3]) * u16::from(m) + 127) / 255) as u8;
        if p[3] == 0 {
            p.fill(0);
        } else {
            let (x, y) = (i as u32 % w, i as u32 / w);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x + 1);
            y1 = y1.max(y + 1);
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return Err("사진 레이어에 보이는 인물이 없어요.".into());
    }
    let width = x1 - x0;
    let height = y1 - y0;
    for y in 0..height {
        let start = (((y + y0) * w + x0) * 4) as usize;
        pixels.copy_within(start..start + width as usize * 4, (y * width * 4) as usize);
    }
    pixels.truncate((width * height * 4) as usize);
    pixels.shrink_to_fit();
    let face =
        (face[2] > 0.0 && face[3] > 0.0).then_some([face[0] * w as f32 - x0 as f32, face[1] * h as f32 - y0 as f32, face[2] * w as f32, face[3] * h as f32]);
    let repair = source.map(|source| {
        let mut mask = Vec::with_capacity((width * height) as usize);
        for y in y0..y1 {
            let at = 16 + (y * w + x0) as usize;
            mask.extend_from_slice(&output.stdout[at..at + width as usize]);
        }
        let area = photocraft_geom::Rect::new(x0 as i32, y0 as i32, x1 as i32, y1 as i32);
        Arc::new(super::repair::Repair { source, area, mask })
    });
    Ok(Piece { width, height, pixels: Arc::new(pixels), face, preview: None, repair })
}
