use hushpen_store::db::Database;
use hushpen_store::history::{self, Facts, MicKind, Place, Reprocessed, Row, Segment};
use std::path::Path;
use std::time::Instant;

fn open(path: &Path) -> Database {
    Database::open(&path.join("history").join("history.db")).unwrap()
}

fn dictation(id: &str, created_at: i64, text: &str) -> Row {
    Row {
        id: id.to_owned(),
        created_at,
        kind: "dictation".to_owned(),
        status: "completed".to_owned(),
        duration_ms: 2_000,
        model_id: Some("tiny.en".to_owned()),
        raw_text: Some(text.to_owned()),
        rule_text: Some(text.to_owned()),
        final_text: Some(text.to_owned()),
        insert_outcome: Some("pasted".to_owned()),
        target_app: Some("Target-gtk.py".to_owned()),
        audio_path: Some(format!("audio/{id}.wav")),
        ..Row::default()
    }
}

fn found(db: &Database, query: &str) -> Vec<String> {
    history::page(db, query, None, 50)
        .unwrap()
        .rows
        .into_iter()
        .map(|row| row.id)
        .collect()
}

#[test]
fn compression_cannot_restore_deleted_or_expired_audio() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    let mut row = dictation("A1", 1, "recording");
    history::save(&db, &row, &[]).unwrap();
    assert!(history::compact_audio(&db, "A1").unwrap());
    assert_eq!(history::audio_paths(&db).unwrap(), ["audio/A1.m4a"]);
    assert!(!history::compact_audio(&db, "A1").unwrap());
    history::delete(&db, "A1").unwrap();
    assert!(!history::compact_audio(&db, "A1").unwrap());
    row.audio_path = None;
    history::save(&db, &row, &[]).unwrap();
    assert!(!history::compact_audio(&db, "A1").unwrap());
    assert!(history::audio_paths(&db).unwrap().is_empty());
}

#[test]
fn a_saved_row_comes_back_with_every_field_and_its_segments() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    let mut row = dictation("A1", 10, "the quick brown fox");
    row.prompt = Some("Zyxtrel".to_owned());
    row.transcribe_ms = Some(352);
    row.cleanup_ms = Some(82);
    row.network_ms = Some(13);
    row.process_ms = Some(461);
    row.facts = Some(Facts {
        app_version: Some("2.8.0".to_owned()),
        speech_on: Some(Place::Here),
        cleanup_on: Some(Place::Server),
        cleanup_model: Some("kirinki-edit".to_owned()),
        gpu: Some(true),
        in_memory: Some(false),
        load_ms: Some(1_240),
        microphone: Some(MicKind::BuiltIn),
        read: None,
    });
    row.language_requested = Some("auto".to_owned());
    row.language_detected = Some("en".to_owned());
    let segments = [
        Segment {
            idx: 0,
            start_ms: 0,
            end_ms: 900,
            text: "the quick".to_owned(),
        },
        Segment {
            idx: 1,
            start_ms: 900,
            end_ms: 1_800,
            text: "brown fox".to_owned(),
        },
    ];

    history::save(&db, &row, &segments).unwrap();

    assert_eq!(history::get(&db, "A1").unwrap(), Some(row));
    assert_eq!(history::segments(&db, "A1").unwrap(), segments);
    assert_eq!(history::count(&db).unwrap(), 1);
    assert_eq!(history::get(&db, "missing").unwrap(), None);
}

#[test]
fn the_list_is_newest_first_and_pages_continue_where_the_last_one_ended() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    for n in 0..120 {
        history::save(&db, &dictation(&format!("R{n:03}"), n, "words"), &[]).unwrap();
    }

    let first = history::page(&db, "", None, 50).unwrap();
    assert_eq!(first.rows.len(), 50);
    assert_eq!(first.rows[0].id, "R119");
    let second = history::page(&db, "", first.next.as_ref(), 50).unwrap();
    assert_eq!(second.rows[0].id, "R069");
    let third = history::page(&db, "", second.next.as_ref(), 50).unwrap();
    assert_eq!(third.rows.len(), 20);
    assert_eq!(third.rows[19].id, "R000");
    assert!(third.next.is_none(), "the last page has no continuation");
}

#[test]
fn rows_with_the_same_time_keep_a_stable_order_across_pages() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    for n in 0..7 {
        history::save(&db, &dictation(&format!("S{n}"), 5, "same"), &[]).unwrap();
    }
    let first = history::page(&db, "", None, 3).unwrap();
    let second = history::page(&db, "", first.next.as_ref(), 3).unwrap();
    let third = history::page(&db, "", second.next.as_ref(), 3).unwrap();
    let ids: Vec<_> = [first, second, third]
        .into_iter()
        .flat_map(|page| page.rows)
        .map(|row| row.id)
        .collect();
    assert_eq!(ids, ["S6", "S5", "S4", "S3", "S2", "S1", "S0"]);
}

#[test]
fn search_matches_substrings_ignores_case_and_diacritics_and_handles_short_queries() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    history::save(&db, &dictation("cafe", 1, "Café meeting at noon"), &[]).unwrap();
    history::save(&db, &dictation("light", 2, "the lighthouse keeper"), &[]).unwrap();
    history::save(&db, &dictation("ok", 3, "ok then"), &[]).unwrap();

    assert_eq!(found(&db, "cafe"), ["cafe"]);
    assert_eq!(found(&db, "CAFÉ"), ["cafe"]);
    assert_eq!(found(&db, "ghthou"), ["light"]);
    assert_eq!(found(&db, "ok"), ["ok"]);
    assert_eq!(found(&db, "ok then"), ["ok"]);
    assert!(found(&db, "zzqqxx").is_empty());
    assert_eq!(found(&db, "  ").len(), 3, "a blank query lists everything");
}

#[test]
fn a_search_of_one_or_two_letters_ignores_accents_and_capitals() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    history::save(&db, &dictation("e", 1, "Éva"), &[]).unwrap();
    // The same letter written as a letter and a mark.
    history::save(&db, &dictation("n", 2, "man\u{303}ana"), &[]).unwrap();
    history::save(&db, &dictation("x", 3, "Юг"), &[]).unwrap();

    assert_eq!(found(&db, "e"), ["e"]);
    assert_eq!(found(&db, "é"), ["e"]);
    assert_eq!(found(&db, "EV"), ["e"]);
    assert_eq!(found(&db, "ñ"), ["n"]);
    assert_eq!(found(&db, "an"), ["n"]);
    assert_eq!(found(&db, "юг"), ["x"]);
    // A letter and its marks are one letter, so these are too short for the trigram index.
    assert_eq!(found(&db, "e\u{301}v"), ["e"]);
    history::save(&db, &dictation("m", 4, "m\u{1ead}t"), &[]).unwrap();
    assert_eq!(found(&db, "a\u{302}\u{323}"), ["m", "n", "e"]);
}

#[test]
fn a_short_search_finds_letters_whose_marks_stay() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    let rows = [
        ("io", "е\u{308}лка", "е\u{308}л"),
        ("breve", "И\u{306}горь", "и\u{306}г"),
        ("tonos", "α\u{301}βγ", "α\u{301}β"),
        ("dje", "đ\u{301}a", "đ\u{301}a"),
    ];
    for (at, (id, text, query)) in rows.into_iter().enumerate() {
        history::save(&db, &dictation(id, at as i64, text), &[]).unwrap();
        assert_eq!(found(&db, query), [id], "{query}");
    }
}

#[test]
fn a_short_search_finds_a_row_written_with_the_other_kind_of_letters() {
    for (text, query) in [
        ("ёлка", "е\u{308}л"),
        ("Йгорь", "и\u{306}г"),
        ("άβγ", "α\u{301}β"),
        ("がっこう", "か\u{3099}っ"),
        ("е\u{308}лка", "ёл"),
        ("α\u{301}βγ", "άβ"),
        ("か\u{3099}っこう", "がっ"),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let db = open(tmp.path());
        history::save(&db, &dictation("r", 1, text), &[]).unwrap();
        assert_eq!(found(&db, query), ["r"], "{query}");
    }
}

#[test]
fn a_query_with_quotes_and_wildcards_is_plain_text() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    history::save(&db, &dictation("q", 1, "she said \"stop\" now"), &[]).unwrap();
    history::save(&db, &dictation("p", 2, "100% sure"), &[]).unwrap();
    history::save(&db, &dictation("u", 3, "an under_score"), &[]).unwrap();

    assert_eq!(found(&db, "\"stop\""), ["q"]);
    assert_eq!(found(&db, "%"), ["p"]);
    assert_eq!(found(&db, "_"), ["u"]);
    assert!(found(&db, "NEAR(").is_empty());
}

#[test]
fn search_pages_follow_the_same_cursor() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    for n in 0..8 {
        history::save(&db, &dictation(&format!("M{n}"), n, "lighthouse"), &[]).unwrap();
    }
    history::save(&db, &dictation("X", 100, "other"), &[]).unwrap();

    let first = history::page(&db, "lighthouse", None, 5).unwrap();
    let second = history::page(&db, "lighthouse", first.next.as_ref(), 5).unwrap();
    assert_eq!(first.rows.len(), 5);
    assert_eq!(first.rows[0].id, "M7");
    assert_eq!(second.rows.len(), 3);
    assert_eq!(second.rows[2].id, "M0");
    assert!(second.next.is_none());
}

#[test]
fn deleting_a_row_removes_it_from_search_and_a_restore_brings_back_row_and_segments() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    let segments = [Segment {
        idx: 0,
        start_ms: 0,
        end_ms: 500,
        text: "lighthouse".to_owned(),
    }];
    let row = dictation("D1", 1, "the lighthouse keeper");
    history::save(&db, &row, &segments).unwrap();

    let removed = history::delete(&db, "D1").unwrap().unwrap();
    assert!(found(&db, "lighthouse").is_empty());
    assert_eq!(history::count(&db).unwrap(), 0);
    assert!(history::segments(&db, "D1").unwrap().is_empty());
    assert_eq!(history::delete(&db, "D1").unwrap(), None);

    history::restore(&db, &removed).unwrap();
    assert_eq!(history::get(&db, "D1").unwrap(), Some(row));
    assert_eq!(history::segments(&db, "D1").unwrap(), segments);
    assert_eq!(found(&db, "lighthouse"), ["D1"]);
}

#[test]
fn a_reprocessed_row_keeps_its_id_and_search_follows_the_new_text() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    let mut failed = dictation("F1", 1, "ignored");
    failed.status = "failed".to_owned();
    failed.error_code = Some("ENGINE_CRASHED".to_owned());
    failed.raw_text = None;
    failed.rule_text = None;
    failed.final_text = None;
    failed.model_id = Some("tiny.en".to_owned());
    failed.stages = Some("speech=900".to_owned());
    history::save(&db, &failed, &[]).unwrap();
    history::save(
        &db,
        &dictation("K1", 2, "an old sentence about oranges"),
        &[],
    )
    .unwrap();

    history::reprocess(
        &db,
        "F1",
        &Reprocessed {
            model_id: Some("base.en".to_owned()),
            language_detected: Some("en".to_owned()),
            prompt: Some("Zyxtrel".to_owned()),
            raw_text: "the lighthouse".to_owned(),
            rule_text: "The lighthouse.".to_owned(),
            final_text: "The lighthouse.".to_owned(),
            process_ms: Some(270),
            transcribe_ms: Some(180),
            cleanup_ms: Some(65),
            network_ms: Some(25),
            segments: vec![Segment {
                idx: 0,
                start_ms: 0,
                end_ms: 700,
                text: "The lighthouse.".to_owned(),
            }],
            ..Default::default()
        },
    )
    .unwrap();
    history::reprocess(
        &db,
        "K1",
        &Reprocessed {
            model_id: Some("base.en".to_owned()),
            language_detected: None,
            prompt: None,
            raw_text: "a new sentence about pears".to_owned(),
            rule_text: "A new sentence about pears.".to_owned(),
            final_text: "A new sentence about pears.".to_owned(),
            segments: Vec::new(),
            ..Default::default()
        },
    )
    .unwrap();

    let recovered = history::get(&db, "F1").unwrap().unwrap();
    assert_eq!(
        (
            recovered.process_ms,
            recovered.transcribe_ms,
            recovered.cleanup_ms,
            recovered.network_ms
        ),
        (Some(270), Some(180), Some(65), Some(25))
    );
    assert_eq!(
        recovered.stages, None,
        "the steps of the first run are gone"
    );
    let totals = history::daily_totals(&db).unwrap();
    assert_eq!(
        (totals[0].dictations, totals[0].words, totals[0].speech_ms),
        (2, 7, 4000)
    );
    assert_eq!(recovered.status, "completed");
    assert_eq!(recovered.error_code, None);
    assert_eq!(recovered.model_id.as_deref(), Some("base.en"));
    assert_eq!(recovered.prompt.as_deref(), Some("Zyxtrel"));
    assert_eq!(recovered.final_text.as_deref(), Some("The lighthouse."));
    assert_eq!(history::count(&db).unwrap(), 2);
    assert_eq!(history::segments(&db, "F1").unwrap().len(), 1);
    assert_eq!(found(&db, "lighthouse"), ["F1"]);
    assert_eq!(found(&db, "pears"), ["K1"]);
    assert!(found(&db, "oranges").is_empty(), "the old text is gone");
}

#[test]
fn clearing_returns_every_audio_path_and_empties_the_tables() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    history::save(&db, &dictation("C1", 1, "one"), &[]).unwrap();
    let mut no_audio = dictation("C2", 2, "two");
    no_audio.audio_path = None;
    history::save(&db, &no_audio, &[]).unwrap();

    let paths = history::clear(&db).unwrap();

    assert_eq!(paths, ["audio/C1.wav"]);
    assert_eq!(history::count(&db).unwrap(), 0);
    assert!(found(&db, "one").is_empty());
}

#[test]
#[cfg(unix)]
fn a_read_only_history_file_refuses_a_write_with_an_error() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    let file = tmp.path().join("history").join("history.db");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o444)).unwrap();

    let result = history::save(&db, &dictation("W1", 1, "lost?"), &[]);

    assert!(result.is_err());
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(history::count(&db).unwrap(), 0);
}

#[test]
fn new_ids_are_26_characters_and_sort_by_time() {
    let first = history::new_id(1_700_000_000_000);
    let later = history::new_id(1_700_000_000_001);
    assert_eq!(first.len(), 26);
    assert!(first < later);
    assert_ne!(history::new_id(5), history::new_id(5));
}

/// The 10,000-row search benchmark (VAL-HIST-007). Prints the slowest query.
#[test]
fn search_on_ten_thousand_rows_returns_its_first_page_in_under_200_ms() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    seed(&db, 10_000);

    let queries = [
        "lig",
        "light",
        "lighthouse",
        "keeper of",
        "the quick",
        "brown fox",
        "fox jumps",
        "meeting",
        "noon",
        "café",
        "CAFE",
        "dictation",
        "number 77",
        "sentence",
        "tide",
        "weather",
        "ok",
        "zq",
        "zzqqxx no match",
        "harbor",
    ];
    assert_eq!(queries.len(), 20);
    let mut slowest = std::time::Duration::ZERO;
    for query in queries {
        let started = Instant::now();
        let page = history::page(&db, query, None, 50).unwrap();
        let took = started.elapsed();
        slowest = slowest.max(took);
        println!("search {query:?}: {} rows in {took:?}", page.rows.len());
    }
    println!("slowest of 20 queries: {slowest:?} on 10,000 rows");
    assert!(slowest.as_millis() < 200, "slowest {slowest:?}");

    let started = Instant::now();
    let first = history::page(&db, "", None, 50).unwrap();
    assert_eq!(first.rows.len(), 50);
    assert!(started.elapsed().as_millis() < 200);
}

/// Distinct created_at values, and text that gives each query some hits.
fn seed(db: &Database, rows: i64) {
    const WORDS: [&str; 12] = [
        "lighthouse keeper of the harbor",
        "the quick brown fox jumps",
        "Café meeting at noon",
        "weather turns before the tide",
        "ok then",
        "dictation sentence number",
        "a long sentence about the sea",
        "numbers one two three",
        "hold the key and speak",
        "the report is ready",
        "zebra crossing ahead",
        "light rain in the evening",
    ];
    let connection = db.connection();
    connection.execute_batch("BEGIN").unwrap();
    for n in 0..rows {
        let text = format!("{} number {n}", WORDS[(n % 12) as usize]);
        history::save(db, &dictation(&format!("B{n:06}"), 1_000 + n, &text), &[]).unwrap();
    }
    connection.execute_batch("COMMIT").unwrap();
}

fn ai_cleaned(id: &str) -> Row {
    let mut row = dictation(id, 5, "ignored");
    row.raw_text = Some("um the quick fox".to_owned());
    row.rule_text = Some("The quick fox.".to_owned());
    row.llm_text = Some("A fast fox.".to_owned());
    row.llm_outcome = Some("used".to_owned());
    row.final_text = Some("A fast fox.".to_owned());
    row
}

#[test]
fn undoing_the_cleanup_makes_the_rule_text_final_and_search_follows() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    history::save(&db, &ai_cleaned("U1"), &[]).unwrap();
    assert_eq!(found(&db, "fast"), ["U1"]);

    let text = history::undo_cleanup(&db, "U1").unwrap();

    assert_eq!(text.as_deref(), Some("The quick fox."));
    let row = history::get(&db, "U1").unwrap().unwrap();
    assert_eq!(row.final_text.as_deref(), Some("The quick fox."));
    assert_eq!(row.rule_text.as_deref(), Some("The quick fox."));
    assert_eq!(
        row.llm_text.as_deref(),
        Some("A fast fox."),
        "the AI text stays on the row"
    );
    assert_eq!(row.llm_outcome.as_deref(), Some("undone"));
    assert_eq!(found(&db, "quick"), ["U1"]);
    assert!(
        found(&db, "fast").is_empty(),
        "search follows the final text"
    );
}

#[test]
fn only_a_row_whose_ai_text_was_used_can_be_undone() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    let mut timed_out = ai_cleaned("T1");
    timed_out.llm_outcome = Some("timeout".to_owned());
    timed_out.llm_text = None;
    history::save(&db, &timed_out, &[]).unwrap();
    history::save(&db, &ai_cleaned("U2"), &[]).unwrap();

    assert_eq!(history::undo_cleanup(&db, "T1").unwrap(), None);
    assert_eq!(history::undo_cleanup(&db, "missing").unwrap(), None);
    assert!(history::undo_cleanup(&db, "U2").unwrap().is_some());
    assert_eq!(
        history::undo_cleanup(&db, "U2").unwrap(),
        None,
        "a second undo changes nothing"
    );
    let row = history::get(&db, "T1").unwrap().unwrap();
    assert_eq!(row.llm_outcome.as_deref(), Some("timeout"));
    assert_eq!(row.final_text.as_deref(), Some("A fast fox."));
}

#[test]
fn daily_totals_fill_from_old_rows_count_new_ones_and_survive_clear_all() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("history").join("history.db");
    let noon = 1_767_268_800_000; // 2026-01-01 12:00 UTC
    let old = Database::open_with_migrations(&path, &hushpen_store::db::MIGRATIONS[..2]).unwrap();
    old.connection()
        .execute(
            "INSERT INTO transcript (id, created_at, kind, status, duration_ms, final_text) \
             VALUES ('O1', ?1, 'dictation', 'completed', 3000, 'one two three'), \
             ('O2', ?1, 'import', 'completed', 9000, 'not a dictation')",
            [noon],
        )
        .unwrap();
    drop(old);

    let db = Database::open(&path).unwrap();
    let days = history::daily_totals(&db).unwrap();
    assert_eq!(
        days.len(),
        1,
        "the upgrade fills the day of the old dictation"
    );
    assert_eq!(
        (days[0].words, days[0].dictations, days[0].speech_ms),
        (3, 1, 3000)
    );

    history::save(&db, &dictation("N1", noon + 1, "four five"), &[]).unwrap();
    let stored = history::delete(&db, "N1").unwrap().unwrap();
    history::restore(&db, &stored).unwrap();
    history::clear(&db).unwrap();
    assert_eq!(history::count(&db).unwrap(), 0);
    let days = history::daily_totals(&db).unwrap();
    assert_eq!(
        (days[0].words, days[0].dictations, days[0].speech_ms),
        (5, 2, 5000),
        "a new dictation adds once, an undo adds nothing, Clear all keeps the totals"
    );
    assert!(history::today(&db).unwrap() > days[0].day);
}

#[test]
fn a_read_keeps_its_place_with_its_row() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    for (id, kind, at) in [("R", "read", 1), ("D", "dictation", 2), ("S", "read", 3)] {
        let row = Row {
            id: id.to_owned(),
            created_at: at,
            kind: kind.to_owned(),
            status: "completed".to_owned(),
            final_text: Some("Some words.".to_owned()),
            ..Row::default()
        };
        history::save(&db, &row, &[]).unwrap();
    }
    let place = history::ReadPlace {
        at_ms: 1_500,
        total_ms: 4_000,
        name: Some("rivers.md".to_owned()),
        parts: vec![(0, 4, 2_000), (5, 11, 4_000)],
        ..history::ReadPlace::default()
    };
    history::keep_read_place(&db, "R", &place).unwrap();
    history::keep_read_place(&db, "gone", &place).unwrap();
    let reads = history::reads(&db, 5).unwrap();
    let ids: Vec<&str> = reads.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, ["S", "R"], "only reads, newest first");
    assert_eq!(reads[1].facts.as_ref().unwrap().read, Some(place));
    assert_eq!(history::reads(&db, 1).unwrap().len(), 1);
}
