//! Local photo repairs. Compute on a snapshot, commit one undo step only to its unchanged target.
#[cfg(target_os = "macos")]
mod pose;
use super::{PhotocraftApp, Shelf};
use photocraft_algo::selection::{mask_from_surface, mask_to_surface, rgba8_image};
use photocraft_color::PixelFormat;
use photocraft_doc::{DocId, Document, Layer, LayerContent, LayerId};
use photocraft_geom::Rect;
use photocraft_raster::Surface;
use std::sync::{Arc, Mutex, mpsc};

#[derive(Clone, Copy)]
struct Target {
    opening: photocraft_engine::Opening,
    doc: DocId,
    layer: LayerId,
    revision: u64,
}
enum Output {
    Hair(Surface, usize),
    Patch(Surface),
    #[cfg(target_os = "macos")]
    Face(Surface, (photocraft_engine::Opening, u64)),
}
type Answer = Result<Output, String>;
pub(super) struct Job {
    target: Target,
    rx: Mutex<mpsc::Receiver<Answer>>,
    cancel: Arc<std::sync::atomic::AtomicBool>,
}
pub(super) type Pending = Arc<Job>;

fn target(app: &PhotocraftApp, hair: bool) -> Result<Target, String> {
    let st = app.session.active().ok_or("사진을 먼저 열어 주세요.")?;
    let id = st.active_layer.ok_or("사진 레이어를 선택하세요.")?;
    let l = st.doc.layer(id).ok_or("레이어가 없습니다.")?;
    if !l.visible || l.surface().is_none() || l.vector_mask.is_some() {
        return Err("벡터 마스크가 없는 보이는 사진 레이어를 선택하세요.".into());
    }
    if st.doc.bounds().is_empty() || st.doc.bounds().size().area() > 16_000_000 {
        return Err("1,600만 화소 이하의 사진에서 사용하세요.".into());
    }
    if let Some(m) = &l.mask
        && (!m.enabled || m.feather != 0. || m.density != 1.)
    {
        return Err("마스크를 켜고 농도 100%, 페더 0으로 맞추세요.".into());
    }
    if hair {
        let locks = st.doc.effective_locks(id);
        if locks.all || locks.pixels {
            return Err("마스크를 수정하려면 레이어 잠금을 해제하세요.".into());
        }
        if l.mask.is_none() {
            return Err("조각 메뉴에서 누끼 수정 사본을 먼저 여세요.".into());
        }
    } else {
        if st.doc.pixel_format() != PixelFormat::RGBA8 {
            return Err("RGB 8비트 사진에서 사용하세요.".into());
        }
        if st.doc.selection.is_none() {
            return Err("가린 물체보다 약간 넓게 복원할 곳을 선택하세요.".into());
        }
    }
    Ok(Target { opening: st.opening, doc: st.doc.id, layer: id, revision: st.revision })
}

fn start(app: &PhotocraftApp, ctx: egui::Context, hair: bool) -> Result<Pending, String> {
    let t = target(app, hair)?;
    let doc = app.session.active().ok_or("사진을 열어 주세요.")?.doc.clone();
    enqueue(t, ctx, move |flag| {
        if hair {
            let helper = std::env::current_exe().map(|p| p.with_file_name("PortraitMask")).map_err(|e| e.to_string());
            helper.and_then(|p| detect(&doc, t.layer, &p))
        } else {
            patch(&doc, t.layer, &|| flag.load(std::sync::atomic::Ordering::Relaxed))
        }
    })
}
fn enqueue(t: Target, ctx: egui::Context, work: impl FnOnce(&std::sync::atomic::AtomicBool) -> Answer + Send + 'static) -> Result<Pending, String> {
    let (tx, rx) = mpsc::sync_channel(1);
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = cancel.clone();
    std::thread::Builder::new()
        .name("studio-retouch".into())
        .spawn(move || {
            let result = work(&flag);
            let _ = tx.send(result);
            ctx.request_repaint();
        })
        .map_err(|e| e.to_string())?;
    Ok(Arc::new(Job { target: t, rx: Mutex::new(rx), cancel }))
}

fn apply(app: &mut PhotocraftApp, t: Target, out: Output) -> Result<String, String> {
    let st = app.session.active().ok_or("원본 사진이 닫혔어요.")?;
    if st.opening != t.opening || st.doc.id != t.doc || st.revision != t.revision || st.active_layer != Some(t.layer) || st.doc.layer(t.layer).is_none() {
        return Err("작업 중 사진이나 선택 영역이 바뀌어 적용하지 않았어요. 다시 시도하세요.".into());
    }
    let message = match out {
        Output::Hair(surface, n) => {
            target(app, true)?;
            app.session
                .edit("머리카락 자동 감지", move |doc, _| {
                    if let Some(mask) = doc.layer_mut(t.layer).and_then(|l| l.mask.as_mut()) {
                        mask.surface = surface;
                    }
                    Ok(())
                })
                .map_err(|e| e.to_string())?;
            format!("머리 주변 경계 {n}픽셀을 보정했어요. 실행 취소로 비교하세요.")
        }
        #[cfg(target_os = "macos")]
        Output::Face(surface, (opening, revision)) => {
            if !app.session.documents().iter().any(|st| st.opening == opening && st.revision == revision) {
                return Err("얼굴 사진이 바뀌어 적용하지 않았어요.".into());
            }
            app.session
                .edit("다른 사진 얼굴 합성", move |doc, active| {
                    let layer = Layer::new("얼굴 합성 · 눈과 입 정렬", LayerContent::Raster(surface));
                    *active = Some(doc.insert_above(Some(t.layer), layer));
                    Ok(())
                })
                .map_err(|e| e.to_string())?;
            app.ui.mask_target = false;
            app.sync_mask_targets();
            "얼굴을 새 레이어에 맞췄어요. 실행 취소로 비교하거나 위치를 조정하세요.".into()
        }
        Output::Patch(surface) => {
            target(app, false)?;
            app.session
                .edit("가려진 곳 추정 복원", move |doc, active| {
                    let layer = Layer::new("추정 복원 · 주변 질감", LayerContent::Raster(surface));
                    *active = Some(doc.insert_above(Some(t.layer), layer));
                    doc.selection = None;
                    Ok(())
                })
                .map_err(|e| e.to_string())?;
            app.ui.mask_target = false;
            app.sync_mask_targets();
            "선택한 곳을 주변 질감으로 추정해 새 레이어에 넣었어요. 실행 취소로 비교하세요.".into()
        }
    };
    app.sync_views();
    Ok(message)
}

pub(super) fn controls(app: &mut PhotocraftApp, ui: &mut egui::Ui, shelf: &mut Shelf) {
    if let Some(job) = shelf.retouch.clone() {
        let result = match job.rx.lock().map(|rx| rx.try_recv()) {
            Ok(Err(mpsc::TryRecvError::Empty)) => None,
            Ok(Ok(r)) => Some(r),
            _ => Some(Err("사진 처리가 중단됐어요.".into())),
        };
        if let Some(r) = result {
            shelf.retouch = None;
            shelf.message = if job.cancel.load(std::sync::atomic::Ordering::Relaxed) {
                "취소했어요.".into()
            } else {
                r.and_then(|out| apply(app, job.target, out)).unwrap_or_else(|e| e)
            };
        } else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("사진 분석 중…");
                if ui.button("처리 취소").clicked() {
                    job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            });
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(150));
        }
        return;
    }
    ui.horizontal_wrapped(|ui| {
        #[cfg(target_os = "macos")]
        pose::menu(app, ui, shelf);
        #[cfg(target_os = "macos")]
        if app.session.active().is_some_and(|st| st.active_layer.and_then(|id| st.doc.layer(id)).is_some_and(|l| l.mask.is_some()))
            && ui.button("머리카락 자동 감지").on_hover_text("얼굴 주변에서 머리색과 배경색을 분석해 마스크 가장자리만 보정합니다.").clicked()
        {
            match start(app, ui.ctx().clone(), true) {
                Ok(j) => shelf.retouch = Some(j),
                Err(e) => shelf.message = e,
            }
        }
        if ui
            .button("가려진 곳 추정 복원")
            .on_hover_text("가린 물체를 선택하면 보이는 주변 질감으로 채웁니다. 실제로 가려진 모습과 다를 수 있습니다.")
            .clicked()
        {
            match start(app, ui.ctx().clone(), false) {
                Ok(j) => shelf.retouch = Some(j),
                Err(e) => shelf.message = e,
            }
        }
        if let Some(st) = app.session.active()
            && st.doc.layers.len() > 1
            && ui.button("보이는 레이어 함께 담기").on_hover_text("배경을 포함해 현재 보이는 모든 레이어를 한 조각에 담습니다.").clicked()
        {
            super::store(shelf, super::repair::merged(&st.doc), false);
        }
        ui.small("가린 부분을 선택하면 주변 질감으로 추정해 새 레이어에 만듭니다.");
    });
}

fn patch(doc: &Document, id: LayerId, cancel: &(dyn Fn() -> bool + Sync)) -> Answer {
    use photocraft_algo::content_aware::{FillOptions, fill_with};
    let sel = doc.selection.as_ref().ok_or("먼저 복원할 부분을 선택하세요.")?;
    let b = sel.content_bounds().intersect(&doc.bounds());
    if b.is_empty() || b.size().area() > 1_000_000 {
        return Err("복원할 부분을 100만 화소 이내로 나누어 선택하세요.".into());
    }
    let pad = (b.width().max(b.height()) as i32).clamp(32, 160);
    let r = Rect::new(b.x0 - pad, b.y0 - pad, b.x1 + pad, b.y1 + pad).intersect(&doc.bounds());
    if r.size().area() > 2_000_000 {
        return Err("선택 범위를 더 좁혀 주세요.".into());
    }
    let layer = doc.layer(id).ok_or("사진 레이어를 선택하세요.")?;
    let cover = mask_from_surface(Some(sel), r);
    let alpha = layer.mask.as_ref().map(|m| mask_from_surface(Some(&m.surface), r));
    let pixels = rgba8_image(layer.surface().ok_or("사진이 없습니다.")?, r);
    let mut source = Vec::with_capacity(pixels.len());
    let mut hole = Vec::with_capacity(pixels.len());
    let mut rgb = Vec::with_capacity(3 * pixels.len());
    for (i, p) in pixels.iter().enumerate() {
        let valid = p[3] >= 245 && alpha.as_ref().is_none_or(|a| a[i] >= 0.96);
        let missing = cover[i] > 0.;
        source.push(valid && !missing);
        hole.push(missing);
        for &v in &p[..3] {
            rgb.push(if valid && !missing { v as f32 / 255. } else { 0. });
        }
    }
    if source.iter().filter(|&&v| v).count() < 32 || !hole.contains(&true) {
        return Err("주변에 참고할 사진이 부족해요. 선택을 줄여 주세요.".into());
    }
    let opts = FillOptions { mirror: true, ..Default::default() };
    let values = fill_with(r.width() as usize, r.height() as usize, 3, &rgb, &hole, &source, &opts, &photocraft_raster::Interrupt::cancel_only(cancel))
        .map_err(|_| "복원을 중단했어요.")?;
    let mut rgba = vec![0u8; 4 * pixels.len()];
    for (i, p) in rgba.chunks_exact_mut(4).enumerate() {
        if !hole[i] {
            continue;
        }
        for k in 0..3 {
            p[k] = (values[3 * i + k].clamp(0., 1.) * 255.).round() as u8;
        }
        p[3] = (cover[i] * 255.).round() as u8;
    }
    let mut surface = Surface::from_interleaved(PixelFormat::RGBA8, r, &rgba);
    surface.prune();
    Ok(Output::Patch(surface))
}

// Vision supplies face locations. Estimate hair coverage from the local foreground/background
// colour line at the crown and temples. Do not erode opaque pixels or change the facial interior.
fn detect(doc: &Document, id: LayerId, helper: &std::path::Path) -> Answer {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let b = doc.bounds();
    let l = doc.layer(id).ok_or("사진을 선택하세요.")?;
    let raw = l.surface().ok_or("사진이 없어요.")?;
    let m = l.mask.as_ref().ok_or("마스크가 없습니다.")?;
    if m.surface.default_pixel().first().is_some_and(|v| *v > 0.) || m.surface.content_bounds().intersect(&b) != m.surface.content_bounds() {
        return Err("누끼 수정 사본에서 사용하세요. 캔버스 밖의 마스크는 변경하지 않습니다.".into());
    }
    let (w, h) = (b.width() as usize, b.height() as usize);
    let pixels = rgba8_image(raw, b);
    let mut child = Command::new(helper)
        .args([w.to_string(), h.to_string(), "hair".to_owned()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Mac 얼굴 감지 도구를 열지 못했어요.")?;
    let sent = child.stdin.take().is_some_and(|mut stdin| stdin.write_all(pixels.as_flattened()).is_ok());
    let out = child.wait_with_output().map_err(|_| "얼굴 감지가 중단됐어요.")?;
    if !sent || !out.status.success() || out.stdout.len() % 16 != 0 || out.stdout.len() > 1024 {
        return Err("얼굴 감지를 완료하지 못했어요.".into());
    }
    let alpha = mask_from_surface(Some(&m.surface), b);
    let mut next = alpha.clone();
    let mut budget = 2 * w * h;
    for chunk in out.stdout.chunks_exact(16) {
        let [x, y, fw, fh]: [f32; 4] = std::array::from_fn(|i| f32::from_le_bytes(chunk[4 * i..4 * i + 4].try_into().unwrap()));
        if ![x, y, fw, fh].iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)) {
            continue;
        }
        let (x, y, fw, fh) = (x * w as f32, y * h as f32, fw * w as f32, fh * h as f32);
        let cx = (x + fw * 0.5) as usize;
        let cy = (y + fh * 0.5) as usize;
        if fw < 16. || fh < 16. || cx >= w || cy >= h || alpha[cy * w + cx] < 0.5 {
            continue;
        }
        let radius = ((fw * 0.055).round() as i32).clamp(3, 18);
        let head = Rect::new((x - fw * 0.52) as i32, (y - fh * 0.95) as i32, (x + fw * 1.52) as i32, (y + fh * 0.76) as i32).intersect(&b);
        let cost = head.size().area() as usize;
        if cost > budget {
            continue;
        }
        budget -= cost;
        for j in head.y0..head.y1 {
            for i in head.x0..head.x1 {
                let dx = ((i as f32 - x) / fw - 0.5).abs();
                let dy = (j as f32 - y) / fh;
                if dy > 0.04 && dx < 0.48 {
                    continue;
                }
                let at = j as usize * w + i as usize;
                if alpha[at] >= 0.995 || pixels[at][3] == 0 {
                    continue;
                }
                // Most of the head window can be empty. Reject flat background before ray searches.
                let near = |u: i32, v: i32| (v.clamp(0, h as i32 - 1) as usize) * w + u.clamp(0, w as i32 - 1) as usize;
                if alpha[at] == 0.
                    && [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (-1, 1), (1, -1), (1, 1)]
                        .iter()
                        .all(|&(a, b)| alpha[near(i + a * radius / 2, j + b * radius / 2)] < 0.05)
                {
                    continue;
                }
                let mut inside = None;
                let mut outside = None;
                for r in 1..=radius {
                    for (sx, sy) in [(0, -1), (0, 1), (-1, 0), (1, 0), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
                        let (xx, yy) = (i + r * sx, j + r * sy);
                        if xx < 0 || yy < 0 || xx >= w as i32 || yy >= h as i32 {
                            continue;
                        }
                        let k = yy as usize * w + xx as usize;
                        if pixels[k][3] < 240 {
                            continue;
                        }
                        if inside.is_none() && alpha[k] >= 0.93 {
                            inside = Some((k, r))
                        }
                        if outside.is_none() && alpha[k] <= 0.025 && r >= radius / 2 {
                            outside = Some(k)
                        }
                    }
                    if inside.is_some() && outside.is_some() {
                        break;
                    }
                }
                let (Some((fg, d)), Some(bg)) = (inside, outside) else { continue };
                // Look for strand-scale ridges within the foreground, rather than the
                // single large step at the boundary of a smooth scalp or cheek.
                let lum = |k: usize| (pixels[k][0] as i32 * 3 + pixels[k][1] as i32 * 6 + pixels[k][2] as i32) / 10;
                let fx = (fg % w) as i32;
                let fy = (fg / w) as i32;
                let mut ridge = 0;
                for (a, b) in [(1, 0), (0, 1), (1, 1), (1, -1)] {
                    for scale in [1, 2, 3] {
                        let u = near(fx + a * scale, fy + b * scale);
                        let v = near(fx - a * scale, fy - b * scale);
                        if alpha[u] < 0.65 || alpha[v] < 0.65 {
                            continue;
                        }
                        let left = lum(u) - lum(fg);
                        let right = lum(v) - lum(fg);
                        if left * right > 0 {
                            ridge = ridge.max(left.abs().min(right.abs()));
                        }
                    }
                }
                if ridge < 4 {
                    continue;
                }
                let (mut dot, mut length, mut norm) = (0f32, 0f32, 0f32);
                for c in 0..3 {
                    let a = pixels[fg][c] as f32 - pixels[bg][c] as f32;
                    let p = pixels[at][c] as f32 - pixels[bg][c] as f32;
                    dot += p * a;
                    length += a * a;
                    norm += p * p;
                }
                if length < 1200. {
                    continue;
                }
                let coverage = (dot / length).clamp(0., 1.);
                let error = (norm - 2. * coverage * dot + coverage * coverage * length).max(0.);
                if error > 1600. {
                    continue;
                }
                let weight = (1. - error / 1600.) * (1. - 0.6 * d as f32 / radius as f32);
                let a = alpha[at];
                if a == 0. && (coverage < 0.22 || d > radius / 2) {
                    continue;
                }
                next[at] = a + (coverage - a) * weight * 0.8;
            }
        }
    }
    let n = next.iter().zip(&alpha).filter(|(a, b)| (**a * 255.).round() != (**b * 255.).round()).count();
    if n == 0 {
        return Err("마스크 안에서 구분할 수 있는 머리 경계가 없어요. 경계 직접 다듬기를 이용하세요.".into());
    }
    Ok(Output::Hair(mask_to_surface(&next, b), n))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn refuses_empty_selection_and_stale_target() {
        let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), Default::default());
        app.run("file.new", json!({"width":64,"height":64,"background":"transparent"})).unwrap();
        assert!(target(&app, false).is_err());
        assert!(target(&app, true).is_err());
        app.run("select.rect", json!({"x":5,"y":5,"width":8,"height":8})).unwrap();
        let t = target(&app, false).unwrap();
        app.run("select.rect", json!({"x":15,"y":15,"width":8,"height":8})).unwrap();
        assert!(apply(&mut app, t, Output::Patch(Surface::new(PixelFormat::RGBA8))).is_err());
        let st = app.session.active().unwrap();
        assert_eq!(st.doc.layers.len(), 1);
        assert!(patch(&st.doc, t.layer, &|| false).is_err());
    }

    #[test]
    fn real_suit_badge_and_real_psd_inputs() {
        let Some(root) = std::env::var_os("PHOTOCRAFT_KO_FIXTURES").map(std::path::PathBuf::from) else { return };
        let read = |name: &str| photocraft_io::import(name, &std::fs::read(root.join(name)).unwrap()).unwrap().document;
        for name in ["mask.psd", "2layers.psd"] {
            if !root.join(name).is_file() {
                continue;
            }
            let doc = read(name);
            // The CS3 file has three records, including one pixel mask and one vector mask.
            let expected = if name == "mask.psd" { 3 } else { 2 };
            assert_eq!(doc.layers.len(), expected);
            if name == "mask.psd" {
                assert!(doc.layers[1].mask.is_some());
                let LayerContent::Shape(shape) = &doc.layers[2].content else { panic!("missing CS3 shape") };
                assert!(!shape.path.subpaths.is_empty());
                assert!(shape.psd_raw.as_ref().is_some_and(|data| !data.is_empty()));
            }
            let bytes = photocraft_io::export(&doc, name, &Default::default()).unwrap().bytes;
            let reopened = photocraft_io::import(name, &bytes).unwrap().document;
            assert_eq!(reopened.layers.len(), expected);
            if name == "mask.psd" {
                let (LayerContent::Shape(a), LayerContent::Shape(b)) = (&doc.layers[2].content, &reopened.layers[2].content) else {
                    panic!("lost editable shape")
                };
                assert_eq!(a.path, b.path);
                assert_eq!(a.psd_raw, b.psd_raw);
                let mask_values = |d: &Document| mask_from_surface(Some(&d.layers[1].mask.as_ref().unwrap().surface), d.bounds());
                assert_eq!(mask_values(&doc), mask_values(&reopened));
            }
            assert_eq!(reopened.layers.iter().filter(|l| l.vector_mask.is_some()).count(), doc.layers.iter().filter(|l| l.vector_mask.is_some()).count());
            assert_eq!(reopened.bounds(), doc.bounds());
            assert_eq!(reopened.layers.iter().filter(|l| l.mask.is_some()).count(), doc.layers.iter().filter(|l| l.mask.is_some()).count());
            eprintln!(
                "PSD {name} layers {} masks {} vector {}",
                doc.layers.len(),
                doc.layers.iter().filter(|l| l.mask.is_some()).count(),
                doc.layers.iter().filter(|l| l.vector_mask.is_some()).count()
            );
            std::fs::write(root.join(format!("roundtrip-{name}")), bytes).unwrap();
        }
        let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), Default::default());
        app.session.add_document(read("astronaut.png"), None);
        app.sync_views();
        app.run("select.lasso", json!({"points":[[131,362],[146,346],[178,341],[207,355],[215,383],[204,411],[181,428],[152,427],[131,411],[125,385]]}))
            .unwrap();
        let t = target(&app, false).unwrap();
        let st = app.session.active().unwrap();
        let out = patch(&st.doc, t.layer, &|| false).unwrap();
        let before = rgba8_image(st.doc.layers[0].surface().unwrap(), st.doc.bounds());
        apply(&mut app, t, out).unwrap();
        let doc = &app.session.active().unwrap().doc;
        let result = photocraft_compose::render(doc, doc.bounds()).to_rgba8();
        let pixel = |x: usize, y: usize| &result.pixels[(512 * y + x) * 4..(512 * y + x) * 4 + 4];
        assert_ne!(pixel(168, 383), before[512 * 383 + 168]);
        assert_eq!(pixel(230, 103), before[512 * 103 + 230]);
        std::fs::write(root.join("suit.png"), photocraft_io::export(doc, "suit.png", &Default::default()).unwrap().bytes).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn actual_hair_and_occluded_suit() {
        let Some(root) = std::env::var_os("PHOTOCRAFT_PORTRAIT_FIXTURES").map(std::path::PathBuf::from) else { return };
        let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), Default::default());
        let doc = photocraft_io::import("astronaut.png", &std::fs::read(root.join("astronaut.png")).unwrap()).unwrap().document;
        let b = doc.bounds();
        let original = rgba8_image(doc.layers[0].surface().unwrap(), b);
        let helper = root.parent().unwrap().join("PortraitMask");
        app.session.add_document(doc, None);
        app.sync_views();
        let p = super::super::portrait::separate_with_source(
            &helper,
            b.width(),
            b.height(),
            original.clone().into_flattened(),
            None,
            super::super::repair::Source::current(&app),
        )
        .unwrap();
        super::super::repair::open(&mut app, p.repair.as_ref().unwrap()).unwrap();
        let t = target(&app, true).unwrap();
        let alpha = |doc: &Document| mask_from_surface(Some(&doc.layer(t.layer).unwrap().mask.as_ref().unwrap().surface), b);
        let st = app.session.active().unwrap();
        let before = alpha(&st.doc);
        let result = detect(&st.doc, t.layer, &helper).unwrap();
        eprintln!("{}", apply(&mut app, t, result).unwrap());
        let after = alpha(&app.session.active().unwrap().doc);
        let changed: Vec<_> = before.iter().zip(&after).enumerate().filter_map(|(i, (a, b))| if a != b { Some((i % 512, i / 512)) } else { None }).collect();
        eprintln!("hair changed={} crown={}", changed.len(), changed.iter().filter(|(_, y)| *y < 75).count());
        assert!(changed.iter().any(|&(x, y)| (145..310).contains(&x) && y < 75));
        assert!(changed.iter().all(|&(x, y)| y < 168 && !((185..264).contains(&x) && y >= 85)));
        app.run("edit.undo", json!({})).unwrap();
        assert_eq!(before, alpha(&app.session.active().unwrap().doc));
        app.run("edit.redo", json!({})).unwrap();
        assert_eq!(after, alpha(&app.session.active().unwrap().doc));
        let save = |doc: &Document, name: &str| {
            let bytes = photocraft_io::export(doc, name, &Default::default()).unwrap().bytes;
            std::fs::write(root.join(name), &bytes).unwrap();
            photocraft_io::import(name, &bytes).unwrap().document
        };
        save(&app.session.active().unwrap().doc, "hair.png");
        // A measured holdout: remove a known piece of sleeve, then compare to the withheld original.
        app.run("select.rect", json!({"x":81,"y":335,"width":18,"height":24})).unwrap();
        app.run("edit.fill", json!({"target":"mask","color":"#000000"})).unwrap();
        let t = target(&app, false).unwrap();
        let st = app.session.active().unwrap();
        save(&st.doc, "occluded.png");
        let out = patch(&st.doc, t.layer, &|| false).unwrap();
        apply(&mut app, t, out).unwrap();
        let doc = &app.session.active().unwrap().doc;
        assert_eq!(doc.layers.len(), 2);
        let pixels = rgba8_image(doc.layers[1].surface().unwrap(), b);
        let mut err = 0u64;
        let mut count = 0;
        for (i, p) in pixels.iter().enumerate() {
            if (81..99).contains(&(i % 512)) && (335..359).contains(&(i / 512)) {
                assert_eq!(p[3], 255);
                for c in 0..3 {
                    err += p[c].abs_diff(original[i][c]) as u64;
                }
                count += 1;
            } else {
                assert_eq!(p, &[0; 4]);
            }
        }
        eprintln!("sleeve pixels={count}, mean absolute RGB error={:.2}", err as f64 / (3 * count) as f64);
        assert!(err < 3 * count * 36);
        assert_eq!(rgba8_image(doc.layers[0].surface().unwrap(), b), original);
        assert!(super::super::repair::merged(doc).is_ok());
        for name in ["restored.psd", "restored.pcraft", "restored.png"] {
            let reopened = save(doc, name);
            if !name.ends_with(".png") {
                assert_eq!(reopened.layers.len(), 2);
                assert_eq!(alpha_by_index(&reopened), alpha(doc));
                assert_eq!(rgba8_image(reopened.layers[1].surface().unwrap(), b), pixels);
            }
        }
        app.run("edit.undo", json!({})).unwrap();
        assert_eq!(app.session.active().unwrap().doc.layers.len(), 1);
        app.run("edit.redo", json!({})).unwrap();
        assert_eq!(app.session.active().unwrap().doc.layers.len(), 2);
    }
    #[cfg(target_os = "macos")]
    fn alpha_by_index(doc: &Document) -> Vec<f32> {
        mask_from_surface(Some(&doc.layers[0].mask.as_ref().unwrap().surface), doc.bounds())
    }
}
