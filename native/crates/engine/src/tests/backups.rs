use std::fs;
use std::path::{Path, PathBuf};

use chrono::{Local, TimeDelta};
use ib_core::testing::{TestDb, settings};
use serde_json::{Value, json};

use super::saved_answers;
use crate::Engine;

/// A folder that disappears with the test.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("ib-backups-{}-{name}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn text(&self) -> &str {
        self.0.to_str().unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn engine(db: &TestDb, folder: &Folder) -> Engine {
    let values = [("DATABASE_URL", &*db.url()), ("BACKUP_FOLDER", folder.text())];
    Engine::open((*settings(&values)).clone()).unwrap()
}

fn run(engine: &Engine) -> Value {
    engine.call("backup.run", &json!({})).unwrap()
}

fn files(folder: &Path) -> Vec<String> {
    let files = fs::read_dir(folder).unwrap();
    let mut names: Vec<_> = files.map(|file| file.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

/// An old copy with nothing in it, which is enough for the choice of what to keep.
fn add_copy(folder: &Path, db: &TestDb, days: i64, analyses: i64) -> String {
    let time = (Local::now() - TimeDelta::days(days)).format("%Y-%m-%d %H%M%S");
    let name = format!("{} {time} {analyses} analyses.dump", db.database.name());
    fs::write(folder.join(&name), "").unwrap();
    name
}

/// Every row of every table, as one number per table.
fn contents(db: &TestDb) -> Vec<(String, i64, String)> {
    let mut s = db.database.session().unwrap();
    let tables = s.query("SELECT tablename::text FROM pg_tables WHERE schemaname = 'public' ORDER BY 1", &[]);
    let tables = tables.unwrap().into_iter().map(|row| row.get::<_, String>(0));
    tables
        .map(|table| {
            let sql = format!(
                "SELECT count(*), coalesce(md5(string_agg(t::text, '|' ORDER BY t::text)), '') FROM {table} t"
            );
            let row = s.query_one(&sql, &[]).unwrap();
            (table, row.get(0), row.get(1))
        })
        .collect()
}

#[test]
fn a_backup_restores_every_row() {
    let (db, folder) = (TestDb::new(), Folder::new("restore"));
    saved_answers::load(&db);
    let status = run(&engine(&db, &folder));
    assert_eq!((&status["problem"], &status["main"]["copies"]), (&Value::Null, &json!(1)), "{status}");
    assert_eq!(status["main"]["last_analyses"], 14);

    let restored = TestDb::without_tables();
    let tools = Path::new("/opt/homebrew/opt/postgresql@16/bin/pg_restore");
    let output = restored
        .database
        .tool(tools)
        .args(["--exit-on-error", "--no-owner", "--dbname", restored.database.name()])
        .arg(folder.0.join(&files(&folder.0)[0]))
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let (before, after) = (contents(&db), contents(&restored));
    assert_eq!(before, after);
    assert!(before.iter().map(|table| table.1).sum::<i64>() > 1000);
    // IntelliBot accepts the restored database as its own.
    restored.database.prepare().unwrap();
}

#[test]
fn a_new_copy_waits_a_day_and_old_ones_go_only_when_they_hold_no_more() {
    let (db, folder) = (TestDb::new(), Folder::new("keep"));
    saved_answers::load(&db);
    let engine = engine(&db, &folder);
    let full = add_copy(&folder.0, &db, 40, 99);
    let old = add_copy(&folder.0, &db, 30, 10);
    let recent: Vec<_> = (2..15).map(|days| add_copy(&folder.0, &db, days, 12)).collect();
    fs::write(folder.0.join("notes.txt"), "not a copy").unwrap();

    assert_eq!(run(&engine)["main"]["last_analyses"], 14);
    let after = files(&folder.0);
    // 13 recent ones and the new one are kept, and the one with more analyses.
    assert_eq!(after.len(), 16, "{after:?}");
    assert!(after.contains(&full) && !after.contains(&old) && after.contains(&"notes.txt".to_string()));
    assert!(recent.iter().all(|name| after.contains(name)));

    run(&engine);
    assert_eq!(files(&folder.0), after);
}

#[test]
fn an_empty_database_never_replaces_a_backup() {
    let (db, folder) = (TestDb::new(), Folder::new("empty"));
    let engine = engine(&db, &folder);
    assert_eq!(run(&engine)["problem"], Value::Null);
    assert!(files(&folder.0).is_empty());

    let copy = add_copy(&folder.0, &db, 3, 58);
    let problem = run(&engine)["problem"].as_str().unwrap().to_string();
    assert!(
        problem.starts_with("The database is empty, but the last backup holds 58 analyses."),
        "{problem}"
    );
    assert_eq!(files(&folder.0), [copy]);
}

#[test]
fn the_second_folder_gets_the_newest_copy_when_it_is_there() {
    let (db, folder, disk) = (TestDb::new(), Folder::new("first"), Folder::new("second"));
    saved_answers::load(&db);
    let engine = engine(&db, &folder);
    let missing = disk.0.join("not connected");
    let choose = |path: &Path| engine.call("backup.second_folder", &json!({"folder": path})).unwrap();

    let status = choose(&missing);
    assert!(status["problem"].as_str().unwrap().starts_with("The second backup folder is not available"));
    assert_eq!((&status["main"]["copies"], &status["second"]["copies"]), (&json!(1), &json!(0)));
    assert!(!missing.exists());

    let status = choose(&disk.0);
    assert_eq!((&status["problem"], &status["second"]["copies"]), (&Value::Null, &json!(1)));
    let second = disk.0.join("IntelliBot Backups");
    assert_eq!(files(&second), files(&folder.0));
    assert_eq!(
        fs::read(second.join(&files(&second)[0])).unwrap(),
        fs::read(folder.0.join(&files(&folder.0)[0])).unwrap()
    );

    let status = engine.call("backup.second_folder", &json!({"folder": null})).unwrap();
    assert_eq!((&status["second"], &status["problem"]), (&Value::Null, &Value::Null));
}

#[test]
fn a_failed_copy_is_reported_and_leaves_no_backup() {
    let (db, folder) = (TestDb::new(), Folder::new("failed"));
    saved_answers::load(&db);
    // A file stands where the folder should be.
    fs::write(folder.0.join("taken"), "").unwrap();
    let taken = Folder(folder.0.join("taken"));
    let status = run(&engine(&db, &taken));
    assert!(status["problem"].as_str().unwrap().starts_with("The backup failed: "), "{status}");
    assert_eq!(status["main"]["copies"], 0);
}
