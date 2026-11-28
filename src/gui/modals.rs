//! Diálogos: disciplina, baralho, exclusões, informações do cartão,
//! histórico de versões, visualizador de imagem, estudo personalizado e
//! importação de CSV e de cartões/questões colados (JSON).

use super::theme::*;
use super::widgets::*;
use super::{App, Screen, browser, review};
use crate::{tr, tr_n};
use crate::cards::NoteKind;
use crate::db::{Block, Note};
use eframe::egui::{self, Align2, CornerRadius, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use std::path::PathBuf;

pub enum Modal {
    Subject { id: Option<i64>, name: String, color: usize },
    DeleteSubject(i64),
    Deck { id: Option<i64>, subject: i64, parent: Option<i64>, name: String },
    DeleteDeck(i64),
    DeletePage(i64),
    DeleteNotes(Vec<i64>),
    CardInfo(i64),
    Versions(i64),
    Viewer(String, f32),
    CustomStudy { deck: Option<i64>, kind: usize, days: u32, pct: u32, limit: u32, query: String },
    ImportCsv(Box<CsvImport>),
    PasteImport(Box<PasteImport>),
    NewPreset { name: String, from: i64 },
    RenamePreset { id: i64, name: String },
    MoveCards { ids: Vec<i64>, deck: i64 },
    AddTags { note_ids: Vec<i64>, tags: String },
    /// Novo banco de questões (`id` None) ou renomear.
    Bank { id: Option<i64>, subject: i64, name: String },
    DeleteBank(i64),
    DeleteQuestions(Vec<i64>),
    QuizSetup(Box<super::questions::Setup>),
    /// Baralhos e bancos marcados para o Discite web.
    WebExport { decks: Vec<i64>, banks: Vec<i64> },
}

pub struct CsvImport {
    subject: i64,
    path: PathBuf,
    rows: Vec<Vec<String>>,
    deck: i64,
    kind: NoteKind,
    /// Coluna → campo (None = ignorar; usize::MAX = tags).
    mapping: Vec<Option<usize>>,
    header: bool,
}

/// Cartões e questões colados como JSON, com o destino escolhido no diálogo.
pub struct PasteImport {
    subject: i64,
    text: String,
    deck: i64,
    /// None: cria um banco novo se houver questões.
    bank: Option<i64>,
    page: Option<i64>,
    banks: Vec<crate::quiz::Bank>,
    /// Páginas da disciplina na ordem do caderno: (id, título, nível).
    pages: Vec<(i64, String, usize)>,
    /// Tags somadas a todos os cartões importados.
    tags: String,
}

impl Modal {
    pub fn custom_study(deck: Option<i64>) -> Modal {
        Modal::CustomStudy { deck, kind: 0, days: 1, pct: 80, limit: 100, query: String::new() }
    }
}

fn frame() -> egui::Frame {
    let p = pal();
    egui::Frame::NONE
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.border_control))
        .corner_radius(14)
        .inner_margin(24)
        .shadow(egui::Shadow { offset: [0, 24], blur: 64, spread: 0, color: egui::Color32::from_black_alpha(if p.dark { 140 } else { 46 }) })
}

fn title(ui: &mut Ui, t: &str, sub: &str) {
    let p = pal();
    label(ui, t, serif(19.0, W::Semi), p.text);
    if !sub.is_empty() {
        para(ui, sub, serif(13.0, W::Regular), p.muted);
    }
    ui.add_space(6.0);
}

/// Linha de botões à direita: devolve (confirmou, cancelou).
fn actions(ui: &mut Ui, ok: &str, danger: bool, enabled: bool) -> (bool, bool) {
    let mut res = (false, false);
    ui.add_space(8.0);
    // Altura fixa: com with_layout a linha ocupava a altura toda e esticava o diálogo.
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 36.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let w = button_width(ui, ok, None, 13.0, 14.0);
        if button_sized(ui, ok, None, if danger { Btn::Danger } else { Btn::Primary }, vec2(w, 36.0), enabled).clicked() {
            res.0 = true;
        }
        if button(ui, &tr!("common.cancel"), Btn::Secondary, 36.0).clicked() {
            res.1 = true;
        }
    });
    res
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(mut modal) = app.modal.take() else { return };
    let p = pal();
    let mut keep = true;
    let enter = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    let resp = egui::Modal::new(egui::Id::unique("modal")).backdrop_color(p.scrim).frame(frame()).show(ctx, |ui| {
        ui.spacing_mut().item_spacing.y = 10.0;
        match &mut modal {
            Modal::Subject { id, name, color } => {
                ui.set_width(420.0);
                title(ui, &tr!(if id.is_some() { "modal.edit_subject" } else { "modal.new_subject" }), &tr!("modal.subject_hint"));
                caps_label(ui, &tr!("modal.name"));
                let r = text_field(ui, name, &tr!("modal.subject_example"), 372.0, 36.0);
                if id.is_none() && !r.has_focus() && name.is_empty() {
                    r.request_focus();
                }
                caps_label(ui, &tr!("modal.color"));
                ui.horizontal(|ui| {
                    for i in 0..8 {
                        let (r, resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
                        ui.painter().circle_filled(r.center(), 11.0, subject_color(i));
                        if *color == i {
                            ui.painter().circle_stroke(r.center(), 14.5, Stroke::new(2.0, p.text));
                        }
                        a11y(&resp, egui::accesskit::Role::RadioButton, &tr!("modal.color_n", n = i + 1), Some(*color == i));
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            *color = i;
                        }
                    }
                });
                let (ok, cancel) = actions(ui, &tr!(if id.is_some() { "common.save" } else { "common.create" }), false, !name.trim().is_empty());
                if cancel {
                    keep = false;
                }
                if (ok || enter) && !name.trim().is_empty() {
                    let r = match id {
                        Some(id) => app.subject(*id).cloned().map(|mut s| {
                            s.name = name.trim().to_owned();
                            s.color = *color;
                            app.db.update_subject(&s).map(|_| s.id)
                        }),
                        None => Some(app.db.add_subject(name.trim(), *color)),
                    };
                    match r {
                        Some(Ok(sid)) => {
                            // O baralho raiz acompanha o nome da disciplina.
                            if let Some(mut d) = app.decks.iter().find(|d| d.subject_id == sid && d.parent_id.is_none()).cloned() {
                                if id.is_some() && app.root_decks(sid).len() == 1 && d.name != name.trim() {
                                    d.name = name.trim().to_owned();
                                    let _ = app.db.update_deck(&d);
                                }
                            }
                            app.reload();
                            if id.is_none() {
                                app.open_subject(sid);
                            }
                        }
                        Some(Err(e)) => app.error(e),
                        None => {}
                    }
                    keep = false;
                }
            }
            Modal::DeleteSubject(id) => {
                ui.set_width(440.0);
                let name = app.subject(*id).map(|s| s.name.clone()).unwrap_or_default();
                let cards = crate::stats::card_counts(&app.db, &crate::stats::Scope(Some(&app.subject_decks(*id)))).map(|c| c.total()).unwrap_or(0);
                let pages = app.db.list_pages(*id).map(|v| v.len()).unwrap_or(0);
                let questions = app.db.subject_question_count(*id).unwrap_or(0);
                let text = if questions > 0 {
                    tr!("modal.delete_subject_text_q", pages = tr_n!("modal.n_pages", pages), cards = tr_n!("modal.n_cards", cards), questions = tr_n!("modal.n_questions", questions as usize))
                } else {
                    tr!("modal.delete_subject_text", pages = tr_n!("modal.n_pages", pages), cards = tr_n!("modal.n_cards", cards))
                };
                title(ui, &tr!("modal.delete_q", name = name), &text);
                let (ok, cancel) = actions(ui, &tr!("modal.delete_subject"), true, true);
                if cancel {
                    keep = false;
                }
                if ok {
                    app.maybe_backup(true);
                    if app.page.as_ref().is_some_and(|p| p.meta.subject_id == *id) {
                        app.page = None;
                    }
                    if let Err(e) = app.db.delete_subject(*id) {
                        app.error(e);
                    }
                    app.reload();
                    app.go(Screen::Dashboard);
                    keep = false;
                }
            }
            Modal::Deck { id, subject, parent, name } => {
                ui.set_width(420.0);
                let sub = match parent {
                    Some(pid) => tr!("modal.inside", path = app.deck_path(*pid)),
                    None => tr!("modal.in", name = app.subject(*subject).map(|s| s.name.as_str()).unwrap_or("")),
                };
                title(ui, &tr!(if id.is_some() { "modal.rename_deck" } else { "modal.new_deck" }), &sub);
                let r = text_field(ui, name, &tr!("modal.deck_name"), 372.0, 36.0);
                if !r.has_focus() && name.is_empty() {
                    r.request_focus();
                }
                let (ok, cancel) = actions(ui, &tr!(if id.is_some() { "common.save" } else { "common.create" }), false, !name.trim().is_empty());
                if cancel {
                    keep = false;
                }
                if (ok || enter) && !name.trim().is_empty() {
                    let r = match id {
                        Some(id) => app.deck(*id).cloned().map(|mut d| {
                            d.name = name.trim().to_owned();
                            app.db.update_deck(&d)
                        }),
                        None => Some(app.db.add_deck(*subject, *parent, name.trim()).map(|_| ())),
                    };
                    if let Some(Err(e)) = r {
                        app.error(e);
                    }
                    app.reload();
                    keep = false;
                }
            }
            Modal::DeleteDeck(id) => {
                ui.set_width(440.0);
                let ids = crate::db::subtree(&app.decks, *id);
                let cards = crate::stats::card_counts(&app.db, &crate::stats::Scope(Some(&ids))).map(|c| c.total()).unwrap_or(0);
                title(ui, &tr!("modal.delete_q", name = app.deck_path(*id)), &tr!("modal.delete_deck_text", subdecks = tr_n!("modal.n_subdecks", ids.len() - 1), cards = tr_n!("modal.n_cards", cards)));
                let (ok, cancel) = actions(ui, &tr!("common.delete"), true, true);
                if cancel {
                    keep = false;
                }
                if ok {
                    app.maybe_backup(true);
                    let decks = app.decks.clone();
                    if let Err(e) = app.db.delete_deck(*id, &decks) {
                        app.error(e);
                    }
                    app.reload();
                    keep = false;
                }
            }
            Modal::DeletePage(id) => {
                ui.set_width(420.0);
                let t = app.db.page(*id).ok().flatten().map(|p| p.title).unwrap_or_default();
                title(ui, &tr!("modal.delete_q", name = t), &tr!("modal.delete_page_text"));
                let (ok, cancel) = actions(ui, &tr!("modal.delete_page"), true, true);
                if cancel {
                    keep = false;
                }
                if ok {
                    if app.page.as_ref().is_some_and(|p| p.meta.id == *id) {
                        app.page = None;
                    }
                    if let Err(e) = app.db.delete_page(*id) {
                        app.error(e);
                    }
                    app.data_version += 1;
                    keep = false;
                }
            }
            Modal::DeleteNotes(ids) => {
                ui.set_width(420.0);
                title(ui, &tr_n!("modal.delete_notes_q", ids.len()), &tr!("modal.delete_notes_text"));
                let (ok, cancel) = actions(ui, &tr!("common.delete"), true, true);
                if cancel {
                    keep = false;
                }
                if ok {
                    if let Err(e) = app.db.delete_notes(ids) {
                        app.error(e);
                    }
                    app.browser.selected.clear();
                    app.browser.dirty = true;
                    app.changed();
                    keep = false;
                }
            }
            Modal::CardInfo(id) => {
                ui.set_width(520.0);
                match app.db.card(*id).ok().flatten() {
                    Some(card) => {
                        egui::ScrollArea::vertical().max_height(560.0).show(ui, |ui| browser::card_details(app, ui, &card, false));
                    }
                    None => {
                        label(ui, &tr!("modal.card_not_found"), serif(14.0, W::Regular), p.muted);
                    }
                }
                ui.allocate_ui_with_layout(vec2(ui.available_width(), 34.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if button(ui, &tr!("common.close"), Btn::Secondary, 34.0).clicked() {
                        keep = false;
                    }
                });
            }
            Modal::Versions(page) => {
                ui.set_width(520.0);
                title(ui, &tr!("modal.page_history"), &tr!("modal.page_history_text"));
                let versions = app.db.versions(*page).unwrap_or_default();
                if versions.is_empty() {
                    label(ui, &tr!("modal.no_versions"), serif(13.0, W::Italic), p.muted);
                }
                let mut restore: Option<(String, Vec<Block>)> = None;
                egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                    for (vid, at, t, blocks) in &versions {
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
                        ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0, p.line_row));
                        let when = {
                            use chrono::TimeZone;
                            chrono::Local.timestamp_millis_opt(*at).single().map(|t| t.format(&tr!("modal.datetime")).to_string()).unwrap_or_default()
                        };
                        text(ui.painter(), pos2(r.left(), r.center().y - 8.0), Align2::LEFT_CENTER, &when, serif(13.0, W::Semi), p.text, 200.0);
                        text(ui.painter(), pos2(r.left(), r.center().y + 9.0), Align2::LEFT_CENTER, &tr_n!("modal.blocks", blocks.len(), title = t), serif(12.0, W::Regular), p.muted, 300.0);
                        let br = Rect::from_min_size(pos2(r.right() - 96.0, r.center().y - 14.0), vec2(96.0, 28.0));
                        let mut bu = ui.new_child(egui::UiBuilder::new().max_rect(br));
                        if button_sized(&mut bu, &tr!("modal.restore"), None, Btn::Secondary, vec2(96.0, 28.0), true).clicked() {
                            restore = Some((t.clone(), blocks.clone()));
                        }
                        let _ = vid;
                    }
                });
                if let Some((t, blocks)) = restore {
                    if let Some(ed) = app.page.as_mut().filter(|e| e.meta.id == *page) {
                        ed.snapshot(&app.db);
                        ed.blocks = blocks.clone();
                        ed.title = t.clone();
                    }
                    let _ = app.db.save_blocks(*page, &t, &blocks);
                    if let Ok(Some(meta)) = app.db.page(*page) {
                        if let Ok(ed) = super::page::PageEditor::open(&app.db, meta) {
                            if app.page.as_ref().is_some_and(|e| e.meta.id == *page) {
                                app.page = Some(ed);
                            }
                        }
                    }
                    app.data_version += 1;
                    app.toast(tr!("toast.version_restored"));
                    keep = false;
                }
                ui.allocate_ui_with_layout(vec2(ui.available_width(), 34.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if button(ui, &tr!("common.close"), Btn::Secondary, 34.0).clicked() {
                        keep = false;
                    }
                });
            }
            Modal::Viewer(name, zoom) => {
                let screen = ctx.content_rect();
                let max = vec2(screen.width() - 120.0, screen.height() - 160.0);
                ui.set_max_size(max);
                let scroll = ctx.input(|i| i.smooth_scroll_delta.y);
                if scroll != 0.0 {
                    *zoom = (*zoom * (1.0 + scroll / 400.0)).clamp(0.2, 6.0);
                }
                egui::ScrollArea::both().max_width(max.x).max_height(max.y - 40.0).show(ui, |ui| {
                    let img = egui::Image::new(crate::media::uri(&app.db.media_dir(), name)).fit_to_original_size(*zoom);
                    ui.add(img);
                });
                ui.horizontal(|ui| {
                    label(ui, &tr!("modal.zoom_hint", pct = (*zoom * 100.0).round()), serif(12.0, W::Italic), p.muted);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if button(ui, &tr!("common.close"), Btn::Secondary, 32.0).clicked() {
                            keep = false;
                        }
                        if button(ui, "100%", Btn::Ghost, 32.0).clicked() {
                            *zoom = 1.0;
                        }
                    });
                });
            }
            Modal::CustomStudy { deck, kind, days, pct: pc, limit, query } => {
                ui.set_width(480.0);
                let scope = deck.map(|d| app.deck_path(d)).unwrap_or_else(|| tr!("review.all_subjects"));
                title(ui, &tr!("custom.title"), &tr!("custom.subtitle", scope = scope));
                let opts = ["custom.forgotten", "custom.ahead", "custom.new_added", "custom.at_risk", "custom.flagged", "custom.search"].map(|k| tr!(k));
                for (i, o) in opts.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(vec2(432.0, 30.0), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, CornerRadius::same(6), p.hover);
                    }
                    ui.painter().circle_stroke(pos2(r.left() + 12.0, r.center().y), 7.0, Stroke::new(1.2, if *kind == i { p.accent } else { p.border_strong }));
                    if *kind == i {
                        ui.painter().circle_filled(pos2(r.left() + 12.0, r.center().y), 4.0, p.accent);
                    }
                    text(ui.painter(), pos2(r.left() + 28.0, r.center().y), Align2::LEFT_CENTER, o.as_str(), serif(13.5, W::Regular), p.text2, 400.0);
                    a11y(&resp, egui::accesskit::Role::RadioButton, o, Some(*kind == i));
                    if resp.clicked() {
                        *kind = i;
                    }
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    match *kind {
                        0..=2 => {
                            label(ui, &tr!(if *kind == 1 { "custom.next" } else { "custom.last" }), serif(13.0, W::Regular), p.text2);
                            number_field(ui, "days", days, &tr!("custom.days"), 110.0);
                        }
                        3 => {
                            label(ui, &tr!("custom.r_below"), serif(13.0, W::Regular), p.text2);
                            number_field(ui, "pct", pc, "%", 90.0);
                        }
                        5 => {
                            text_field(ui, query, &tr!("custom.search_hint"), 432.0, 36.0);
                        }
                        _ => {}
                    }
                });
                ui.horizontal(|ui| {
                    label(ui, &tr!("custom.max_cards"), serif(13.0, W::Regular), p.text2);
                    number_field(ui, "limit", limit, "", 90.0);
                });
                let (ok, cancel) = actions(ui, &tr!("nav.study"), false, true);
                if cancel {
                    keep = false;
                }
                if ok {
                    let base = deck.map(|d| format!("deck:\"{}\" ", crate::search::deck_path(&app.decks, d))).unwrap_or_default();
                    let q = match *kind {
                        0 => format!("{base}rated:{}:1", (*days).max(1)),
                        1 => format!("{base}is:review prop:due<={}", (*days).max(1)),
                        2 => format!("{base}is:new added:{}", (*days).max(1)),
                        3 => format!("{base}is:review prop:r<{}", (*pc).clamp(1, 100) as f32 / 100.0),
                        4 => format!("{base}is:flagged"),
                        _ => format!("{base}{query}"),
                    };
                    match browser::search_cards(app, &q) {
                        Ok(mut cards) => {
                            cards.retain(|c| c.queue != crate::srs::Queue::Suspended);
                            cards.truncate((*limit).max(1) as usize);
                            if cards.is_empty() {
                                app.toast(tr!("toast.no_cards_match"));
                            } else {
                                let ids = cards.iter().map(|c| c.id).collect();
                                keep = false;
                                app.modal = None;
                                review::start(app, review::Scope::Cards(ids, tr!("custom.session_label", kind = opts[*kind])));
                                return;
                            }
                        }
                        Err(e) => app.error(e),
                    }
                }
            }
            Modal::Bank { id, subject, name } => {
                ui.set_width(420.0);
                title(ui, &tr!(if id.is_some() { "quiz.rename_bank" } else { "quiz.new_bank" }), &tr!("quiz.bank_hint"));
                let r = text_field(ui, name, &tr!("quiz.bank_example"), 372.0, 36.0);
                if !r.has_focus() && name.is_empty() {
                    r.request_focus();
                }
                let (ok, cancel) = actions(ui, &tr!(if id.is_some() { "common.save" } else { "common.create" }), false, !name.trim().is_empty());
                if cancel {
                    keep = false;
                }
                if (ok || enter) && !name.trim().is_empty() {
                    let r = match id {
                        Some(id) => app.db.rename_bank(*id, name.trim()),
                        None => app.db.add_bank(*subject, name.trim()).map(|_| ()),
                    };
                    if let Err(e) = r {
                        app.error(e);
                    }
                    app.data_version += 1;
                    keep = false;
                }
            }
            Modal::DeleteBank(id) => {
                ui.set_width(440.0);
                let name = app.db.bank(*id).ok().flatten().map(|b| b.name).unwrap_or_default();
                let n = app.db.list_questions(*id).map(|v| v.len()).unwrap_or(0);
                title(ui, &tr!("modal.delete_q", name = name), &tr!("quiz.delete_bank_text", questions = tr_n!("modal.n_questions", n)));
                let (ok, cancel) = actions(ui, &tr!("quiz.delete_bank"), true, true);
                if cancel {
                    keep = false;
                }
                if ok {
                    app.maybe_backup(true);
                    if let Err(e) = app.db.delete_bank(*id) {
                        app.error(e);
                    }
                    app.data_version += 1;
                    keep = false;
                }
            }
            Modal::DeleteQuestions(ids) => {
                ui.set_width(420.0);
                title(ui, &tr_n!("quiz.delete_questions_q", ids.len()), &tr!("quiz.delete_questions_text"));
                let (ok, cancel) = actions(ui, &tr!("common.delete"), true, true);
                if cancel {
                    keep = false;
                }
                if ok {
                    if let Err(e) = app.db.delete_questions(ids) {
                        app.error(e);
                    }
                    app.data_version += 1;
                    keep = false;
                }
            }
            Modal::QuizSetup(s) => {
                super::questions::setup_ui(app, ui, s, &mut keep, enter);
            }
            Modal::ImportCsv(imp) => {
                ui.set_width(620.0);
                csv_ui(app, ui, imp, &mut keep);
            }
            Modal::WebExport { decks, banks } => {
                ui.set_width(520.0);
                web_ui(app, ui, decks, banks, &mut keep);
            }
            Modal::PasteImport(imp) => {
                ui.set_width(680.0);
                paste_ui(app, ui, imp, &mut keep);
            }
            Modal::NewPreset { name, from } => {
                ui.set_width(420.0);
                title(ui, &tr!("modal.new_preset"), &tr!("modal.new_preset_text"));
                let r = text_field(ui, name, &tr!("modal.preset_example"), 372.0, 36.0);
                if !r.has_focus() && name.is_empty() {
                    r.request_focus();
                }
                let (ok, cancel) = actions(ui, &tr!("common.create"), false, !name.trim().is_empty());
                if cancel {
                    keep = false;
                }
                if (ok || enter) && !name.trim().is_empty() {
                    let base = app.preset(*from).cloned();
                    let cfg = base.as_ref().map(|b| b.cfg.clone()).unwrap_or_default();
                    let params = base.map(|b| b.params).unwrap_or_default();
                    match app.db.add_preset(name.trim(), &cfg, &params) {
                        Ok(id) => {
                            app.reload();
                            app.preset_view = None;
                            app.go(Screen::Preset(id));
                        }
                        Err(e) => app.error(e),
                    }
                    keep = false;
                }
            }
            Modal::RenamePreset { id, name } => {
                ui.set_width(420.0);
                title(ui, &tr!("modal.rename_preset"), "");
                text_field(ui, name, &tr!("modal.name"), 372.0, 36.0);
                let (ok, cancel) = actions(ui, &tr!("common.save"), false, !name.trim().is_empty());
                if cancel {
                    keep = false;
                }
                if (ok || enter) && !name.trim().is_empty() {
                    if let Some(mut pr) = app.preset(*id).cloned() {
                        pr.name = name.trim().to_owned();
                        let _ = app.db.save_preset(&pr);
                    }
                    app.reload();
                    app.preset_view = None;
                    keep = false;
                }
            }
            Modal::MoveCards { ids, deck } => {
                ui.set_width(460.0);
                title(ui, &tr_n!("modal.move_cards", ids.len()), &tr!("modal.pick_deck"));
                let decks = app.decks.clone();
                let cur = app.deck_path(*deck);
                let color = app.subject_color_of_deck(*deck);
                select_field(ui, "move_deck", &cur, Some(color), 412.0, 36.0, |ui| {
                    for s in app.subjects.clone() {
                        for d in decks.iter().filter(|d| d.subject_id == s.id) {
                            if menu_item_ex(ui, &app.deck_path(d.id), Some(subject_color(s.color)), d.id == *deck, None).clicked() {
                                *deck = d.id;
                            }
                        }
                    }
                });
                let (ok, cancel) = actions(ui, &tr!("modal.move"), false, true);
                if cancel {
                    keep = false;
                }
                if ok {
                    if let Err(e) = app.db.move_cards(ids, *deck) {
                        app.error(e);
                    }
                    app.browser.dirty = true;
                    app.changed();
                    keep = false;
                }
            }
            Modal::AddTags { note_ids, tags } => {
                ui.set_width(420.0);
                title(ui, &tr_n!("modal.add_tags", note_ids.len()), &tr!("modal.add_tags_text"));
                let r = text_field(ui, tags, &tr!("modal.tags_example"), 372.0, 36.0);
                if !r.has_focus() && tags.is_empty() {
                    r.request_focus();
                }
                let (ok, cancel) = actions(ui, &tr!("modal.apply"), false, !tags.trim().is_empty());
                if cancel {
                    keep = false;
                }
                if (ok || enter) && !tags.trim().is_empty() {
                    let notes = app.db.notes_by_ids(note_ids).unwrap_or_default();
                    for (_, mut n) in notes {
                        let mut list: Vec<String> = n.tag_list();
                        for t in tags.split_whitespace() {
                            if let Some(rm) = t.strip_prefix('-') {
                                list.retain(|x| x != rm);
                            } else {
                                list.push(t.trim_start_matches('#').to_owned());
                            }
                        }
                        n.tags = list.join(" ");
                        let deck = app.db.note_cards(n.id).ok().and_then(|c| c.first().map(|c| c.deck_id)).unwrap_or(1);
                        let _ = app.db.update_note(&mut n, deck);
                    }
                    app.browser.dirty = true;
                    app.changed();
                    keep = false;
                }
            }
        }
    });
    if resp.should_close() {
        keep = false;
    }
    if keep && app.modal.is_none() {
        app.modal = Some(modal);
    }
}

// ─────────────────────── Discite web ───────────────────────

fn web_ui(app: &mut App, ui: &mut Ui, decks: &mut Vec<i64>, banks: &mut Vec<i64>, keep: &mut bool) {
    title(ui, &tr!("web.title"), &tr!("web.text"));
    let all_banks: Vec<_> = app.subjects.iter().flat_map(|s| app.db.list_banks(s.id).unwrap_or_default()).collect();
    egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        for s in app.subjects.clone() {
            label(ui, &s.name, serif(15.0, W::Semi), subject_color(s.color));
            caps_label(ui, &tr!("web.decks"));
            for d in app.decks.clone().iter().filter(|d| d.subject_id == s.id) {
                let mut on = decks.contains(&d.id);
                if checkbox(ui, &mut on, &app.deck_path(d.id)).clicked() {
                    if on { decks.push(d.id) } else { decks.retain(|x| *x != d.id) }
                }
            }
            let mine: Vec<_> = all_banks.iter().filter(|b| b.subject_id == s.id).collect();
            if !mine.is_empty() {
                caps_label(ui, &tr!("web.banks"));
            }
            for b in mine {
                let mut on = banks.contains(&b.id);
                if checkbox(ui, &mut on, &b.name).clicked() {
                    if on { banks.push(b.id) } else { banks.retain(|x| *x != b.id) }
                }
            }
            ui.add_space(6.0);
        }
    });
    let (ok, cancel) = actions(ui, &tr!("web.save"), false, !decks.is_empty() || !banks.is_empty());
    if cancel {
        *keep = false;
    }
    if ok {
        let name = format!("discite-web-{}.json", chrono::Local::now().format("%Y%m%d-%H%M"));
        if let Some(path) = rfd::FileDialog::new().set_file_name(name).add_filter(tr!("web.filter"), &["json"]).save_file() {
            match crate::web::pack(&app.db, decks, banks, &app.clock).and_then(|(text, n)| std::fs::write(&path, text).map(|_| n).map_err(Into::into)) {
                Ok(n) => app.toast(tr!("web.packed", cards = n.cards, questions = n.questions, skipped = n.skipped)),
                Err(e) => app.error(e),
            }
            *keep = false;
        }
    }
}

/// Junta o progresso baixado do Discite web.
pub fn web_merge(app: &mut App) {
    let Some(path) = rfd::FileDialog::new().add_filter(tr!("web.filter"), &["json"]).pick_file() else { return };
    let res = std::fs::read_to_string(&path).map_err(anyhow::Error::from).and_then(|t| crate::web::merge(&app.db, &t, &app.decks, &app.presets, &app.clock));
    match res {
        Ok(m) => {
            app.toast(tr!("web.merged", reviews = m.reviews, answers = m.answers, older = m.older, unknown = m.unknown));
            app.data_version += 1;
            app.changed();
        }
        Err(e) => app.error(e),
    }
}

// ─────────────────────── Colar cartões e questões ───────────────────────

/// Abre o diálogo de colar. `page`: a página aberta (vira a origem dos itens).
pub fn paste_import(app: &mut App, subject: i64, page: Option<i64>) {
    let deck = app.cfg.last_deck.filter(|d| app.deck(*d).is_some_and(|d| d.subject_id == subject)).or_else(|| app.root_decks(subject).first().map(|d| d.id)).unwrap_or(0);
    let banks = app.db.list_banks(subject).unwrap_or_default();
    let all: Vec<_> = app.db.all_pages().unwrap_or_default().into_iter().filter(|p| p.subject_id == subject).collect();
    let mut pages = vec![];
    fn walk(all: &[crate::db::PageMeta], parent: Option<i64>, depth: usize, out: &mut Vec<(i64, String, usize)>) {
        for p in all.iter().filter(|p| p.parent_id == parent) {
            out.push((p.id, p.title.clone(), depth));
            walk(all, Some(p.id), depth + 1, out);
        }
    }
    walk(&all, None, 0, &mut pages);
    let bank = banks.first().map(|b| b.id);
    app.modal = Some(Modal::PasteImport(Box::new(PasteImport { subject, text: String::new(), deck, bank, page, banks, pages, tags: String::new() })));
}

fn paste_ui(app: &mut App, ui: &mut Ui, imp: &mut PasteImport, keep: &mut bool) {
    let p = pal();
    title(ui, &tr!("import.title"), &tr!("import.text"));
    if button(ui, &tr!("import.copy_prompt"), Btn::Secondary, 32.0).clicked() {
        ui.ctx().copy_text(crate::import::prompt().to_owned());
        app.toast(tr!("import.prompt_copied"));
    }
    ui.add_space(10.0);
    egui::Frame::NONE.fill(p.input).stroke(Stroke::new(1.0, p.border_control)).corner_radius(8).inner_margin(8).show(ui, |ui| {
        egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
            ui.add(egui::TextEdit::multiline(&mut imp.text).hint_text(tr!("import.paste_here")).font(mono(12.0)).frame(egui::Frame::NONE).desired_width(f32::INFINITY).desired_rows(10));
        });
    });
    // shortcut: relê o JSON a cada quadro; colagens de centenas de KB podem pesar.
    let batch = crate::import::parse(&imp.text);
    let cards: usize = batch.notes.iter().map(|n| crate::cards::card_ords(n.kind, &n.fields).len()).sum();
    ui.add_space(10.0);
    let decks: Vec<_> = app.decks.iter().filter(|d| d.subject_id == imp.subject).cloned().collect();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        ui.vertical(|ui| {
            ui.set_width(210.0);
            caps_label(ui, &tr!("import.deck"));
            let cur = if imp.deck == 0 { tr!("import.no_deck") } else { app.deck_path(imp.deck) };
            select_field(ui, "paste_deck", &cur, None, 210.0, 34.0, |ui| {
                for d in &decks {
                    if menu_item(ui, &app.deck_path(d.id), d.id == imp.deck).clicked() {
                        imp.deck = d.id;
                    }
                }
            });
        });
        ui.vertical(|ui| {
            ui.set_width(210.0);
            caps_label(ui, &tr!("import.bank"));
            let cur = imp.bank.and_then(|b| imp.banks.iter().find(|x| x.id == b)).map_or_else(|| tr!("import.new_bank"), |b| b.name.clone());
            select_field(ui, "paste_bank", &cur, None, 210.0, 34.0, |ui| {
                for b in &imp.banks {
                    if menu_item(ui, &b.name, imp.bank == Some(b.id)).clicked() {
                        imp.bank = Some(b.id);
                    }
                }
                if menu_item(ui, &tr!("import.new_bank"), imp.bank.is_none()).clicked() {
                    imp.bank = None;
                }
            });
        });
        ui.vertical(|ui| {
            ui.set_width(210.0);
            caps_label(ui, &tr!("import.page"));
            let cur = imp.page.and_then(|id| imp.pages.iter().find(|x| x.0 == id)).map_or_else(|| tr!("import.no_page"), |x| x.1.clone());
            select_field(ui, "paste_page", &cur, None, 210.0, 34.0, |ui| {
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    if menu_item(ui, &tr!("import.no_page"), imp.page.is_none()).clicked() {
                        imp.page = None;
                    }
                    for (id, t, depth) in &imp.pages {
                        if menu_item(ui, &format!("{}{t}", "   ".repeat(*depth)), imp.page == Some(*id)).clicked() {
                            imp.page = Some(*id);
                        }
                    }
                });
            });
        });
    });
    ui.add_space(10.0);
    caps_label(ui, &tr!("import.tags"));
    text_field(ui, &mut imp.tags, &tr!("import.tags_hint"), 650.0, 34.0);
    ui.add_space(10.0);
    if !batch.notes.is_empty() || !batch.questions.is_empty() {
        label(ui, &tr!("import.summary", cards = cards, notes = batch.notes.len(), questions = batch.questions.len()), serif(14.0, W::Semi), p.text);
    }
    if !batch.notes.is_empty() && imp.deck == 0 {
        label(ui, &tr!("import.need_deck"), serif(13.0, W::Italic), p.again);
    }
    for e in batch.errors.iter().take(6) {
        label(ui, e, serif(13.0, W::Italic), p.again);
    }
    if batch.errors.len() > 6 {
        label(ui, &tr!("import.more_errors", n = batch.errors.len() - 6), serif(13.0, W::Italic), p.again);
    }
    let ready = (!batch.notes.is_empty() && imp.deck != 0) || !batch.questions.is_empty();
    let (ok, cancel) = actions(ui, &tr!("import.import"), false, ready);
    if cancel {
        *keep = false;
    }
    if !ok {
        return;
    }
    let mut made = 0;
    if imp.deck != 0 {
        for mut n in batch.notes {
            n.source_page = imp.page;
            let mut tags: Vec<&str> = vec![];
            for t in n.tags.split_whitespace().chain(imp.tags.split_whitespace()).map(|t| t.trim_start_matches('#')) {
                if !t.is_empty() && !tags.contains(&t) {
                    tags.push(t);
                }
            }
            n.tags = tags.join(" ");
            match app.db.add_note(&mut n, imp.deck) {
                Ok(c) => made += c,
                Err(e) => {
                    app.error(e);
                    return;
                }
            }
        }
    }
    let mut asked = 0;
    if !batch.questions.is_empty() {
        let bank = match imp.bank {
            Some(b) => b,
            None => match app.db.add_bank(imp.subject, &tr!("import.new_bank_name")) {
                Ok(b) => b,
                Err(e) => {
                    app.error(e);
                    return;
                }
            },
        };
        for q in batch.questions {
            let mut x = crate::quiz::Question::new(bank);
            x.stem = q.stem;
            x.options = q.options;
            x.answer = q.answer;
            x.explanation = q.explanation;
            x.source_page = imp.page;
            if let Err(e) = app.db.save_question(&mut x) {
                app.error(e);
                return;
            }
            asked += 1;
        }
    }
    app.changed();
    app.data_version += 1;
    app.toast(tr!("import.done", cards = made, questions = asked));
    *keep = false;
}

// ───────────────────────────── CSV ─────────────────────────────

/// Abre o seletor de arquivo e o diálogo de mapeamento.
pub fn import_csv(app: &mut App, subject: i64) {
    let Some(path) = rfd::FileDialog::new().add_filter("CSV / TSV", &["csv", "tsv", "txt"]).pick_file() else { return };
    let text = match std::fs::read(&path) {
        Ok(b) => String::from_utf8_lossy(&b).trim_start_matches('\u{feff}').to_owned(),
        Err(e) => {
            app.error(e);
            return;
        }
    };
    let rows = parse_csv(&text);
    if rows.is_empty() {
        app.toast(tr!("toast.empty_file"));
        return;
    }
    let cols = rows.iter().map(|r| r.len()).max().unwrap_or(1);
    let deck = app.root_decks(subject).first().map(|d| d.id).or_else(|| app.decks.first().map(|d| d.id)).unwrap_or(0);
    let mapping = (0..cols).map(|i| if i < 3 { Some(i) } else { None }).collect();
    app.modal = Some(Modal::ImportCsv(Box::new(CsvImport { subject, path, rows, deck, kind: NoteKind::Basic, mapping, header: false })));
}

/// CSV com aspas; separador detectado (tab, ponto e vírgula ou vírgula).
pub fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let first = text.lines().next().unwrap_or("");
    let sep = [('\t', first.matches('\t').count()), (';', first.matches(';').count()), (',', first.matches(',').count())].into_iter().max_by_key(|x| x.1).map(|x| x.0).unwrap_or(',');
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            c if c == sep && !quoted => row.push(std::mem::take(&mut cell)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                if row.iter().any(|c| !c.trim().is_empty()) {
                    rows.push(std::mem::take(&mut row));
                } else {
                    row.clear();
                }
            }
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        if row.iter().any(|c| !c.trim().is_empty()) {
            rows.push(row);
        }
    }
    rows
}

fn csv_ui(app: &mut App, ui: &mut Ui, imp: &mut CsvImport, keep: &mut bool) {
    let p = pal();
    let fname = imp.path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    title(ui, &tr!("csv.title"), &tr_n!("csv.lines", imp.rows.len(), file = fname));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let kind = imp.kind;
        select_field(ui, "csv_kind", &kind.label(), None, 200.0, 36.0, |ui| {
            for k in [NoteKind::Basic, NoteKind::BasicReversed, NoteKind::Cloze, NoteKind::TypeIn] {
                if menu_item(ui, &k.label(), k == kind).clicked() {
                    imp.kind = k;
                }
            }
        });
        let decks = app.decks.clone();
        let cur = app.deck_path(imp.deck);
        select_field(ui, "csv_deck", &cur, Some(app.subject_color_of_deck(imp.deck)), 360.0, 36.0, |ui| {
            for d in decks.iter() {
                if menu_item(ui, &app.deck_path(d.id), d.id == imp.deck).clicked() {
                    imp.deck = d.id;
                }
            }
        });
    });
    checkbox(ui, &mut imp.header, &tr!("csv.header"));
    caps_label(ui, &tr!("csv.columns"));
    let fields = imp.kind.field_names();
    let cols = imp.mapping.len();
    egui::ScrollArea::horizontal().show(ui, |ui| {
        ui.horizontal(|ui| {
            for c in 0..cols {
                ui.vertical(|ui| {
                    ui.set_width(150.0);
                    let cur = match imp.mapping[c] {
                        None => tr!("csv.ignore"),
                        Some(usize::MAX) => tr!("csv.tags"),
                        Some(f) => fields.get(f).map(|s| tr!(s)).unwrap_or_else(|| tr!("csv.ignore")),
                    };
                    select_field(ui, ("csv_col", c), &cur, None, 150.0, 32.0, |ui| {
                        if menu_item(ui, &tr!("csv.ignore"), imp.mapping[c].is_none()).clicked() {
                            imp.mapping[c] = None;
                        }
                        for (fi, f) in fields.iter().enumerate() {
                            if menu_item(ui, &tr!(f), imp.mapping[c] == Some(fi)).clicked() {
                                imp.mapping[c] = Some(fi);
                            }
                        }
                        if menu_item(ui, &tr!("csv.tags"), imp.mapping[c] == Some(usize::MAX)).clicked() {
                            imp.mapping[c] = Some(usize::MAX);
                        }
                    });
                    for r in imp.rows.iter().take(4) {
                        let v = r.get(c).cloned().unwrap_or_default();
                        label(ui, &v.chars().take(40).collect::<String>(), serif(12.0, W::Regular), p.muted);
                    }
                });
            }
        });
    });
    let (ok, cancel) = actions(ui, &tr!("csv.import"), false, imp.mapping.iter().any(|m| *m == Some(0)));
    if cancel {
        *keep = false;
    }
    if ok {
        let mut made = 0;
        let mut notes = 0;
        let skip = if imp.header { 1 } else { 0 };
        for r in imp.rows.iter().skip(skip) {
            let mut n = Note::new(imp.kind);
            for (c, m) in imp.mapping.iter().enumerate() {
                let v = r.get(c).cloned().unwrap_or_default();
                match m {
                    Some(usize::MAX) => n.tags = format!("{} {v}", n.tags),
                    Some(f) if *f < n.fields.len() => n.fields[*f] = v.trim().to_owned(),
                    _ => {}
                }
            }
            if n.fields[0].trim().is_empty() || crate::cards::card_ords(n.kind, &n.fields).is_empty() {
                continue;
            }
            match app.db.add_note(&mut n, imp.deck) {
                Ok(c) => {
                    made += c;
                    notes += 1;
                }
                Err(e) => {
                    app.error(e);
                    break;
                }
            }
        }
        app.changed();
        app.toast(tr!("toast.csv_imported", notes = notes, cards = made));
        let _ = imp.subject;
        *keep = false;
    }
    let _ = StrokeKind::Inside;
}

#[cfg(test)]
mod tests {
    #[test]
    fn csv_quotes_and_separators() {
        let rows = super::parse_csv("frente;verso\n\"a; b\";\"linha\n2\"\n");
        assert_eq!(rows, vec![vec!["frente".to_owned(), "verso".to_owned()], vec!["a; b".to_owned(), "linha\n2".to_owned()]]);
    }
}
