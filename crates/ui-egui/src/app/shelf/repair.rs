//! A recoverable cutout is a new untitled document. Never save the hidden
//! source pixels in a regular shelf paste, and never mutate the source layer.
use super::{PhotocraftApp, Piece};
use photocraft_color::PixelFormat;
use photocraft_doc::{DocId, Document, Layer, LayerContent, LayerId, LayerMask};
use photocraft_geom::Rect;
use photocraft_raster::Surface;
use serde_json::json;
use std::sync::Arc;

#[derive(Clone, Copy)]
pub(super) struct Source {
    document: DocId,
    layer: LayerId,
    generation: u64,
    bounds: Rect,
}

pub(super) struct Repair {
    pub source: Source,
    pub area: Rect,
    pub mask: Vec<u8>,
}

impl Source {
    pub(super) fn current(app: &PhotocraftApp) -> Option<Self> {
        let st = app.session.active()?;
        let layer = st.active_layer?;
        let raster = st.doc.layer(layer)?;
        if raster.mask.is_some() || raster.vector_mask.is_some() || !raster.visible {
            return None;
        }
        Some(Self { document: st.doc.id, layer, generation: raster.surface()?.generation(), bounds: st.doc.bounds() })
    }
}

pub(super) fn open(app: &mut PhotocraftApp, repair: &Repair) -> Result<(), String> {
    let source = repair.source;
    let st = app.session.documents().iter().find(|s| s.doc.id == source.document).ok_or("원본 사진이 닫혔어요. 원본을 다시 열고 조각을 새로 따 주세요.")?;
    let doc = &st.doc;
    let original = doc
        .layer(source.layer)
        .filter(|l| l.visible && l.mask.is_none() && l.vector_mask.is_none())
        .and_then(|l| l.surface())
        .filter(|s| s.generation() == source.generation && doc.bounds() == source.bounds)
        .ok_or("원본 레이어가 바뀌었어요. 다시 따거나 원래 상태로 되돌려 주세요.")?;
    if doc.bounds().size().area() > 16_000_000 {
        return Err("수정 사본은 1,600만 화소 이하의 사진에서 열 수 있어요.".into());
    }
    if repair.area.intersect(&doc.bounds()) != repair.area
        || repair.area.is_empty()
        || repair.area.size().area() != repair.mask.len() as u64
        || repair.mask.len() > 16_000_000
    {
        return Err("마스크 범위를 확인하세요.".into());
    }
    let mut copy = Document::new("누끼 수정", doc.size, doc.mode, doc.depth);
    copy.resolution_dpi = doc.resolution_dpi;
    copy.icc_profile = doc.icc_profile.clone();
    let layer = Layer::new("인물 · 원본 배경 포함", LayerContent::Raster(original.clone()));
    let mut surface = Surface::from_interleaved(PixelFormat::GRAY8, repair.area, &repair.mask);
    surface.prune();
    copy.layers.push(layer);
    let id = copy.layers[0].id;
    app.session.add_document(copy, None);
    app.session
        .edit("누끼 수정 사본", move |doc, active| {
            doc.layers[0].mask = Some(LayerMask { surface, ..LayerMask::hide_all() });
            *active = Some(id);
            Ok(())
        })
        .map_err(|e| e.to_string())?;
    app.sync_views();
    app.ui.mask_target = true;
    app.ui.vector_mask_target = false;
    app.sync_mask_targets();
    crate::tool_memory::select(app, crate::state::Tool::Lasso);
    Ok(())
}

fn masked(app: &PhotocraftApp) -> Option<&Layer> {
    let st = app.session.active()?;
    st.doc.layer(st.active_layer?).filter(|l| l.visible && l.surface().is_some() && l.mask.as_ref().is_some_and(|m| m.enabled))
}

fn fill(app: &mut PhotocraftApp, restore: bool) -> Result<(), String> {
    masked(app).ok_or("사용할 사진 마스크를 먼저 선택하세요.")?;
    if !app.session.active().is_some_and(|st| st.doc.selection.is_some()) {
        return Err("손으로 따기나 네모로 선택으로 고칠 부분을 먼저 표시하세요.".into());
    }
    let color = if restore { "#ffffff" } else { "#000000" };
    app.run("edit.fill", json!({"target":"mask","color":color,"opacity":100,"mode":"normal"})).map(|_| ())
}

pub(super) fn isolate(doc: &Document, layer: &Layer) -> Document {
    let mut isolated = Document::new("조각", doc.size, doc.mode, doc.depth);
    isolated.icc_profile = doc.icc_profile.clone();
    isolated.layers.push(layer.clone());
    isolated
}

pub(super) fn capture(app: &PhotocraftApp) -> Result<Piece, String> {
    let layer = masked(app).ok_or("사용할 사진 마스크가 없어요.")?;
    let doc = &app.session.active().ok_or("사진을 열어 주세요.")?.doc;
    merged(&isolate(doc, layer))
}

pub(super) fn merged(doc: &Document) -> Result<Piece, String> {
    let b = doc.bounds();
    if b.is_empty() || b.size().area() > 16_000_000 {
        return Err("마스크 담기는 1,600만 화소까지 지원합니다.".into());
    }

    let mut bytes = Vec::with_capacity(b.size().area() as usize * 4);

    let mut x0 = b.width() as usize;
    let mut x1 = 0;
    let mut y0 = b.height() as usize;
    let mut y1 = 0;
    let stride = b.width() as usize;
    // Limit the working float buffer even for large camera frames.
    let rows = (512_000 / stride).max(1);
    for top in (0..b.height() as usize).step_by(rows) {
        let end = (top + rows).min(b.height() as usize);
        let band = Rect::new(0, top as i32, b.x1, end as i32);
        let mut rendered = photocraft_compose::render(doc, band).to_rgba8().pixels;
        for (i, px) in rendered.chunks_exact_mut(4).enumerate() {
            if px[3] == 0 {
                px.fill(0);
                continue;
            }
            let x = i % stride;
            let y = top + i / stride;
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x + 1);
            y1 = y1.max(y + 1);
        }
        bytes.extend_from_slice(&rendered);
    }
    if x1 <= x0 || y1 <= y0 {
        return Err("화면에 보이는 부분이 없습니다.".into());
    }
    let width = x1 - x0;
    let height = y1 - y0;
    for row in 0..height {
        let at = ((row + y0) * stride + x0) * 4;
        bytes.copy_within(at..at + width * 4, row * width * 4);
    }
    bytes.truncate(width * height * 4);
    bytes.shrink_to_fit();
    Ok(Piece { width: width as u32, height: height as u32, pixels: Arc::new(bytes), preview: None, face: None, repair: None })
}

fn refine(app: &mut PhotocraftApp) -> Result<(), String> {
    masked(app).ok_or("사진 마스크를 선택하세요.")?;
    let size = app.session.active().ok_or("사진을 열어 주세요.")?.doc.size;
    if size.area() > 16_000_000 {
        return Err("자동 경계 보정은 1,600만 화소까지 지원합니다.".into());
    }
    let radius = (size.width.max(size.height) / 400).clamp(2, 10);
    app.run(
        "select.refineEdge",
        json!({"target":"mask","output":"layerMask","radius":radius,
        "smartRadius":true,"feather":0.35,"contrast":8,"decontaminate":false}),
    )
    .map(|_| ())
}

pub(super) fn controls(app: &mut PhotocraftApp, ui: &mut egui::Ui, shelf: &mut super::Shelf) {
    if masked(app).is_none() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.strong("마스크 수정");
        for (label, restore) in [("선택한 곳 복원", true), ("선택한 곳 숨기기", false)] {
            if ui.button(label).clicked() {
                shelf.message = fill(app, restore).map_or_else(|e| e, |()| "마스크를 수정했어요. 선택 해제 후 결과를 확인하세요.".into());
            }
        }
        if ui.button("경계 자동 보정").on_hover_text("사진의 색과 밝기를 기준으로 마스크 전체 경계를 다듬어요. 실행 취소로 비교할 수 있어요.").clicked()
        {
            shelf.message = refine(app).map_or_else(|e| e, |()| "전체 경계를 보정했어요. 실행 취소와 다시 실행으로 비교하세요.".into());
        }
        if ui.button("경계 직접 다듬기").on_hover_text("가장자리 다듬기 브러시로 머리카락 주변을 칠하세요.").clicked() {
            app.ui.mask_target = true;
            app.sync_mask_targets();
            if let Err(e) = crate::menus::invoke(app, ui.ctx(), "select.selectAndMask", crate::select_mask_ui::on_mask_params()) {
                shelf.message = e;
            }
        }
        if ui.button("수정본 담기").clicked() {
            super::store(shelf, capture(app), false);
        }
        ui.small("편집 파일에는 숨긴 배경도 남습니다. 공유할 때는 PNG로 내보내세요.");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn select(app: &mut PhotocraftApp, x: i32, size: i32) {
        app.run("select.rect", json!({"x":x,"y":x,"width":size,"height":size})).unwrap();
    }

    fn manual() -> (Box<PhotocraftApp>, Arc<Repair>) {
        let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), Default::default());
        app.run("file.new", json!({"width":64,"height":64,"background":"white"})).unwrap();
        app.run("edit.fill", json!({"color":"#cc3311"})).unwrap();
        select(&mut app, 10, 20);
        let repair = super::super::capture(&app).unwrap().repair.unwrap();
        (app, repair)
    }

    fn value(app: &PhotocraftApp, x: i32) -> f32 {
        masked(app).unwrap().mask.as_ref().unwrap().value(x, x)
    }

    #[test]
    fn manual_repair_keeps_original_and_strips_hidden_rgb() {
        let (mut app, repair) = manual();
        open(&mut app, &repair).unwrap();
        assert_ne!(app.session.active().unwrap().doc.id, repair.source.document);
        assert!(fill(&mut app, false).is_err());
        assert_eq!(value(&app, 15), 1.);
        assert_eq!(value(&app, 5), 0.);
        select(&mut app, 14, 4);
        fill(&mut app, false).unwrap();
        assert_eq!(value(&app, 15), 0.);
        let piece = capture(&app).unwrap();
        assert_eq!((piece.width, piece.height), (20, 20));
        assert_eq!(&piece.pixels[420..424], &[0; 4]);
        assert!(super::super::capture(&app).is_err());
        app.run("edit.undo", json!({})).unwrap();
        assert_eq!(value(&app, 15), 1.);
        app.run("edit.redo", json!({})).unwrap();
        assert_eq!(value(&app, 15), 0.);
        select(&mut app, 4, 4);
        fill(&mut app, true).unwrap();
        assert_eq!(value(&app, 5), 1.);
        let layer_id = app.session.active().unwrap().active_layer.unwrap();
        super::super::paste(&mut app, &piece, None).unwrap();
        let copy = &app.session.active().unwrap().doc;
        assert_eq!(copy.layers.len(), 2);
        assert_eq!(copy.layer(layer_id).unwrap().mask.as_ref().unwrap().value(15, 15), 0.);
        let original = &app.session.documents()[0].doc;
        let l = original.layer(repair.source.layer).unwrap();
        assert!(l.mask.is_none());
        assert_eq!(l.surface().unwrap().generation(), repair.source.generation);
    }

    #[test]
    fn changed_source_is_rejected() {
        let (mut app, repair) = manual();
        app.run("edit.fill", json!({"color":"#ff00ff"})).unwrap();
        assert!(open(&mut app, &repair).is_err());
        assert_eq!(app.session.documents().len(), 1);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn vision_mask_roundtrip() {
        let Some(root) = std::env::var_os("PHOTOCRAFT_PORTRAIT_FIXTURES").map(std::path::PathBuf::from) else {
            return;
        };
        let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), Default::default());
        let doc = photocraft_io::import("astronaut.png", &std::fs::read(root.join("astronaut.png")).unwrap()).unwrap().document;
        let b = doc.bounds();
        let pixels = photocraft_algo::selection::rgba8_image(doc.layers[0].surface().unwrap(), b).into_flattened();
        app.session.add_document(doc, None);
        app.sync_views();
        let piece = super::super::portrait::separate_with_source(
            &root.parent().unwrap().join("PortraitMask"),
            b.width(),
            b.height(),
            pixels,
            None,
            Some(Source::current(&app).unwrap()),
        )
        .unwrap();
        assert!(piece.pixels.chunks_exact(4).all(|p| p[3] != 0 || p == [0; 4]));
        open(&mut app, piece.repair.as_ref().unwrap()).unwrap();
        let before = capture(&app).unwrap();
        assert_eq!((before.width, before.height), (piece.width, piece.height));
        assert!(before.pixels.chunks_exact(4).zip(piece.pixels.chunks_exact(4)).all(|(p, q)| p[3].abs_diff(q[3]) <= 1));
        select(&mut app, 4, 8);
        let original_pixels = masked(&app).unwrap().surface().unwrap().generation();
        refine(&mut app).unwrap();
        let refined = capture(&app).unwrap();
        assert!(refined.width > 300 && refined.height > 300);
        assert_ne!(refined.pixels, before.pixels);
        assert_eq!(masked(&app).unwrap().surface().unwrap().generation(), original_pixels);
        app.run("edit.undo", json!({})).unwrap();
        assert_eq!(capture(&app).unwrap().pixels, before.pixels);
        select(&mut app, 4, 8);
        fill(&mut app, true).unwrap();
        select(&mut app, 200, 10);
        fill(&mut app, false).unwrap();
        let doc = &app.session.active().unwrap().doc;
        for name in ["repair.psd", "repair.pcraft", "repair.png"] {
            let bytes = photocraft_io::export(doc, name, &Default::default()).unwrap().bytes;
            let reopened = photocraft_io::import(name, &bytes).unwrap().document;
            if name.ends_with(".png") {
                let pixels = photocraft_algo::selection::rgba8_image(reopened.layers[0].surface().unwrap(), b);
                assert_eq!(pixels[205 * b.width() as usize + 205][3], 0);
                assert_eq!(pixels[5 * b.width() as usize + 5][3], 255);
            } else {
                let mask = reopened.layers[0].mask.as_ref().unwrap();
                assert_eq!(mask.value(205, 205), 0.);
                assert_eq!(mask.value(5, 5), 1.);
            }
            std::fs::write(root.join(name), bytes).unwrap();
        }
    }
}
