//! Temporary, per-window raster cutouts. Never serialize user photos.
mod face;
#[cfg(target_os = "macos")]
mod portrait;
mod repair;
mod retouch;
use super::PhotocraftApp;
use serde_json::json;
use std::sync::Arc;

#[derive(Clone)]
struct Piece {
    width: u32,
    height: u32,
    pixels: Arc<Vec<u8>>,
    face: Option<[f32; 4]>,
    preview: Option<egui::TextureHandle>,
    repair: Option<Arc<repair::Repair>>,
}

#[derive(Clone, Default)]
struct Shelf {
    pieces: Vec<Piece>,
    inspection: Option<Inspection>,
    retouch: Option<retouch::Pending>,
    #[cfg(target_os = "macos")]
    pending: Option<portrait::Pending>,
    shadow: u8,
    manual_angle: Option<i32>,
    sample: Option<[f32; 3]>,
    strength: u8,
    message: String,
}

fn average(bytes: &[u8]) -> Option<[f32; 3]> {
    let mut sum = [0_f64; 3];
    let mut weight = 0_f64;
    for p in bytes.chunks_exact(4) {
        let alpha = f64::from(p[3]);
        for k in 0..3 {
            sum[k] += f64::from(p[k]) * alpha;
        }
        weight += alpha;
    }
    (weight > 0.0).then(|| sum.map(|v| (v / weight) as f32))
}

fn apply_tone(bytes: &mut [u8], from: [f32; 3], to: [f32; 3], amount: f32, local: bool) {
    for p in bytes.chunks_exact_mut(4) {
        if p[3] == 0 {
            continue;
        }
        let distance: f32 = (0..3).map(|k| (f32::from(p[k]) - from[k]).powi(2)).sum();
        let mix = if local { amount * (-distance / 6500.0).exp() } else { amount };
        for k in 0..3 {
            p[k] = (f32::from(p[k]) + (to[k] - from[k]) * mix).round().clamp(0.0, 255.0) as u8;
        }
    }
}

fn capture(app: &PhotocraftApp) -> Result<Piece, String> {
    let state = app.session.active().ok_or("사진을 먼저 열어 주세요.")?;
    let doc = &state.doc;
    let selection = doc.selection.as_ref().ok_or("먼저 사진에서 영역을 선택하세요.")?;
    let current = state.active_layer.and_then(|id| doc.layer(id)).ok_or("사진 레이어를 선택하세요.")?;
    if !current.visible {
        return Err("숨긴 레이어에서는 담을 수 없습니다.".into());
    }
    let layer = current.surface().ok_or("사진 또는 그림 레이어를 선택하세요.")?;
    let b = selection.content_bounds().intersect(&doc.bounds());
    let (width, height) = (b.width(), b.height());
    if u64::from(width) * u64::from(height) > 16_000_000 {
        return Err("조각 한 개는 1600만 화소 이하로 선택하세요.".into());
    }
    let mut pixels = if current.mask.is_some() || current.vector_mask.is_some() {
        // Never lift the underlying photograph through a mask.
        let isolated = repair::isolate(doc, current);
        let mut rgba = Vec::with_capacity(b.size().area() as usize * 4);
        let rows = (512_000 / width.max(1)).max(1) as i32;
        for y in (b.y0..b.y1).step_by(rows as usize) {
            let band = photocraft_geom::Rect::new(b.x0, y, b.x1, y.saturating_add(rows).min(b.y1));
            let mut bytes = photocraft_compose::render(&isolated, band).to_rgba8().pixels;
            for (px, alpha) in bytes.chunks_exact_mut(4).zip(photocraft_algo::selection::mask_from_surface(Some(selection), band)) {
                px[3] = (f32::from(px[3]) * alpha).round() as u8;
            }
            rgba.extend_from_slice(&bytes);
        }
        rgba
    } else {
        let clip = photocraft_engine::edit_cmds::lift(layer, Some(selection), doc.bounds()).map_err(|err| err.to_string())?;
        photocraft_algo::selection::rgba8_image(&clip.surface, b).into_flattened()
    };
    for p in pixels.chunks_exact_mut(4).filter(|p| p[3] == 0) {
        p.fill(0);
    }
    if !pixels.chunks_exact(4).any(|p| p[3] != 0) {
        return Err("선택한 레이어가 투명합니다.".into());
    }
    let repair = repair::Source::current(app).map(|source| {
        let mask = photocraft_algo::selection::mask_from_surface(Some(selection), b).into_iter().map(|v| (v.clamp(0., 1.) * 255.).round() as u8).collect();
        Arc::new(repair::Repair { source, area: b, mask })
    });
    Ok(Piece { width, height, pixels: Arc::new(pixels), face: None, preview: None, repair })
}

fn fit(piece: &Piece, bounds: photocraft_geom::Rect) -> Piece {
    use photocraft_algo::resample::{Resample, resize_surface_in_canvas};
    let scale = (f64::from(bounds.width()) / f64::from(piece.width)).min(f64::from(bounds.height()) / f64::from(piece.height)) * 0.88;
    if scale >= 1.0 {
        return piece.clone();
    }
    let width = (f64::from(piece.width) * scale).round().max(1.) as u32;
    let height = (f64::from(piece.height) * scale).round().max(1.) as u32;
    let r = photocraft_geom::Rect::new(0, 0, piece.width as i32, piece.height as i32);
    let original = photocraft_raster::Surface::from_interleaved(photocraft_color::PixelFormat::RGBA8, r, &piece.pixels);
    let small = resize_surface_in_canvas(&original, scale, scale, Resample::Lanczos, r);
    let pixels = photocraft_algo::selection::rgba8_image(&small, photocraft_geom::Rect::new(0, 0, width as i32, height as i32)).into_flattened();
    Piece { width, height, pixels: Arc::new(pixels), face: None, preview: None, repair: None }
}

fn paste(app: &mut PhotocraftApp, piece: &Piece, tone: Option<([f32; 3], [f32; 3], f32, bool)>) -> Result<(), String> {
    if app.session.clipboard_busy().is_some() {
        return Err("복사가 끝난 다음 다시 시도하세요.".into());
    }
    let mut pixels = Arc::clone(&piece.pixels);
    if let Some((from, to, amount, local)) = tone {
        apply_tone(Arc::make_mut(&mut pixels).as_mut_slice(), from, to, amount, local);
    }
    let r = photocraft_geom::Rect::new(0, 0, piece.width as i32, piece.height as i32);
    let mut surface = photocraft_raster::Surface::from_interleaved(photocraft_color::PixelFormat::RGBA8, r, pixels.as_slice());
    surface.prune();
    let clip = photocraft_engine::edit_cmds::Clip {
        components: None,
        surface,
        bounds: r,
        layers: None,
        resolution: None,
        source: None,
        svg: None,
        board: None,
        canvas: None,
    };
    let old = (*app.session.clipboard).replace(clip);
    app.clip_read_for_paste = true;
    // A shelf piece always becomes a new layer, even after editing a mask.
    let result = app.run("edit.paste", json!({"target":"pixels"}));
    app.clip_read_for_paste = false;
    *app.session.clipboard = old;
    result.map(|_| ())
}

#[derive(Clone)]
struct Inspection {
    texture: egui::TextureHandle,
    backdrop: usize,
    label: String,
}

fn inspect(ctx: &egui::Context, inspection: &mut Inspection) -> bool {
    let mut visible = true;
    let room = ctx.content_rect().size();
    let size = inspection.texture.size_vec2();
    let scale = ((room.x - 60.) / size.x).min((room.y - 150.) / size.y).clamp(0.05, 1.5);
    egui::Window::new(inspection.label.as_str())
        .id(egui::Id::unique("studio-cutout-preview"))
        .collapsible(false)
        .resizable(false)
        .open(&mut visible)
        .default_pos(ctx.content_rect().center() - size * scale * 0.5 - egui::vec2(0., 40.))
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (i, label) in ["어두운 배경", "밝은 배경", "초록 배경"].iter().enumerate() {
                    ui.selectable_value(&mut inspection.backdrop, i, *label);
                }
            });
            let color = [egui::Color32::from_gray(26), egui::Color32::WHITE, egui::Color32::from_rgb(22, 176, 108)][inspection.backdrop];
            egui::Frame::NONE.fill(color).show(ui, |ui| {
                ui.image((inspection.texture.id(), size * scale));
            });
        });
    visible
}

fn preview(piece: &Piece, ctx: &egui::Context, limit: usize) -> egui::TextureHandle {
    let width = piece.width as usize;
    let height = piece.height as usize;
    let step = width.max(height).div_ceil(limit).max(1);
    let size = [width.div_ceil(step), height.div_ceil(step)];
    let mut thumbnail = Vec::with_capacity(size[0] * size[1] * 4);
    for y in (0..height).step_by(step) {
        for x in (0..width).step_by(step) {
            let at = (y * width + x) * 4;
            thumbnail.extend_from_slice(&piece.pixels[at..at + 4]);
        }
    }
    ctx.load_texture("studio-cutout", egui::ColorImage::from_rgba_unmultiplied(size, &thumbnail), egui::TextureOptions::LINEAR)
}

fn retained_bytes(piece: &Piece) -> usize {
    piece.pixels.len() + piece.repair.as_ref().map_or(0, |r| r.mask.len())
}

fn store(shelf: &mut Shelf, result: Result<Piece, String>, automatic: bool) {
    shelf.message = match result {
        Ok(p) if shelf.pieces.len() < 8 && shelf.pieces.iter().map(retained_bytes).sum::<usize>() + retained_bytes(&p) <= 128_000_000 => {
            let detected = p.face.is_some();
            shelf.pieces.push(p);
            if automatic && detected {
                "인물과 얼굴을 찾았어요. 배경 사진에서 조각 메뉴를 여세요.".into()
            } else if automatic {
                "인물을 담았어요. 얼굴색은 직접 지정할 수 있어요.".into()
            } else {
                "담았습니다. 다른 사진을 열고 사진 합치기에서 조각을 선택하세요.".into()
            }
        }
        Ok(_) => "보관함이 가득 찼어요. 먼저 조각을 지워 주세요.".into(),
        Err(e) => e,
    };
}

#[cfg(target_os = "macos")]
fn automatic(app: &PhotocraftApp, ui: &mut egui::Ui, shelf: &mut Shelf) {
    use std::sync::mpsc::TryRecvError;
    if let Some(job) = &shelf.pending {
        let result = match job.lock().map(|rx| rx.try_recv()) {
            Ok(Ok(piece)) => Some(piece),
            Ok(Err(TryRecvError::Empty)) => None,
            _ => Some(Err("인물 분리가 중단됐어요.".into())),
        };
        if let Some(piece) = result {
            shelf.pending = None;
            store(shelf, piece, true);
        }
    }
    if shelf.pending.is_some() {
        ui.spinner();
        ui.label("인물 분리 중…");
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(150));
    } else {
        let all = ui.button("인물 자동으로 따기").on_hover_text("현재 레이어의 모든 인물을 Mac에서 분리합니다.").clicked();
        let one = ui.button("선택한 한 명 따기").on_hover_text("부분 따기에서 네모로 원하는 얼굴이나 몸통 안쪽을 먼저 선택하세요.").clicked();
        if !all && !one {
            return;
        }
        if shelf.pieces.len() >= 8 {
            shelf.message = "먼저 보관함에서 조각을 지워 주세요.".into();
        } else {
            match portrait::start(app, ui.ctx().clone(), one) {
                Ok(job) => {
                    shelf.pending = Some(job);
                    shelf.message.clear();
                }
                Err(e) => shelf.message = e,
            }
        }
    }
}

fn light_angle(background: &photocraft_raster::Surface, bounds: photocraft_geom::Rect) -> Option<i32> {
    let mut total = 0_f64;
    let (mut x, mut y, mut count) = (0_f64, 0_f64, 0);
    for j in 0..20 {
        for i in 0..20 {
            let u = (i as f64 + 0.5) / 20.0;
            let v = (j as f64 + 0.5) / 20.0;
            let p = background.rgba(bounds.x0 + (u * f64::from(bounds.width())) as i32, bounds.y0 + (v * f64::from(bounds.height())) as i32);
            if p[3] < 0.5 {
                continue;
            }
            let value = f64::from(0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]).clamp(0., 1.).powi(2);
            x += (u - 0.5) * value;
            y += (0.5 - v) * value;
            total += value;
            count += 1;
        }
    }
    if count < 200 || total < 1.0 || x.hypot(y) < total * 0.045 {
        return None;
    }
    Some(y.atan2(x).to_degrees().round() as i32)
}

#[cfg(test)]
fn shadow(app: &mut PhotocraftApp, opacity: u8) -> Result<(), String> {
    apply_shadow(app, opacity, None).map(|_| ())
}

fn apply_shadow(app: &mut PhotocraftApp, opacity: u8, manual: Option<i32>) -> Result<String, String> {
    let state = app.session.active().ok_or("사진을 먼저 열어 주세요.")?;
    let layer = state.active_layer.and_then(|id| state.doc.layer(id)).ok_or("조각 레이어를 선택하세요.")?;
    if state.doc.is_background(layer.id) || layer.surface().is_none() {
        return Err("붙여 넣은 사진 레이어를 먼저 선택하세요.".into());
    }
    let b = state.doc.bounds();
    let unit = (b.width().min(b.height()) / 100).clamp(2, 50);
    let estimated = if manual.is_none() {
        state
            .doc
            .layers
            .iter()
            .rev()
            .skip_while(|l| l.id != layer.id)
            .skip(1)
            .find(|l| l.visible && l.surface().is_some())
            .and_then(|l| l.surface())
            .and_then(|surface| light_angle(surface, b))
    } else {
        None
    };
    let angle = manual.or(estimated).unwrap_or(120);
    let method = if manual.is_some() {
        "직접 지정"
    } else if estimated.is_some() {
        "배경 밝기 기준"
    } else {
        "밝기 차이가 작아 기본값"
    };
    app.run("layer.layerStyle.dropShadow", json!({"useGlobalLight":false,"angle":angle,"opacity":opacity,"distance":unit,"size":unit*2,"color":"#000000"}))?;
    Ok(format!("그림자 적용 · 빛 방향 {angle}° ({method})"))
}

pub(super) fn show(app: &mut PhotocraftApp, ui: &mut egui::Ui, tab: usize) {
    let id = egui::Id::unique("easy.photo.shelf");
    let mut shelf = ui.ctx().data(|d| d.get_temp::<Shelf>(id)).unwrap_or_else(|| Shelf { strength: 40, shadow: 28, ..Default::default() });
    ui.horizontal_wrapped(|ui| {
        if ui.max_rect().width() < 1100. {
            ui.spacing_mut().slider_width = 86.;
        }
        ui.strong("조각 보관함");
        #[cfg(target_os = "macos")]
        automatic(app, ui, &mut shelf);
        if ui.button("선택 부분 담기").clicked() {
            store(&mut shelf, capture(app), false);
        }
        if ui.button("선택한 피부색 기억").clicked() {
            shelf.message = match capture(app) {
                Ok(p) => {
                    shelf.sample = average(&p.pixels);
                    "배경에서 원하는 피부색을 작게 선택하세요.".into()
                }
                Err(e) => e,
            };
        }
        ui.add(egui::Slider::new(&mut shelf.strength, 0..=100).text("색 보정 강도"));
        if let Some(sample) = shelf.sample {
            ui.colored_label(egui::Color32::from_rgb(sample[0] as u8, sample[1] as u8, sample[2] as u8), "●").on_hover_text("기억한 피부색");
        }
        if !shelf.pieces.is_empty() || shelf.sample.is_some() {
            ui.menu_button("보관함 비우기", |ui| {
                if ui.button("조각과 색상 표본 모두 삭제").clicked() {
                    shelf.pieces.clear();
                    shelf.inspection = None;
                    #[cfg(target_os = "macos")]
                    {
                        shelf.pending = None;
                    }
                    shelf.sample = None;
                    shelf.message.clear();
                    ui.close();
                }
            });
        }
        if tab == 1 {
            ui.menu_button("그림자 설정", |ui| {
                ui.add(egui::Slider::new(&mut shelf.shadow, 1..=80).text("그림자 농도"));
                let mut auto = shelf.manual_angle.is_none();
                if ui.checkbox(&mut auto, "배경 밝기로 빛 방향 추정").changed() {
                    shelf.manual_angle = if auto { None } else { Some(120) };
                }
                if let Some(angle) = &mut shelf.manual_angle {
                    ui.add(egui::Slider::new(angle, -180..=180).text("빛 방향").suffix("°"));
                }
                ui.label("설정을 마친 뒤 그림자 적용을 누르세요.");
            });
            if ui.button("그림자 적용").clicked() {
                shelf.message = apply_shadow(app, shelf.shadow, shelf.manual_angle).unwrap_or_else(|e| e);
            }
        } else {
            ui.small("임시 보관 · 최대 8개 · 8비트 RGBA");
        }
    });
    retouch::controls(app, ui, &mut shelf);
    repair::controls(app, ui, &mut shelf);
    let mut remove = None;
    ui.horizontal_wrapped(|ui| {
        for (i, piece) in shelf.pieces.iter_mut().enumerate() {
            if piece.preview.is_none() {
                piece.preview = Some(preview(piece, ui.ctx(), 120));
            }
            if let Some(texture) = &piece.preview {
                let size = texture.size_vec2();
                ui.image((texture.id(), size * (30.0 / size.max_elem()))).on_hover_ui(|ui| {
                    ui.image((texture.id(), size));
                });
            }
            ui.menu_button(format!("조각 {} · {}×{}", i + 1, piece.width, piece.height), |ui| {
                if ui.button("크게 미리보기").clicked() {
                    shelf.inspection = Some(Inspection {
                        texture: preview(piece, ui.ctx(), 1280),
                        backdrop: 0,
                        label: format!("조각 {} 미리보기 · {}×{}", i + 1, piece.width, piece.height),
                    });
                    ui.close();
                }
                if let Some(repair) = &piece.repair {
                    ui.menu_button("누끼 수정 사본", |ui| {
                        ui.label("원본은 그대로 두고 새 탭에서 수정합니다.");
                        ui.label("PSD·작업 파일에는 숨긴 배경도 포함됩니다.");
                        if ui.button("원본 배경을 포함해 열기").clicked() {
                            shelf.message =
                                repair::open(app, repair).map_or_else(|e| e, |()| "부분 따기에서 고칠 곳을 선택하고 복원 또는 숨기기를 누르세요.".into());
                            ui.close();
                        }
                    });
                }
                if ui.button("배경 크기에 맞춰 붙이기").on_hover_text("큰 조각만 비율을 유지해 줄여요. 보관함 원본은 그대로 남아요.").clicked()
                {
                    if let Some(state) = app.session.active() {
                        let resized = fit(piece, state.doc.bounds());
                        shelf.message = paste(app, &resized, None).map_or_else(|e| e, |()| "붙였습니다. 위치 이동으로 배치하세요.".into());
                    }
                    ui.close();
                }
                for (kind, label) in ["그대로 붙이기", "선택한 주변색에 맞춰 붙이기", "기억한 피부색만 맞춰 붙이기"].iter().enumerate()
                {
                    if ui.button(*label).clicked() {
                        let result = (|| -> Result<(), String> {
                            let tone = if kind == 0 {
                                None
                            } else {
                                let from = if kind == 2 {
                                    shelf.sample.ok_or("조각의 피부색을 먼저 기억해 주세요.")?
                                } else {
                                    average(&piece.pixels).ok_or("색상 없음")?
                                };
                                let reference = capture(app)?;
                                let to = average(&reference.pixels).ok_or("배경 표본을 선택하세요.")?;
                                Some((from, to, f32::from(shelf.strength) / 100.0, kind == 2))
                            };
                            paste(app, piece, tone)
                        })();
                        shelf.message = result.map_or_else(|e| e, |()| "붙였습니다. 위치 이동과 크기 조절을 사용하세요.".into());
                        ui.close();
                    }
                }
                if piece.face.is_some()
                    && ui
                        .button("얼굴만 자동 보정해 붙이기")
                        .on_hover_text("배경 사진에서 원하는 피부색을 작게 선택하세요. 가장 큰 얼굴의 볼을 기준으로 맞춥니다.")
                        .clicked()
                {
                    let result = (|| -> Result<(), String> {
                        let target = average(&capture(app)?.pixels).ok_or("배경에서 원하는 피부색을 작게 선택하세요.")?;
                        let adjusted = face::adjust(piece, target, f32::from(shelf.strength) / 100.)?;
                        paste(app, &adjusted, None)
                    })();
                    shelf.message = result.map_or_else(|e| e, |()| "얼굴색을 맞춰 붙였습니다.".into());
                    ui.close();
                }
                if ui.button("보관함에서 삭제").clicked() {
                    remove = Some(i);
                    ui.close();
                }
            });
        }
        if !shelf.message.is_empty() {
            ui.label(&shelf.message);
        }
    });
    if let Some(i) = remove {
        shelf.pieces.remove(i);
        shelf.inspection = None;
        shelf.message.clear();
    }
    if let Some(view) = &mut shelf.inspection
        && !inspect(ui.ctx(), view)
    {
        shelf.inspection = None;
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, shelf));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn easy_ko_tone_preserves_alpha_and_unrelated_colours() {
        let mut px = [180, 90, 80, 127, 0, 255, 0, 255, 1, 2, 3, 0];
        apply_tone(&mut px, [180., 90., 80.], [120., 110., 90.], 0.5, true);
        assert_eq!(px, [150, 100, 85, 127, 0, 255, 0, 255, 1, 2, 3, 0]);
        assert_eq!(average(&[0, 0, 0, 0]), None);
    }
    #[test]
    fn easy_ko_paste_adds_layer() {
        let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), Default::default());
        app.run("file.new", json!({"width":64,"height":64,"background":"white"})).unwrap();
        app.run("select.rect", json!({"x":1,"y":1,"width":10,"height":12})).unwrap();
        let p = capture(&app).unwrap();
        assert!(app.session.clipboard.is_none());
        let count = app.session.active().unwrap().doc.layers.len();
        paste(&mut app, &p, None).unwrap();
        assert!(app.session.active().unwrap().doc.layers.len() > count);
        assert!(app.session.clipboard.is_none());
    }
}

#[cfg(test)]
mod photo_tests {
    use super::*;

    #[test]
    fn easy_ko_photo_roundtrip() {
        let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), Default::default());
        let dir = std::env::var_os("PHOTOCRAFT_KO_FIXTURES").map(std::path::PathBuf::from);
        let open = |app: &mut PhotocraftApp, name: &str| {
            if let Some(root) = &dir {
                let bytes = std::fs::read(root.join(name)).unwrap();
                app.session.add_document(photocraft_io::import(name, &bytes).unwrap().document, None);
                app.sync_views();
            } else {
                app.run("file.new", json!({"width":512,"height":512,"background":"white"})).unwrap();
            }
        };
        open(&mut app, "astronaut.png");
        assert!(capture(&app).is_err());
        app.run("select.lasso",json!({"points":[[22,485],[26,317],[57,258],[115,209],[131,160],[184,149],[181,131],[154,100],[154,62],[193,27],[234,16],[282,36],[302,85],[268,135],[254,172],[303,231],[345,262],[361,344],[304,388],[276,484]]})).unwrap();
        let piece = capture(&app).unwrap();
        assert!(piece.pixels.chunks_exact(4).any(|p| p[3] == 0));
        assert!(piece.pixels.chunks_exact(4).any(|p| p[3] == 255));
        app.run("select.rect", json!({"x":188,"y":113,"width":10,"height":10})).unwrap();
        let from = average(&capture(&app).unwrap().pixels).unwrap();
        open(&mut app, "rocket.jpg");
        app.run("select.rect", json!({"x":180,"y":220,"width":32,"height":32})).unwrap();
        let to = average(&capture(&app).unwrap().pixels).unwrap();
        app.run("select.deselect", json!({})).unwrap();
        let count = app.session.active().unwrap().doc.layers.len();
        paste(&mut app, &piece, Some((from, to, 0.35, true))).unwrap();
        assert_eq!(app.session.active().unwrap().doc.layers.len(), count + 1);
        app.run("edit.undo", json!({})).unwrap();
        assert_eq!(app.session.active().unwrap().doc.layers.len(), count);
        app.run("edit.redo", json!({})).unwrap();
        assert_eq!(app.session.active().unwrap().doc.layers.len(), count + 1);
        app.run("edit.transform", json!({"scaleX":72,"scaleY":72,"rotate":-5,"dx":-96,"dy":38})).unwrap();
        app.run("select.rect", json!({"x":16,"y":12,"width":480,"height":400})).unwrap();
        app.run("layer.layerMask.revealSelection", json!({})).unwrap();
        assert!(app.session.active().unwrap().doc.selection.is_none());
        app.run("layer.new.layer", json!({"name":"윤곽선"})).unwrap();
        app.run("paint.pencil", json!({"points":[[28,40],[88,90],[128,42]],"size":4,"color":"#103050"})).unwrap();
        let doc = &app.session.active().unwrap().doc;
        for name in ["result.psd", "result.png", "result.pcraft"] {
            let bytes = photocraft_io::export(doc, name, &Default::default()).unwrap().bytes;
            let reopened = photocraft_io::import(name, &bytes).unwrap().document;
            assert_eq!(reopened.bounds(), doc.bounds());
            if name != "result.png" {
                assert_eq!(reopened.layers.len(), count + 2);
                assert!(reopened.layers.iter().any(|l| l.mask.is_some()));
            }
            if let Some(root) = &dir {
                std::fs::write(root.join(name), bytes).unwrap();
            }
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod portrait_tests {
    use super::*;

    #[test]
    fn studio_face_preserves_clothes_and_alpha() {
        let p = Piece {
            width: 100,
            height: 150,
            pixels: Arc::new([164, 123, 102, 231].repeat(15000)),
            face: Some([10., 10., 80., 80.]),
            preview: None,
            repair: None,
        };
        let adjusted = face::adjust(&p, [200., 150., 140.], 0.5).unwrap();
        assert_ne!(&p.pixels[20200..20203], &adjusted.pixels[20200..20203]);
        assert_eq!(&p.pixels[36000..], &adjusted.pixels[36000..]);
        assert!(p.pixels.chunks_exact(4).zip(adjusted.pixels.chunks_exact(4)).all(|(a, b)| a[3] == b[3]));
        assert_eq!(*face::adjust(&p, [0., 0., 0.], 0.).unwrap().pixels, *p.pixels);
    }

    #[test]
    fn studio_lighting_follows_the_bright_side_and_rejects_flat_light() {
        let rect = photocraft_geom::Rect::new(0, 0, 40, 40);
        let estimate = |lit: &dyn Fn(usize, usize) -> bool| {
            let data: Vec<u8> = (0..1600).flat_map(|i| if lit(i % 40, i / 40) { [240, 240, 240, 255] } else { [20, 20, 20, 255] }).collect();
            let surface = photocraft_raster::Surface::from_interleaved(photocraft_color::PixelFormat::RGBA8, rect, &data);
            light_angle(&surface, rect)
        };
        assert_eq!(estimate(&|_, _| true), None);
        assert!(estimate(&|x, _| x < 20).unwrap().abs() > 170);
        assert!(estimate(&|x, _| x >= 20).unwrap().abs() < 10);
        assert!((estimate(&|_, y| y < 20).unwrap() - 90).abs() < 10);
    }

    #[test]
    fn studio_shadow_roundtrip() {
        let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), Default::default());
        app.run("file.new", json!({"width":240,"height":160,"background":"white"})).unwrap();
        assert!(shadow(&mut app, 30).is_err());
        let p = Piece { width: 320, height: 320, pixels: Arc::new([60, 90, 120, 255].repeat(320 * 320)), face: None, preview: None, repair: None };
        let reduced = fit(&p, app.session.active().unwrap().doc.bounds());
        assert!(reduced.width < 160 && reduced.width == reduced.height);
        paste(&mut app, &reduced, None).unwrap();
        let render = |app: &PhotocraftApp| photocraft_io::export(&app.session.active().unwrap().doc, "a.png", &Default::default()).unwrap().bytes;
        let before = render(&app);
        shadow(&mut app, 45).unwrap();
        let after = render(&app);
        assert!(before != after);
        app.run("edit.undo", json!({})).unwrap();
        assert!(before == render(&app));
        app.run("edit.redo", json!({})).unwrap();
        assert!(after == render(&app));
        let message = apply_shadow(&mut app, 45, Some(-30)).unwrap();
        assert!(message.contains("-30°"));
        assert!(after != render(&app));
    }

    #[test]
    fn studio_portrait_real_photos() {
        let Some(root) = std::env::var_os("PHOTOCRAFT_PORTRAIT_FIXTURES").map(std::path::PathBuf::from) else {
            assert!(portrait::separate(std::path::Path::new("/nonexistent/PortraitMask"), 1, 1, vec![0; 4]).is_err());
            eprintln!("Only missing-helper behavior tested. Set PHOTOCRAFT_PORTRAIT_FIXTURES to exercise segmentation.");
            return;
        };
        let read = |name: &str| photocraft_io::import(name, &std::fs::read(root.join(name)).unwrap()).unwrap().document;
        let segment = |name: &str| {
            let doc = read(name);
            let b = doc.bounds();
            let pixels = photocraft_algo::selection::rgba8_image(doc.layers[0].surface().unwrap(), b).into_flattened();
            portrait::separate(&root.parent().unwrap().join("PortraitMask"), b.width(), b.height(), pixels)
        };
        if root.join("group.jpg").is_file() {
            let doc = read("group.jpg");
            let bounds = doc.bounds();
            assert_eq!((bounds.width(), bounds.height()), (2800, 2149));
            let data = photocraft_algo::selection::rgba8_image(doc.layers[0].surface().unwrap(), bounds).into_flattened();
            let helper = root.parent().unwrap().join("PortraitMask");
            for (index, (x, y)) in [(729, 929), (1426, 505), (2132, 989)].into_iter().enumerate() {
                let person = portrait::separate_target(&helper, 2800, 2149, data.clone(), Some([x - 85, y - 85, x + 85, y + 85])).unwrap();
                assert!(person.face.is_some());
                assert!(person.width < 2500);
                eprintln!("Selected individual {}: {}x{}", index + 1, person.width, person.height);
                if index == 1 {
                    let mut result = PhotocraftApp::new(photocraft_engine::Session::new(), Default::default());
                    result.session.add_document(read("rocket.jpg"), None);
                    result.sync_views();
                    let sized = fit(&person, result.session.active().unwrap().doc.bounds());
                    paste(&mut result, &sized, None).unwrap();
                    let out = photocraft_io::export(&result.session.active().unwrap().doc, "individual.png", &Default::default()).unwrap();
                    std::fs::write(root.join("individual.png"), out.bytes).unwrap();
                }
            }
            assert!(portrait::separate_target(&helper, 2800, 2149, data, Some([15, 15, 185, 185])).is_err());
        }
        assert!(segment("rocket.jpg").is_err());
        let piece = segment("astronaut.png").unwrap();
        eprintln!("Public portrait extracted {}x{}", piece.width, piece.height);
        assert!(piece.face.is_some());
        let adjusted = face::adjust(&piece, [208., 150., 115.], 0.45).unwrap();
        assert!(piece.pixels != adjusted.pixels);
        assert!(piece.pixels.chunks_exact(4).zip(adjusted.pixels.chunks_exact(4)).all(|(a, b)| a[3] == b[3]));
        let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), Default::default());
        app.session.add_document(read("rocket.jpg"), None);
        app.sync_views();
        let sized = fit(&adjusted, app.session.active().unwrap().doc.bounds());
        paste(&mut app, &sized, None).unwrap();
        app.run("edit.transform", json!({"dx":-152,"dy":26})).unwrap();
        shadow(&mut app, 32).unwrap();
        let doc = &app.session.active().unwrap().doc;
        for name in ["portrait.png", "portrait.psd", "portrait.pcraft"] {
            let bytes = photocraft_io::export(doc, name, &Default::default()).unwrap().bytes;
            let reopened = photocraft_io::import(name, &bytes).unwrap().document;
            if name != "portrait.png" {
                assert_eq!(reopened.layers.len(), 2);
            }
            std::fs::write(root.join(name), bytes).unwrap();
        }
    }
}
