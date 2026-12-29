use super::PhotocraftApp;
use crate::state::Tool;
use serde_json::json;

fn invoke(app: &mut PhotocraftApp, ui: &egui::Ui, id: &str) {
    if let Err(reason) = crate::menus::invoke(app, ui.ctx(), id, json!({})) {
        app.ui.status = reason;
    }
}

fn buttons(app: &mut PhotocraftApp, ui: &mut egui::Ui, items: &[(&str, &str)]) {
    for &(label, id) in items {
        if ui.button(label).clicked() {
            invoke(app, ui, id);
        }
    }
}

fn tools(app: &mut PhotocraftApp, ui: &mut egui::Ui, items: &[(&str, Tool)]) {
    for &(label, tool) in items {
        if ui.selectable_label(app.ui.tool == tool, label).clicked() {
            crate::tool_memory::select(app, tool);
        }
    }
}

pub(super) fn bar(app: &mut PhotocraftApp, ui: &mut egui::Ui) -> bool {
    let key = egui::Id::unique("photocraft.easy.ko");
    let (mut easy, mut tab) = ui.ctx().data(|d| d.get_temp::<(bool, usize)>(key)).unwrap_or((true, 0));
    ui.horizontal_wrapped(|ui| {
        ui.strong("사진 작업실");
        ui.selectable_value(&mut easy, true, "쉬운 모드");
        ui.selectable_value(&mut easy, false, "전문가 모드");
        if easy {
            ui.separator();
            buttons(app, ui, &[("사진 열기", "file.open"), ("실행 취소", "edit.undo"), ("다시 실행", "edit.redo"),
                ("작업 저장", "file.saveAs"), ("완성본 내보내기", "file.export.exportAs")]);
        }
    });
    if easy && app.session.active().is_some() {
        ui.horizontal_wrapped(|ui| {
            for (i, name) in ["부분 따기", "사진 합치기", "선 그리기", "색감 맞추기", "다듬기"].iter().enumerate() {
                ui.selectable_value(&mut tab, i, *name);
            }
        });
        ui.horizontal_wrapped(|ui| match tab {
            0 => {
                tools(app, ui, &[("네모로 선택", Tool::RectMarquee), ("손으로 따기", Tool::Lasso),
                    ("경계 따라가기", Tool::MagneticLasso), ("사물 선택", Tool::ObjectSelection), ("칠해서 선택", Tool::SelectionBrush)]);
                buttons(app, ui, &[("주인공 찾기", "select.subject"), ("가장자리 다듬기", "select.selectAndMask"), ("선택 해제", "select.deselect")]);
                let selected = app.session.active().is_some_and(|st| st.doc.selection.is_some());
                ui.add_enabled_ui(selected, |ui| {
                    buttons(app, ui, &[("선택 부분을 새 레이어로", "layer.new.layerViaCopy"), ("선택 복사", "edit.copy")]);
                });
                buttons(app, ui, &[("현재 레이어 PNG 저장", "layer.quickExportAsPng")]);
            }
            1 => {
                tools(app, ui, &[("위치 이동", Tool::Move)]);
                buttons(app, ui, &[("붙여넣기", "edit.paste"), ("크기·각도 조절", "edit.freeTransform"),
                    ("선택 부분만 보이기", "layer.layerMask.revealSelection"), ("색상 일치", "image.adjustments.matchColor")]);
                ui.label("아래 조각을 눌러 붙인 뒤 위치와 그림자를 조절하세요.");
            }
            2 => {
                buttons(app, ui, &[("빈 레이어 추가", "layer.new.layer")]);
                tools(app, ui, &[("연필", Tool::Pencil), ("질감 브러시", Tool::Brush), ("자유 곡선", Tool::FreeformPen),
                    ("곡선", Tool::CurvaturePen), ("색 뽑기", Tool::Eyedropper), ("지우개", Tool::Eraser)]);
                buttons(app, ui, &[("선 레이어 PNG 저장", "layer.quickExportAsPng")]);
            }
            3 => {
                tools(app, ui, &[("보정할 곳 칠하기", Tool::SelectionBrush)]);
                buttons(app, ui, &[("색상 일치", "image.adjustments.matchColor"), ("색 균형", "image.adjustments.colorBalance"),
                    ("색조·채도", "image.adjustments.hueSaturation"), ("노출", "image.adjustments.exposure"), ("생동감", "image.adjustments.vibrance")]);
            }
            _ => tools(app, ui, &[("잡티 제거", Tool::SpotHealing), ("주변에서 복원", Tool::Healing), ("복제", Tool::CloneStamp),
                ("흐리게", Tool::Blur), ("선명하게", Tool::Sharpen), ("밝게", Tool::Dodge), ("어둡게", Tool::Burn), ("자르기", Tool::Crop)]),
        });
    }
    if easy && matches!(tab, 0 | 1 | 3) && app.session.active().is_some() { super::shelf::show(app, ui, tab); }
    ui.ctx().data_mut(|d| d.insert_temp(key, (easy, tab)));
    easy
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};

    #[test]
    fn easy_ko_keeps_document_when_switching() {
        let mut h = Harness::builder().with_size(egui::vec2(1280.0, 840.0)).build_eframe(|cc| {
            PhotocraftApp::setup_context(&cc.egui_ctx, crate::theme::AppTheme::studio());
            let mut app = PhotocraftApp::with_context(cc.egui_ctx.clone(), photocraft_engine::Session::new(), Default::default());
            app.run("file.new", json!({"width":200,"height":160,"background":"white"})).unwrap();
            app
        });
        h.run_steps(5);
        let doc = h.state().session.active().unwrap().doc.id;
        h.get_by_label("선 그리기").click();
        h.run_steps(3);
        h.get_by_label("연필").click();
        h.run_steps(3);
        assert_eq!(h.state().ui.tool, Tool::Pencil);
        h.get_by_label("전문가 모드").click();
        h.run_steps(3);
        assert_eq!(h.state().session.active().unwrap().doc.id, doc);
    }
}
