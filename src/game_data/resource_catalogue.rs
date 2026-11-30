//! Verification of both the reviewed import format and the product SQLite.
use super::*;
use rusqlite::{Connection, OpenFlags};

pub(super) fn client(path: &Path) -> Result<ClientIdentity> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF;")?;
    if db.query_row("PRAGMA application_id", [], |r| r.get::<_, i64>(0))? == 0x41454954 {
        Ok(db.query_row("SELECT v.steam_build,m.region FROM catalogue_manifest m JOIN client_version v ON v.id=m.build_id WHERE m.id=1 AND m.region_state='verified'", [], |r| Ok(ClientIdentity {version:r.get(0)?,region:r.get(1)?}))?)
    } else {
        Catalog::open(path)?
            .build
            .inventory
            .client
            .ok_or_else(|| invalid("catalogue has no client identity").into())
    }
}

pub(super) fn verify(path: &Path, manifest: &Manifest) -> Result<()> {
    for suffix in ["-wal", "-journal"] {
        let mut sidecar = path.as_os_str().to_os_string();
        sidecar.push(suffix);
        if fs::metadata(Path::new(&sidecar)).is_ok_and(|m| m.len() > 0) {
            return Err(invalid("resource catalogue must be a standalone SQLite snapshot").into());
        }
    }
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF;")?;
    let app: i64 = db.query_row("PRAGMA application_id", [], |r| r.get(0))?;
    if app != 0x41454954 {
        let catalogue = Catalog::open(path)?;
        if !catalogue
            .build
            .inventory
            .client
            .as_ref()
            .is_some_and(|c| manifest.compatible_clients.contains(c))
        {
            return Err(
                invalid("catalogue compatibility is not covered by signed manifest").into(),
            );
        }
        return Ok(());
    }
    if db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))? != 18 {
        return Err(invalid("unsupported product catalogue format").into());
    }
    // Validate the product schema against its compiled definitions, without any
    // migration or mutation of the distributed catalogue.
    let expected = Connection::open_in_memory()?;
    for schema in [
        include_str!("items.sql"),
        include_str!("skills.sql"),
        include_str!("catalogue.sql"),
        include_str!("catalogue_projection.sql"),
        include_str!("crafting_quests.sql"),
        include_str!("achievements.sql"),
        include_str!("companions.sql"),
        include_str!("daevanion.sql"),
        include_str!("world.sql"),
    ] {
        expected.execute_batch(schema)?;
    }
    let tables: Vec<String> = expected
        .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for table in tables {
        let kind: String = db.query_row(
            "SELECT type FROM sqlite_master WHERE name=?1",
            [&table],
            |r| r.get(0),
        )?;
        if kind != "table" {
            return Err(invalid("product catalogue requires concrete core tables").into());
        }
        let columns = |db: &Connection| -> Result<Vec<(String, String, i64, i64)>> {
            Ok(db
                .prepare("SELECT name,type,\"notnull\",pk FROM pragma_table_info(?1) ORDER BY cid")?
                .query_map([&table], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                })?
                .collect::<rusqlite::Result<_>>()?)
        };
        if columns(&db)? != columns(&expected)? {
            return Err(
                invalid("product catalogue schema differs from supported definitions").into(),
            );
        }
    }
    let (version,region,state,mapping): (String,Option<String>,String,String) = db.query_row(
        "SELECT v.steam_build,m.region,m.region_state,m.mapping_sha256 FROM catalogue_manifest m JOIN client_version v ON v.id=m.build_id WHERE m.id=1", [],
        |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
    let client = ClientIdentity {
        version,
        region: region.unwrap_or_default(),
    };
    if state != "verified" || !manifest.compatible_clients.contains(&client) || !hash_key(&mapping)
    {
        return Err(invalid("product catalogue client is unknown or incompatible").into());
    }
    let (state, diagnostic): (String, String) = db.query_row(
        "SELECT state,diagnostic FROM catalogue_coverage WHERE subject='pipeline.schema_set'",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let proof: serde_json::Value = serde_json::from_str(&diagnostic)?;
    if state != "verified"
        || serde_json::from_value::<ClientIdentity>(proof["client"].clone())? != client
        || proof["mapping_sha256"].as_str() != Some(&mapping)
    {
        return Err(
            invalid("product catalogue has no matching validated pipeline evidence").into(),
        );
    }
    // A supplied schema in the same bundle must be the exact normalizer input.
    if manifest.files.iter().any(|f| f.kind == Kind::SchemaSet)
        && !manifest.files.iter().any(|f| {
            f.kind == Kind::SchemaSet && proof["schema_set_sha256"].as_str() == Some(&f.sha256)
        })
    {
        return Err(
            invalid("product catalogue schema evidence differs from bundled schema").into(),
        );
    }
    let integrity: String = db.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    if integrity != "ok"
        || db
            .prepare("PRAGMA foreign_key_check")?
            .query([])?
            .next()?
            .is_some()
    {
        return Err(invalid("product catalogue integrity or references failed").into());
    }
    Ok(())
}
