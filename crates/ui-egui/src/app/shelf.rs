//! Temporary, per-window raster cutouts. Never serialize user photos.
use super::PhotocraftApp;
use serde_json::json;
use std::sync::Arc;

#[derive(Clone)]
struct Piece {
    width: u32,
    height: u32,
    pixels: Arc<Vec<u8>>,
}

#[derive(Clone, Default)]
struct Shelf {
    pieces: Vec<Piece>,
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
        if p[3] == 0 { continue; }
        let distance: f32 = (0..3).map(|k| (f32::from(p[k]) - from[k]).powi(2)).sum();
        let mix = if local { amount * (-distance / 6500.0).exp() } else { amount };
        for k in 0..3 {
            p[k] = (f32::from(p[k]) + (to[k] - from[k]) * mix).round().clamp(0.0, 255.0) as u8;
        }
    }
}

fn capture(app: &mut PhotocraftApp) -> Result<Piece, String> {
    if !app.session.active().is_some_and(|st| st.doc.selection.is_some()) {
        return Err("먼저 사진에서 영역을 선택하세요.".into());
    }
    app.run("edit.copy", json!({}))?;
    if app.session.clipboard_busy().is_some() {
        return Err("복사 중입니다. 더 작은 영역을 선택해 주세요.".into());
    }
    let clip = app.session.clipboard.as_ref().ok_or("복사할 픽셀이 없습니다.")?;
    let b = clip.bounds;
    let (width, height) = (b.width(), b.height());
    if u64::from(width) * u64::from(height) > 16_000_000 {
        return Err("조각 한 개는 1600만 화소 이하로 선택하세요.".into());
    }
    let pixels = photocraft_algo::selection::rgba8_image(&clip.surface, b).into_flattened();
    if !pixels.chunks_exact(4).any(|p| p[3] != 0) {
        return Err("선택한 레이어가 투명합니다.".into());
    }
    Ok(Piece { width, height, pixels: Arc::new(pixels) })
}

fn paste(app: &mut PhotocraftApp, piece: &Piece, tone: Option<([f32;3], [f32;3], f32, bool)>) -> Result<(),String> {
    if app.session.clipboard_busy().is_some() { return Err("복사가 끝난 다음 다시 시도하세요.".into()); }
    let mut pixels = Arc::clone(&piece.pixels);
    if let Some((from,to,amount,local)) = tone {
        apply_tone(Arc::make_mut(&mut pixels).as_mut_slice(),from,to,amount,local);
    }
    let r = photocraft_geom::Rect::new(0,0,piece.width as i32,piece.height as i32);
    let mut surface = photocraft_raster::Surface::from_interleaved(photocraft_color::PixelFormat::RGBA8,r,pixels.as_slice());
    surface.prune();
    let clip = photocraft_engine::edit_cmds::Clip {
        components: None, surface, bounds: r, layers: None, resolution: None, source: None,
        svg: None, board: None, canvas: None,
    };
    let old = (*app.session.clipboard).replace(clip);
    app.clip_read_for_paste = true;
    let result = app.run("edit.paste",json!({}));
    app.clip_read_for_paste = false;
    *app.session.clipboard = old;
    result.map(|_| ())
}

pub(super) fn show(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    let id = egui::Id::new("easy.photo.shelf");
    let mut shelf = ui.ctx().data(|d| d.get_temp::<Shelf>(id)).unwrap_or_else(|| Shelf {strength:65,..Default::default()});
    ui.horizontal_wrapped(|ui| {
        ui.strong("조각 보관함");
        if ui.button("선택 부분 담기").clicked() {
            shelf.message = match capture(app) {
                Ok(p) if shelf.pieces.len() < 8 && shelf.pieces.iter().map(|item| item.pixels.len()).sum::<usize>() + p.pixels.len() <= 128_000_000 => {
                    shelf.pieces.push(p);
                    "담았습니다. 다른 사진을 열고 사진 합치기에서 조각을 선택하세요.".into()
                }
                Ok(_) => "보관함이 가득 찼어요. 먼저 조각을 지워 주세요.".into(),
                Err(e) => e,
            };
        }
        if ui.button("선택한 피부색 기억").clicked() {
            shelf.message = match capture(app) {
                Ok(p) => { shelf.sample = average(&p.pixels); "배경에서 원하는 피부색을 작게 선택하세요.".into() }
                Err(e) => e,
            };
        }
        ui.add(egui::Slider::new(&mut shelf.strength,0..=100).text("색 보정 강도"));
        if !shelf.pieces.is_empty() || shelf.sample.is_some() {
            ui.menu_button("보관함 비우기", |ui| {
                if ui.button("조각과 색상 표본 모두 삭제").clicked() {
                    shelf.pieces.clear();
                    shelf.sample = None;
                    shelf.message.clear();
                    ui.close();
                }
            });
        }
        ui.small("임시 보관 · 복사 시 클립보드 변경 가능 · 8비트 RGBA");
    });
    let mut remove = None;
    ui.horizontal_wrapped(|ui| {
        for (i,piece) in shelf.pieces.iter().enumerate() {
            ui.menu_button(format!("조각 {} · {}×{}",i+1,piece.width,piece.height), |ui| {
                for (kind,label) in ["그대로 붙이기","선택한 주변색에 맞춰 붙이기","기억한 피부색만 맞춰 붙이기"].iter().enumerate() {
                    if ui.button(*label).clicked() {
                        let result = (|| -> Result<(),String> {
                            let tone = if kind == 0 { None } else {
                                let from = if kind == 2 { shelf.sample.ok_or("조각의 피부색을 먼저 기억해 주세요.")? }
                                    else { average(&piece.pixels).ok_or("색상 없음")? };
                                let reference = capture(app)?;
                                let to = average(&reference.pixels).ok_or("배경 표본을 선택하세요.")?;
                                Some((from,to,f32::from(shelf.strength)/100.0,kind==2))
                            };
                            paste(app,piece,tone)
                        })();
                        shelf.message = result.map_or_else(|e| e,|()| "붙였습니다. 위치 이동과 크기 조절을 사용하세요.".into());
                        ui.close();
                    }
                }
                if ui.button("보관함에서 삭제").clicked() { remove=Some(i); ui.close(); }
            });
        }
        ui.label(&shelf.message);
    });
    if let Some(i)=remove { shelf.pieces.remove(i); shelf.message.clear(); }
    ui.ctx().data_mut(|d| d.insert_temp(id,shelf));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn easy_ko_tone_preserves_alpha_and_unrelated_colours() {
        let mut px=[180,90,80,127,0,255,0,255,1,2,3,0];
        apply_tone(&mut px,[180.,90.,80.],[120.,110.,90.],0.5,true);
        assert_eq!(px,[150,100,85,127,0,255,0,255,1,2,3,0]);
        assert_eq!(average(&[0,0,0,0]),None);
    }
    #[test]
    fn easy_ko_paste_adds_layer() {
        let mut app=PhotocraftApp::new(photocraft_engine::Session::new(),Default::default());
        app.run("file.new",json!({"width":64,"height":64,"background":"white"})).unwrap();
        app.run("select.rect",json!({"x":1,"y":1,"width":10,"height":12})).unwrap();
        let p=capture(&mut app).unwrap();
        let count=app.session.active().unwrap().doc.layers.len();
        paste(&mut app,&p,None).unwrap();
        assert!(app.session.active().unwrap().doc.layers.len()>count);
    }
}
