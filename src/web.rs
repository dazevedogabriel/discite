//! Ida e volta com o Discite web, por arquivo (o desktop não faz login).
//!
//! Ida (`pack`): baralhos e bancos escolhidos viram um `web-pack` com o texto
//! já renderizado de cada cartão, o estado de agendamento e os presets.
//!
//! Volta (`merge`): o `web-progress` traz cada resposta dada na web com a hora.
//! O desktop reaplica, com o próprio agendador, só as respostas mais novas que
//! a última revisão local; as já importadas (mesma hora) e as mais antigas são
//! puladas. Assim dá para estudar nos dois lados e importar o mesmo arquivo de novo.

use crate::cards::NoteKind;
use crate::db::{Db, Deck, Preset, Rev};
use crate::srs::{self, Clock, Queue};
use anyhow::{Result, bail};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const PACK: &str = "web-pack";
pub const PROGRESS: &str = "web-progress";

#[derive(Debug, Default, PartialEq)]
pub struct Packed {
    pub cards: usize,
    pub questions: usize,
    /// Oclusões e questões com imagem ficam de fora (a web é só texto).
    pub skipped: usize,
}

/// Monta o arquivo para subir na web. Um baralho leva junto os sub-baralhos.
pub fn pack(db: &Db, decks: &[i64], banks: &[i64], clock: &Clock) -> Result<(String, Packed)> {
    let all = db.list_decks()?;
    let mut ids: Vec<i64> = vec![];
    fn walk(all: &[Deck], id: i64, out: &mut Vec<i64>) {
        if !out.contains(&id) {
            out.push(id);
            for d in all.iter().filter(|d| d.parent_id == Some(id)) {
                walk(all, d.id, out);
            }
        }
    }
    for &d in decks {
        walk(&all, d, &mut ids);
    }
    let subjects: HashMap<i64, (String, usize)> = db.list_subjects()?.into_iter().map(|s| (s.id, (s.name, s.color))).collect();
    let subject = |id: i64| subjects.get(&id).map(|(n, c)| json!({"id": id, "name": n, "color": c}));
    let presets = db.list_presets()?;
    let mut stats = Packed::default();
    let mut used_presets = HashSet::new();
    let deck_list: Vec<Value> = ids
        .iter()
        .filter_map(|id| all.iter().find(|d| d.id == *id))
        .map(|d| {
            used_presets.insert(d.preset_id);
            json!({"id": d.id, "parent": d.parent_id.filter(|p| ids.contains(p)), "subject": subject(d.subject_id), "name": crate::search::deck_path(&all, d.id), "preset": d.preset_id})
        })
        .collect();
    let mut cards = vec![];
    if !ids.is_empty() {
        let list = db.cards_where(&format!("c.deck_id IN ({}) ORDER BY c.deck_id, c.position", ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")))?;
        let mut notes = HashMap::new();
        for c in list {
            if !notes.contains_key(&c.note_id) {
                notes.insert(c.note_id, db.note(c.note_id)?);
            }
            let Some(n) = notes[&c.note_id].as_ref() else { continue };
            if n.kind == NoteKind::Occlusion {
                stats.skipped += 1;
                continue;
            }
            let f = crate::cards::render(n.kind, &n.fields, c.ord);
            let s = &c.s;
            cards.push(json!({
                "id": c.id, "deck": c.deck_id, "note": n.id, "kind": n.kind.key(), "ord": c.ord, "position": c.position, "tags": n.tags,
                "question": html(&f.question), "answer": html(&f.answer), "extra": html(&f.extra), "cloze_back": f.cloze_back.as_deref().map(html), "type_answer": f.type_answer,
                "state": s.state as i64, "queue": c.queue as i64, "due": s.due, "step": s.step,
                "stability": s.stability, "difficulty": s.difficulty, "ease": s.ease, "interval": s.interval,
                "reps": s.reps, "lapses": s.lapses, "last_review": s.last_review, "flagged": c.flagged, "leech": c.leech,
            }));
        }
    }
    stats.cards = cards.len();
    let mut bank_list = vec![];
    let mut questions = vec![];
    for &b in banks {
        let Some(bank) = db.bank(b)? else { continue };
        bank_list.push(json!({"id": bank.id, "subject": subject(bank.subject_id), "name": bank.name}));
        for q in db.list_questions(b)? {
            if !q.image.is_empty() {
                stats.skipped += 1;
                continue;
            }
            let last_at: Option<i64> = db.conn.query_row("SELECT MAX(at) FROM qlog WHERE question_id = ?1", [q.id], |r| r.get(0))?;
            questions.push(json!({
                "id": q.id, "bank": q.bank_id, "stem": html(&q.stem), "options": q.options.iter().map(|o| html(o)).collect::<Vec<_>>(), "answer": q.answer, "explanation": html(&q.explanation),
                "due": q.due, "interval": q.interval, "attempts": q.attempts, "correct": q.correct, "last_ok": q.last_ok, "last_at": last_at,
            }));
        }
    }
    stats.questions = questions.len();
    let preset_list: Vec<Value> = presets.iter().filter(|p| used_presets.contains(&p.id)).map(|p| json!({"id": p.id, "name": p.name, "config": p.cfg, "params": p.params})).collect();
    let out = json!({
        "discite": PACK, "version": 1, "exported_at": srs::now_ms(), "rollover_hour": clock.rollover_hour,
        "presets": preset_list, "decks": deck_list, "cards": cards, "banks": bank_list, "questions": questions,
    });
    Ok((serde_json::to_string(&out)?, stats))
}

/// Marcação do Discite → HTML com classes (a web define as cores de cada tema).
/// Todo o texto sai escapado; imagens ficam de fora.
pub fn html(text: &str) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\n', "<br>");
    let mut parts = vec![];
    for seg in crate::rich::segments(text) {
        let crate::rich::Seg::Text(t) = seg else { continue };
        let mut out = String::new();
        for r in crate::rich::parse(&t) {
            if r.marker {
                continue;
            }
            let st = r.style;
            let mut cls: Vec<String> = [(st.bold, "b"), (st.italic, "i"), (st.underline, "u"), (st.strike, "s"), (st.code, "code"), (st.link, "link"), (st.gap, "gap"), (st.highlight && st.bg.is_none(), "mark")]
                .iter()
                .filter(|(on, _)| *on)
                .map(|(_, c)| c.to_string())
                .collect();
            if let Some(i) = st.ink {
                cls.push(format!("ink-{}", i.name()));
            }
            if let Some(i) = st.bg {
                cls.push(format!("bg-{}", i.name()));
            }
            let body = esc(&r.text);
            if cls.is_empty() { out.push_str(&body) } else { out.push_str(&format!("<span class=\"{}\">{body}</span>", cls.join(" "))) }
        }
        parts.push(out);
    }
    parts.join("<br>")
}

#[derive(Debug, Default, PartialEq)]
pub struct Merged {
    pub reviews: usize,
    pub answers: usize,
    /// Respostas da web mais antigas que o estudo feito depois no desktop.
    pub older: usize,
    /// Cartões ou questões que não existem mais no desktop, ou linhas inválidas.
    pub unknown: usize,
}

/// Aplica o progresso exportado pela web.
pub fn merge(db: &Db, text: &str, decks: &[Deck], presets: &[Preset], clock: &Clock) -> Result<Merged> {
    let root: Value = serde_json::from_str(text)?;
    if root["discite"] != PROGRESS {
        bail!(crate::tr!("web.not_progress"));
    }
    let mut m = Merged::default();
    // Sem transação externa (answer_question_at abre a sua): se falhar no meio,
    // importar o mesmo arquivo de novo completa, porque o que já entrou é pulado.

    let mut by_card: BTreeMap<i64, Vec<(i64, u32, i64)>> = BTreeMap::new();
    for r in root["reviews"].as_array().into_iter().flatten() {
        match (r["card"].as_i64(), r["at"].as_i64(), r["rating"].as_u64()) {
            (Some(c), Some(at), Some(rating @ 1..=4)) => by_card.entry(c).or_default().push((at, rating as u32, r["ms"].as_i64().unwrap_or(0).clamp(0, 600_000))),
            _ => m.unknown += 1,
        }
    }
    for (id, mut list) in by_card {
        let Some(mut card) = db.card(id)? else {
            m.unknown += list.len();
            continue;
        };
        let pid = decks.iter().find(|d| d.id == card.deck_id).map(|d| d.preset_id).unwrap_or(1);
        let Some(preset) = presets.iter().find(|p| p.id == pid).or(presets.first()) else { bail!("sem preset") };
        let (f, decay) = srs::fsrs_for(&preset.params);
        let mut st = db.conn.prepare("SELECT at FROM revlog WHERE card_id = ?1 AND undone = 0")?;
        let seen: HashSet<i64> = st.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        list.sort();
        let mut changed = false;
        for (at, rating, ms) in list {
            if seen.contains(&at) {
                continue;
            }
            if card.s.last_review.is_some_and(|l| at <= l) {
                m.older += 1;
                continue;
            }
            let zero = |_: i64| 0usize;
            let ctx = srs::Ctx { cfg: &preset.cfg, fsrs: &f, decay, clock: *clock, now: at, seed: card.id as u64 ^ (card.s.reps as u64) << 48, due_on_day: &zero, filtered: false };
            let out = srs::answer(&card.s, rating, &ctx);
            db.add_rev(&Rev {
                id: 0,
                card_id: id,
                at,
                rating,
                kind: out.kind,
                elapsed_days: out.elapsed_days,
                scheduled_days: out.scheduled_days,
                duration_ms: ms,
                state_before: card.s.state,
                state_after: out.sched.state,
                s_before: card.s.stability,
                s_after: out.sched.stability,
                d_before: card.s.difficulty,
                d_after: out.sched.difficulty,
                retrievability: out.retrievability,
                next_due: out.sched.due,
                algorithm: if preset.cfg.algorithm == srs::Algorithm::Fsrs { "fsrs-6".into() } else { "sm2".into() },
                preset_id: preset.id,
            })?;
            if out.became_leech {
                card.leech = true;
                if preset.cfg.leech_action == srs::LeechAction::Suspend {
                    card.queue = Queue::Suspended;
                }
            }
            card.s = out.sched;
            changed = true;
            m.reviews += 1;
        }
        if changed {
            db.save_card(&card)?;
        }
    }

    let mut by_q: BTreeMap<i64, Vec<(i64, usize, i64)>> = BTreeMap::new();
    for a in root["answers"].as_array().into_iter().flatten() {
        match (a["question"].as_i64(), a["at"].as_i64(), a["chosen"].as_u64()) {
            (Some(q), Some(at), Some(c @ 0..=3)) => by_q.entry(q).or_default().push((at, c as usize, a["ms"].as_i64().unwrap_or(0).clamp(0, 600_000))),
            _ => m.unknown += 1,
        }
    }
    for (id, mut list) in by_q {
        let Some(mut q) = db.question(id)? else {
            m.unknown += list.len();
            continue;
        };
        let mut st = db.conn.prepare("SELECT at FROM qlog WHERE question_id = ?1")?;
        let seen: Vec<i64> = st.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        let last = seen.iter().max().copied();
        list.sort();
        for (at, chosen, ms) in list {
            if seen.contains(&at) {
                continue;
            }
            if last.is_some_and(|l| at <= l) {
                m.older += 1;
                continue;
            }
            q = db.answer_question_at(&q, chosen, ms, clock, at)?;
            m.answers += 1;
        }
    }
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Note;
    use crate::quiz::Question;
    use crate::srs::{Algorithm, PresetConfig, Sched, State};

    fn sched_json(s: &Sched) -> Value {
        json!({"state": s.state as i64, "due": s.due, "step": s.step, "stability": s.stability, "difficulty": s.difficulty, "ease": s.ease,
               "interval": s.interval, "reps": s.reps, "lapses": s.lapses, "last_review": s.last_review})
    }

    /// Gera web/test/demo-pack.json com todos os baralhos e bancos do banco em
    /// DISCITE_DATA (o modo ?demo da web, só em desenvolvimento).
    #[test]
    #[ignore]
    fn dump_demo_pack() {
        let Some(dir) = std::env::var_os("DISCITE_DATA") else { return };
        let db = Db::open(std::path::Path::new(&dir)).unwrap();
        let decks: Vec<i64> = db.list_decks().unwrap().iter().filter(|d| d.parent_id.is_none()).map(|d| d.id).collect();
        let banks: Vec<i64> = db.list_subjects().unwrap().iter().flat_map(|s| db.list_banks(s.id).unwrap()).map(|b| b.id).collect();
        let (text, _) = pack(&db, &decks, &banks, &Clock { rollover_hour: 4 }).unwrap();
        std::fs::write(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("web/test/demo-pack.json"), text).unwrap();
    }

    /// Gera web/test/srs-cases.json: o agendador do Rust é a referência do port em JS.
    /// `cargo test --release dump_srs_cases -- --ignored`
    #[test]
    #[ignore]
    fn dump_srs_cases() {
        let clock = Clock { rollover_hour: 4 };
        let now: i64 = 1_796_000_000_000; // fixo: os casos não mudam a cada geração
        let day = srs::DAY_MS;
        let cards = [
            Sched::default(),
            Sched { state: State::Learning, step: 0, due: now, stability: Some(2.3), difficulty: Some(5.0), ease: 2.5, reps: 1, last_review: Some(now - 60_000), ..Default::default() },
            Sched { state: State::Learning, step: 1, due: now, stability: Some(2.3), difficulty: Some(5.0), ease: 2.5, reps: 2, last_review: Some(now - 600_000), ..Default::default() },
            Sched { state: State::Review, due: now - day, stability: Some(12.0), difficulty: Some(6.2), ease: 2.5, interval: 10.0, reps: 5, lapses: 1, last_review: Some(now - 11 * day), ..Default::default() },
            Sched { state: State::Review, due: now + 3 * day, stability: Some(80.0), difficulty: Some(3.1), ease: 2.8, interval: 60.0, reps: 9, lapses: 7, last_review: Some(now - 57 * day), ..Default::default() },
            Sched { state: State::Review, due: now - 40 * day, stability: Some(30.0), difficulty: Some(8.9), ease: 1.5, interval: 25.0, reps: 7, lapses: 2, last_review: Some(now - 65 * day), ..Default::default() },
            Sched { state: State::Relearning, step: 0, due: now, stability: Some(1.5), difficulty: Some(7.0), ease: 2.3, interval: 2.0, reps: 6, lapses: 2, last_review: Some(now - 600_000), ..Default::default() },
        ];
        let fsrs = PresetConfig::default();
        let sm2 = PresetConfig { algorithm: Algorithm::Sm2, ..Default::default() };
        let plain = PresetConfig { fuzz: false, learning_steps: vec![], relearning_steps: vec![], ..Default::default() };
        let balance_off = PresetConfig { load_balance: false, max_interval: 30, ..Default::default() };
        let custom: Vec<f32> = vec![0.3, 1.1, 2.9, 9.5, 6.2, 0.7, 2.8, 0.01, 1.7, 0.2, 0.9, 1.4, 0.07, 0.3, 1.5, 0.5, 2.0, 0.6, 0.1, 0.1, 0.2];
        let mut out = vec![];
        for (cfg, params) in [(&fsrs, vec![]), (&sm2, vec![]), (&plain, vec![]), (&balance_off, vec![]), (&fsrs, custom)] {
            let (f, decay) = srs::fsrs_for(&params);
            for (i, card) in cards.iter().enumerate() {
                for rating in 1..=4 {
                    let seed = 1_795_034_617_053u64 + i as u64;
                    let zero = |_: i64| 0usize;
                    let ctx = srs::Ctx { cfg, fsrs: &f, decay, clock, now, seed, due_on_day: &zero, filtered: false };
                    let o = srs::answer(card, rating, &ctx);
                    out.push(json!({"card": sched_json(card), "rating": rating, "now": now, "seed": seed.to_string(), "config": cfg, "params": params,
                        "out": sched_json(&o.sched), "kind": o.kind as i64, "leech": o.became_leech}));
                }
            }
        }
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("web/test/srs-cases.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, serde_json::to_string_pretty(&out).unwrap()).unwrap();
    }

    #[test]
    fn pack_then_merge_replays_only_new_answers() {
        let dir = std::env::temp_dir().join(format!("discite-web-{}", crate::db::new_id()));
        let db = Db::open(&dir).unwrap();
        let clock = Clock { rollover_hour: 4 };
        let sid = db.add_subject("Bio", 0).unwrap();
        let deck = db.list_decks().unwrap().into_iter().find(|d| d.subject_id == sid).unwrap().id;
        let sub = db.add_deck(sid, Some(deck), "Sub").unwrap();
        let mut n = Note::new(NoteKind::Cloze);
        n.fields[0] = "A {{c1::mitose}} gera {{c2::duas}} células".into();
        db.add_note(&mut n, sub).unwrap();
        let bank = db.first_bank(sid, "Bio").unwrap();
        let mut q = Question::new(bank);
        q.stem = "Qual?".into();
        q.options = ["a", "b", "c", "d"].map(String::from);
        db.save_question(&mut q).unwrap();

        let (text, stats) = pack(&db, &[deck], &[bank], &clock).unwrap();
        assert_eq!(stats, Packed { cards: 2, questions: 1, skipped: 0 });
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["decks"].as_array().unwrap().len(), 2, "o sub-baralho vai junto");
        let card = v["cards"][0]["id"].as_i64().unwrap();
        assert!(v["cards"][0]["question"].as_str().unwrap().contains(r#"<span class="gap">[ … ]</span>"#), "{}", v["cards"][0]["question"]);
        assert_eq!(html("**a** <{red|b}>\n`c`"), r#"<span class="b">a</span> &lt;<span class="ink-red">b</span>&gt;<br><span class="code">c</span>"#);
        assert_eq!(v["presets"].as_array().unwrap().len(), 1);

        let now = srs::now_ms();
        let progress = json!({"discite": PROGRESS, "version": 1,
            "reviews": [{"card": card, "at": now - 60_000, "rating": 3, "ms": 4000}, {"card": card, "at": now - 120_000, "rating": 1, "ms": 4000}, {"card": 999, "at": now, "rating": 3}, {"card": card, "at": now, "rating": 9}],
            "answers": [{"question": q.id, "at": now - 30_000, "chosen": 0, "ms": 9000}]}).to_string();
        let (decks, presets) = (db.list_decks().unwrap(), db.list_presets().unwrap());
        let m = merge(&db, &progress, &decks, &presets, &clock).unwrap();
        assert_eq!(m, Merged { reviews: 2, answers: 1, older: 0, unknown: 2 });
        let c = db.card(card).unwrap().unwrap();
        assert_eq!(c.s.reps, 2);
        assert_eq!(c.s.last_review, Some(now - 60_000));
        assert_eq!(db.question(q.id).unwrap().unwrap().correct, 1);

        // Importar de novo não duplica; uma resposta anterior ao estudo local é pulada.
        let again = json!({"discite": PROGRESS, "reviews": [{"card": card, "at": now - 60_000, "rating": 3}, {"card": card, "at": now - 90_000, "rating": 3}], "answers": []}).to_string();
        assert_eq!(merge(&db, &again, &decks, &presets, &clock).unwrap(), Merged { older: 1, ..Default::default() });
        assert!(merge(&db, &text, &decks, &presets, &clock).is_err(), "o pacote de ida não é progresso");
        let _ = std::fs::remove_dir_all(dir);
    }
}
