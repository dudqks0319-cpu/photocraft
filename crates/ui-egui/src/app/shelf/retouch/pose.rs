//! Reuse the source photograph's eyes, nose and mouth without changing the pose layer.
use super::*;
use egui::{Pos2, Vec2, pos2};
use std::io::Write;
use std::process::{Command, Stdio};

struct Frame {
    mid: Pos2,
    across: Vec2,
    down: Vec2,
}
impl Frame {
    fn new([lx, ly, rx, ry, mx, my]: [f32; 6]) -> Result<Self, String> {
        let mid = pos2((lx + rx) * 0.5, (ly + ry) * 0.5);
        let across = pos2(rx, ry) - pos2(lx, ly);
        let down = pos2(mx, my) - mid;
        let d = across.length();
        let height = -down.dot(across.rot90()) / (d * d);
        if !mid.is_finite() || !d.is_finite() || d < 18. || !(0.52..=1.55).contains(&height) || down.dot(across).abs() > 0.45 * d * d {
            return Err("얼굴이 너무 작거나 옆을 향하고 있어요. 눈과 입이 잘 보이는 사진을 선택하세요.".into());
        }
        Ok(Self { mid, across, down })
    }
    fn point(&self, x: f32, y: f32) -> Pos2 {
        self.mid + self.across * x + self.down * y
    }
    fn local(&self, p: Pos2) -> (f32, f32) {
        let d = p - self.mid;
        let det = self.across.rot90().dot(self.down);
        (-d.dot(self.down.rot90()) / det, d.dot(self.across.rot90()) / det)
    }
}

struct Photo {
    width: usize,
    height: usize,
    pixels: Vec<[u8; 4]>,
    frame: Frame,
}
impl Photo {
    fn read(doc: &Document, helper: &std::path::Path) -> Result<Self, String> {
        if !eligible(doc) {
            return Err("한 명만 나온 RGB 8비트 단일 사진을 열어 주세요.".into());
        }
        let pixels = rgba8_image(doc.layers[0].surface().ok_or("사진 레이어가 없습니다.")?, doc.bounds());
        let width = doc.size.width as usize;
        let height = doc.size.height as usize;
        let mut child = Command::new(helper)
            .args([width.to_string(), height.to_string(), "anchors".to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "얼굴 감지 도구를 실행하지 못했어요.")?;
        let sent = child.stdin.take().is_some_and(|mut input| input.write_all(pixels.as_flattened()).is_ok());
        let out = child.wait_with_output().map_err(|_| "얼굴 분석이 중단됐어요.")?;
        if !sent || !out.status.success() || out.stdout.len() != 24 {
            return Err(format!("{}에서 얼굴 한 명의 눈과 입을 찾지 못했어요.", doc.name));
        }
        let frame = Frame::new(std::array::from_fn(|i| f32::from_le_bytes(out.stdout[4 * i..4 * i + 4].try_into().unwrap())))?;
        Ok(Self { width, height, pixels, frame })
    }
    fn sample(&self, x: f32, y: f32) -> Option<[f32; 3]> {
        let p = self.frame.point(x, y) - Vec2::splat(0.5);
        if !(0.0..(self.width - 1) as f32).contains(&p.x) || !(0.0..(self.height - 1) as f32).contains(&p.y) {
            return None;
        }
        let i = p.y as usize * self.width + p.x as usize;
        let (u, v) = (p.x.fract(), p.y.fract());
        let mut color = [0.; 3];
        for (k, a) in [(i, (1. - u) * (1. - v)), (i + 1, u * (1. - v)), (i + self.width, (1. - u) * v), (i + self.width + 1, u * v)] {
            let px = self.pixels[k];
            if px[3] < 250 {
                return None;
            }
            for c in 0..3 {
                color[c] += px[c] as f32 * a;
            }
        }
        Some(color)
    }
    fn cheek(&self, side: f32) -> Result<[f32; 3], String> {
        let mut values = [Vec::new(), Vec::new(), Vec::new()];
        for y in 0..9 {
            for x in 0..9 {
                if let Some(rgb) = self.sample(side * (0.34 + x as f32 * 0.035), 0.31 + y as f32 * 0.04) {
                    for c in 0..3 {
                        values[c].push(rgb[c]);
                    }
                }
            }
        }
        if values[0].len() < 30 {
            return Err("볼 주변이 가려져 있어요.".into());
        }
        Ok(values.map(|mut v| {
            v.sort_by(f32::total_cmp);
            v[v.len() / 2]
        }))
    }
}

fn eligible(doc: &Document) -> bool {
    doc.layers.len() == 1
        && doc.layers[0].visible
        && doc.layers[0].mask.is_none()
        && doc.layers[0].vector_mask.is_none()
        && doc.layers[0].surface().is_some()
        && doc.pixel_format() == PixelFormat::RGBA8
        && !doc.bounds().is_empty()
        && doc.size.area() <= 16_000_000
}

fn blend(a: &Photo, b: &Photo) -> Result<Surface, String> {
    let left = (a.cheek(-1.)?, b.cheek(-1.)?);
    let right = (a.cheek(1.)?, b.cheek(1.)?);
    let center = b.frame.mid;
    let pad = (b.frame.across.length() + b.frame.down.length() * 1.5).ceil();
    let rect = Rect::new(
        (center.x - pad).max(0.) as i32,
        (center.y - pad).max(0.) as i32,
        (center.x + pad).min(b.width as f32) as i32,
        (center.y + pad).min(b.height as f32) as i32,
    );
    if rect.is_empty() {
        return Err("얼굴 위치를 확인하세요.".into());
    }
    let mut pixels = vec![0u8; rect.size().area() as usize * 4];
    let mut count = 0;
    for (i, px) in pixels.chunks_exact_mut(4).enumerate() {
        let tx = rect.x0 as usize + i % rect.width() as usize;
        let ty = rect.y0 as usize + i / rect.width() as usize;
        let (x, y) = b.frame.local(pos2(tx as f32 + 0.5, ty as f32 + 0.5));
        let radius = ((x / 1.01).powi(2) + ((y - 0.32) / 1.12).powi(2)).sqrt();
        if radius >= 1. || b.pixels[ty * b.width + tx][3] < 250 {
            continue;
        }
        let Some(rgb) = a.sample(x, y) else { continue };
        let f = ((1. - radius) / 0.27).clamp(0., 1.);
        let s = (x + 0.5).clamp(0., 1.);
        let alpha = f * f * (3. - 2. * f);
        px[3] = (255. * alpha).round() as u8;
        if px[3] == 0 {
            continue;
        }
        count += 1;
        for c in 0..3 {
            let shift = (left.1[c] - left.0[c]) * (1. - s) + (right.1[c] - right.0[c]) * s;
            px[c] = (rgb[c] + shift.clamp(-52., 52.) * 0.92).round().clamp(0., 255.) as u8;
        }
    }
    if count < 100 {
        return Err("합성 가능한 얼굴 영역이 부족해요.".into());
    }
    let mut surface = Surface::from_interleaved(PixelFormat::RGBA8, rect, &pixels);
    surface.prune();
    Ok(surface)
}

pub(super) fn menu(app: &PhotocraftApp, ui: &mut egui::Ui, shelf: &mut Shelf) {
    ui.menu_button("다른 사진 얼굴 합성", |ui| {
        ui.label("현재 사진의 포즈를 유지하고 아래 사진에서 얼굴을 가져옵니다.");
        ui.label("각각 한 명이 나온 정면 사진을 열어 주세요. 눈·입과 양 볼 색을 맞춥니다.");
        let Some(st) = app.session.active() else { return };
        let Some(layer) = st.active_layer else { return };
        if !eligible(&st.doc) {
            ui.label("포즈 사진은 마스크 없는 단일 RGB 8비트 사진이어야 합니다.");
            return;
        }
        let mut found = false;
        for (index, src) in app.session.documents().iter().enumerate().filter(|(_, s)| s.opening != st.opening && eligible(&s.doc)) {
            found = true;
            if ui.button(format!("얼굴 가져오기 · {} · 탭 {}", src.doc.name, index + 1)).clicked() {
                let t = Target { opening: st.opening, doc: st.doc.id, layer, revision: st.revision };
                let from = src.doc.clone();
                let to = st.doc.clone();
                let source = (src.opening, src.revision);
                let ctx = ui.ctx().clone();
                shelf.message.clear();
                match enqueue(t, ctx, move |flag| {
                    let helper = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("PortraitMask");
                    let a = Photo::read(&from, &helper)?;
                    if flag.load(std::sync::atomic::Ordering::Relaxed) {
                        return Err("취소했어요.".into());
                    }
                    let b = Photo::read(&to, &helper)?;
                    Ok(Output::Face(blend(&a, &b)?, source))
                }) {
                    Ok(j) => shelf.retouch = Some(j),
                    Err(e) => shelf.message = e,
                }
                ui.close();
            }
        }
        if !found {
            ui.label("얼굴로 쓸 사진을 열고 포즈 사진 탭으로 돌아오세요.");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn landmarks_require_one_face_and_preserve_alignment() {
        let Some(root) = std::env::var_os("PHOTOCRAFT_PORTRAIT_FIXTURES").map(std::path::PathBuf::from) else { return };
        let helper = root.parent().unwrap().join("PortraitMask");
        let read = |name: &str| photocraft_io::import(name, &std::fs::read(root.join(name)).unwrap()).unwrap().document;
        let a = Photo::read(&read("astronaut.png"), &helper).unwrap();
        assert!(a.frame.mid.distance(pos2(225., 102.)) < 12.);
        assert!(a.frame.point(0., 1.).distance(pos2(225., 141.)) < 12.);
        let aligned = blend(&a, &a).unwrap();
        let pixels = rgba8_image(&aligned, Rect::new(0, 0, 512, 512));
        for y in 98..142 {
            for x in 205..245 {
                let k = y * 512 + x;
                assert!(pixels[k][3] > 0);
                for c in 0..3 {
                    assert!(pixels[k][c].abs_diff(a.pixels[k][c]) <= 1);
                }
            }
        }
        assert!(Photo::read(&read("group.jpg"), &helper).is_err());
        assert!(Photo::read(&read("rocket.jpg"), &helper).is_err());
    }

    #[test]
    fn pose_alignment_and_soft_edges() {
        let f = Frame::new([20., 30., 60., 20., 45., 65.]).unwrap();
        for (x, y) in [(0., 1.), (-0.5, 0.), (0.5, 0.)] {
            let (a, b) = f.local(f.point(x, y));
            assert!((a - x).abs() < 0.001 && (b - y).abs() < 0.001);
        }
        assert!(Frame::new([0.; 6]).is_err());
        let photo = |color| Photo { width: 100, height: 100, pixels: vec![color; 10000], frame: Frame::new([32., 40., 68., 40., 50., 76.]).unwrap() };
        let surface = blend(&photo([180, 100, 90, 255]), &photo([200, 120, 100, 255])).unwrap();
        let rgba = rgba8_image(&surface, Rect::new(0, 0, 100, 100));
        assert_eq!(rgba[0], [0; 4]);
        assert_eq!(rgba[4050], [198, 118, 99, 255]);
        assert!(rgba.iter().any(|p| p[3] > 0 && p[3] < 255));
    }
}
