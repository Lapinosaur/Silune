use rusqlite::{params, Connection};

pub(crate) const SCHEMA:&str="
CREATE TABLE IF NOT EXISTS profile_pins(profile INTEGER NOT NULL,home TEXT NOT NULL,title TEXT NOT NULL,PRIMARY KEY(profile,home));
CREATE TRIGGER IF NOT EXISTS profile_pins_new_space AFTER INSERT ON spaces BEGIN
  INSERT INTO pins(space,home) SELECT NEW.id,home FROM profile_pins WHERE profile=NEW.profile;
  INSERT INTO pin_exchange(pin,attributes)
    SELECT p.id,json_object('title',s.title,'shared',json('true'),'listed',json('false'),'profileCopy',json('true'))
    FROM pins p JOIN profile_pins s ON s.home=p.home AND s.profile=NEW.profile WHERE p.space=NEW.id;
END;";

pub(crate) fn shared(db: &Connection, profile: i64, id: i64) -> rusqlite::Result<bool> {
    db.query_row("SELECT EXISTS(SELECT 1 FROM profile_pins s JOIN pins p ON p.home=s.home WHERE s.profile=? AND p.id=?)",params![profile,id],|r|r.get(0))
}

pub(crate) fn change(
    db: &mut Connection,
    profile: i64,
    id: i64,
    title: &str,
    enabled: bool,
) -> rusqlite::Result<()> {
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let home: String = tx.query_row(
        "SELECT p.home FROM pins p JOIN spaces s ON s.id=p.space WHERE p.id=? AND s.profile=?",
        params![id, profile],
        |r| r.get(0),
    )?;
    if enabled {
        tx.execute(
            "INSERT OR IGNORE INTO profile_pins VALUES(?,?,?)",
            params![profile, home, title],
        )?;
        let mut statement = tx.prepare("SELECT id FROM spaces WHERE profile=? ORDER BY id")?;
        let spaces: Vec<i64> = statement
            .query_map([profile], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        drop(statement);
        for space in spaces {
            use rusqlite::OptionalExtension;
            let existing: Option<i64> = tx
                .query_row(
                    "SELECT id FROM pins WHERE space=? AND home=? ORDER BY id=? DESC,id LIMIT 1",
                    params![space, home, id],
                    |r| r.get(0),
                )
                .optional()?;
            let pin = if let Some(existing) = existing {
                existing
            } else {
                tx.execute(
                    "INSERT INTO pins(space,home) VALUES(?,?)",
                    params![space, home],
                )?;
                tx.last_insert_rowid()
            };
            tx.execute("INSERT INTO pin_exchange(pin,attributes) VALUES(?1,json_object('title',?2,'shared',json('true'),'profileCopy',json(?3))) ON CONFLICT(pin) DO UPDATE SET attributes=json_set(attributes,'$.shared',json('true'))",params![pin,title,if existing.is_none(){"true"}else{"false"}])?;
        }
    } else {
        tx.execute(
            "DELETE FROM profile_pins WHERE profile=? AND home=?",
            params![profile, home],
        )?;
        tx.execute("DELETE FROM pins WHERE id IN (SELECT p.id FROM pins p JOIN spaces s ON s.id=p.space JOIN pin_exchange e ON e.pin=p.id WHERE s.profile=?1 AND p.home=?2 AND p.id<>?3 AND json_extract(e.attributes,'$.profileCopy')=1)",params![profile,home,id])?;
        tx.execute("UPDATE pin_exchange SET attributes=json_remove(attributes,'$.shared','$.profileCopy') WHERE pin IN (SELECT p.id FROM pins p JOIN spaces s ON s.id=p.space WHERE s.profile=? AND p.home=?)",params![profile,home])?;
        tx.execute(
            "DELETE FROM pin_exchange WHERE pin NOT IN (SELECT id FROM pins)",
            [],
        )?;
    }
    tx.commit()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library;
    #[test]
    fn shared_pins_cover_existing_and_new_spaces_without_crossing_profiles() {
        let mut db = library::open(true).unwrap();
        db.execute_batch("INSERT INTO profiles VALUES(2,'Second'); INSERT INTO spaces VALUES(2,1,'Work',NULL),(3,2,'Other',NULL); INSERT INTO pins VALUES(1,1,'https://example.test');").unwrap();
        change(&mut db, 1, 1, "Home", true).unwrap();
        db.execute("INSERT INTO spaces VALUES(4,1,'Research',NULL)", [])
            .unwrap();
        assert!(shared(&db, 1, 1).unwrap());
        assert_eq!(
            db.query_row(
                "SELECT group_concat(space,',') FROM (SELECT space FROM pins ORDER BY space)",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
            "1,2,4"
        );
        change(&mut db, 1, 1, "Home", false).unwrap();
        assert_eq!(
            db.query_row("SELECT count(*) FROM pins", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );
    }
}
