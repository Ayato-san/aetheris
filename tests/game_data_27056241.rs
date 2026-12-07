//! Independent synthetic rows for the two layouts changed in the real client.
//! The unexplained shop byte and input context columns acquire no guessed names.
use aetheris::game_data::{
    ClientIdentity,
    schema_set::{Data, Entry, InputStage, SchemaSet},
    usmap::Mapping,
};

fn inputs() -> (SchemaSet, Mapping, ClientIdentity) {
    let set = SchemaSet::parse(include_bytes!(
        "../resources/game-data/steam-27056241-global.schemas.json"
    ))
    .unwrap();
    let mapping = Mapping::parse(include_bytes!(
        "../resources/game-data/steam-27056241.usmap"
    ))
    .unwrap();
    (
        set,
        mapping,
        ClientIdentity {
            version: "27056241".into(),
            region: "global".into(),
        },
    )
}
fn string(bytes: &mut Vec<u8>, value: &str) {
    bytes.extend((value.len() as i32 + 1).to_le_bytes());
    bytes.extend(value.as_bytes());
    bytes.push(0);
}
fn header(set: &SchemaSet, path: &str) -> Vec<u8> {
    let Entry::Table { column_hashes, .. } = &set.entries[path] else {
        panic!("expected table")
    };
    let mut bytes = 13i32.to_le_bytes().to_vec();
    string(&mut bytes, &column_hashes.join(","));
    bytes.extend(1i32.to_le_bytes());
    bytes
}

#[test]
fn input_context_states_are_strings_and_cannot_be_read_as_old_booleans() {
    let (set, mapping, client) = inputs();
    let path = "AION2/Content/Data/Table/InputEvent.dat";
    let mut bytes = header(&set, path);
    for text in [
        "Synthetic",
        "EAionInputEvent::Synthetic",
        "EAionInputTriggerType::Press",
        "Key",
        "None",
        "EContentsFeatureType::None",
    ] {
        string(&mut bytes, text);
    }
    for i in 0..9 {
        string(
            &mut bytes,
            if i % 2 == 0 {
                "EAionInputContextState::Allow"
            } else {
                "EAionInputContextState::Deny"
            },
        );
    }
    let Data::Table(rows) = set
        .decode(&mapping, path, InputStage::Decrypted, &bytes, Some(&client))
        .unwrap()
    else {
        panic!("expected rows")
    };
    assert_eq!(
        rows[0]["Uninterpreted_3497950111"],
        "EAionInputContextState::Allow"
    );
    assert_eq!(
        rows[0]["Uninterpreted_2736982090"],
        "EAionInputContextState::Deny"
    );
    assert!(rows[0].get("bContextMove").is_none());
    let old = Mapping::parse(include_bytes!(
        "../resources/game-data/steam-26581260.usmap"
    ))
    .unwrap();
    assert!(old.probe_table("InputEventTableItem", &bytes).is_err());
    assert!(
        set.decode(
            &mapping,
            path,
            InputStage::Decrypted,
            &bytes,
            Some(&ClientIdentity {
                version: "26581260".into(),
                ..client
            })
        )
        .is_err()
    );
    bytes.push(0);
    assert!(
        set.decode(&mapping, path, InputStage::Decrypted, &bytes, None)
            .is_err()
    );
}

#[test]
fn shop_extension_preserves_unknown_nonzero_bytes_and_existing_item_fields() {
    let (set, mapping, client) = inputs();
    let path = "AION2/Content/Data/Table/BMShopGoods.dat";
    let mut bytes = header(&set, path);
    // The established 35-field layout, independently encoded in source order.
    for slot in 0..35 {
        match slot {
            0 | 5 | 10 | 12 | 13 | 14 | 17 | 27 | 29 | 30 | 31 => bytes.extend(42i32.to_le_bytes()),
            4 => string(&mut bytes, "ERace::Light"),
            11 => string(&mut bytes, "ECurrencyCategory::None"),
            26 => string(&mut bytes, "EPurchaseLimitTargetType::None"),
            28 => string(&mut bytes, "EPurchaseLimitDurationType::None"),
            32 => string(&mut bytes, "EGoodsSaleTarget::None"),
            8 | 16 | 21 | 22 | 23 => bytes.push(0),
            19 | 20 | 24 | 25 => bytes.extend(0i64.to_le_bytes()),
            34 => bytes.extend(0i32.to_le_bytes()),
            _ => string(&mut bytes, "Synthetic"),
        }
    }
    bytes.push(255); // No assumption that the new byte is a boolean.
    let Data::Table(rows) = set
        .decode(&mapping, path, InputStage::Decrypted, &bytes, Some(&client))
        .unwrap()
    else {
        panic!("expected rows")
    };
    assert_eq!(rows[0]["ItemName"], "Synthetic");
    assert_eq!(rows[0]["ItemCount"], 42);
    assert_eq!(rows[0]["Uninterpreted_1367335137"], 255);
    bytes.pop();
    assert!(
        set.decode(&mapping, path, InputStage::Decrypted, &bytes, Some(&client))
            .is_err()
    );
}
