//! Independent small catalogue for explorer and UI integration tests.
use rusqlite::Connection;

pub fn database() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    for schema in [
        include_str!("../../src/game_data/items.sql"),
        include_str!("../../src/game_data/skills.sql"),
        include_str!("../../src/game_data/catalogue.sql"),
        include_str!("../../src/game_data/catalogue_projection.sql"),
        include_str!("../../src/game_data/crafting_quests.sql"),
        include_str!("../../src/game_data/achievements.sql"),
        include_str!("../../src/game_data/companions.sql"),
        include_str!("../../src/game_data/daevanion.sql"),
        include_str!("../../src/game_data/world.sql"),
    ] {
        db.execute_batch(schema).unwrap();
    }
    db.execute_batch("INSERT INTO client_version VALUES(1,'100'),(2,'200');
        INSERT INTO catalogue_manifest VALUES(1,2,'fr-FR','steam','mapping','reader','revision','global','verified');
        INSERT INTO item_families VALUES(1,'Equip'); INSERT INTO item_categories VALUES(1,1,'Sword');
        INSERT INTO rarities VALUES(1,'Unique','EItemGrade::Unique'); INSERT INTO sell_currencies VALUES(1,'Gold','Gold');
        INSERT INTO items(id,client_version_id,category_id,rarity_id,sell_currency_id,name_en,name_localized,item_level,sell_price) VALUES(1,2,1,1,1,'Sword','Épée',50,0),(2,2,1,1,1,'Old sword','Ancienne épée',10,0);
        INSERT INTO skills(id,client_version_id,name_en,name_localized,max_level) VALUES(1,2,'Sword skill','Compétence d’épée',1);
        INSERT INTO catalogue_sources VALUES('CraftRecipe',2,'mapping','payload','Recipe',1,'decoded',1,X'00'),('ConversionRecipe',2,'mapping','payload','Recipe',1,'decoded',1,X'00'),('Quest',2,'mapping','payload','Quest',1,'decoded',0,X'00');
        INSERT INTO recipes(source_name,id,source_key,client_version_id,name_en,name_localized) VALUES('CraftRecipe',1,'craft',2,'Sword recipe','Recette d’épée'),('ConversionRecipe',1,'convert',2,'Conversion','Conversion');
        INSERT INTO recipe_components(source_name,recipe_id,position,item_reference,item_id,quantity) VALUES('CraftRecipe',1,0,'sword',1,3),('ConversionRecipe',1,0,'missing',NULL,2);
        INSERT INTO catalogue_entries VALUES('items',1,'a','a','fr-FR','profile',1,2,1,'modified',2,1,'comparable',2),('items',2,'b','b','fr-FR','profile',0,2,1,'deleted',2,1,'comparable',1);
        INSERT INTO catalogue_comparisons VALUES('items','profile',2,1,'comparable',0);
        INSERT INTO catalogue_coverage VALUES('items','partial','some fields not interpreted');
    ").unwrap();
    let rows =
        serde_json::json!([{"ID":{"Value":1},"$variant":{}},{"ID":{"Value":2},"$variant":{}}]);
    let payload = lz4_flex::compress_prepend_size(&serde_json::to_vec(&rows).unwrap());
    db.execute("INSERT INTO catalogue_sources VALUES('Item',2,'mapping','payload','Item',1,'decoded',2,?1)",[payload]).unwrap();
    db
}
