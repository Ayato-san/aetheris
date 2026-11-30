# Normalisation du catalogue lié au client — #43

Le parcours `build-catalogue` relie le contrat versionné de #42 aux projections
SQLite existantes. Objets, compétences, effets et autres familles sont construits
par le même moteur que les exports des mainteneurs, sans lire des JSON de serveur
communautaire ni des chemins propres à leur poste.

Le format SQLite reste **18** : les tables métier, de sources, de provenance et de
couverture existantes suffisent. Aucun schéma n'est modifié sur place et aucun
code de migration n'est ajouté. Le fichier est reconstruit en staging, contrôlé,
puis remplacé atomiquement ; l'ancien catalogue reste intact en cas d'erreur ou
d'annulation. La sélection du catalogue actif de #44 et le worker GPUI de #46
restent des étapes distinctes.

## Entrées explicites

```sh
aetheris-game-data build-catalogue /travail/request.json /sortie/data.sqlite
```

Sans argument de sortie, le fichier reste `%LOCALAPPDATA%\Aetheris\data.sqlite`.
Les chemins disque relatifs du JSON sont résolus par rapport au fichier de
requête, indépendamment du répertoire courant :

```json
{
  "client": { "version": "26581260", "region": "global" },
  "schema_set": "schemas/steam-26581260-global.schemas.json",
  "mapping": "mapping.usmap",
  "prepared": "prepared",
  "steam_manifest": "appmanifest_3393110.acf",
  "english": "AION2/Content/Data/Table/L10N/en-US/L10NString.dat",
  "localized": "AION2/Content/Data/Table/L10N/fr-FR/L10NString.dat",
  "locale": "fr-FR",
  "images": "images"
}
```

`prepared` est la racine du rapport `decryption.json` produit par #41, avec la
révision de lecteur actuelle. Les chemins anglais/localisé sont les chemins
virtuels exacts du contrat, pas des JSON non rattachés au client. `images` peut
être `null` ; l'absence d'extraction d'images donne « non recherché », sans
inventer d'icône ni supprimer les références originales.

Avant normalisation, le moteur vérifie :

- le client exact déclaré compatible, l'AppID AION 2 et le build du manifeste ;
- le mapping, les layouts, la révision du lecteur, la protection et le contexte
  AppVersion déclarés dans le contrat ;
- les états de préparation, familles, tailles et empreintes des payloads ;
- les locales et namespaces des traductions ;
- un unique ancrage `Item` déclaré, dont découle le dossier des tables ;
- l'absence de sortie à l'intérieur des entrées préparées.

Les tables sont décodées directement par `SchemaSet::decode`, sans remplacer
ses contrôles par un simple `probe-table`. Les ressources de cartes conservent
leur lecteur de #81 : leurs empreintes, tailles et familles sont aussi recoupées
avec le rapport de préparation. Leurs contrôles distincts ne deviennent pas
implicitement une déclaration de compatibilité des schémas de tables.

Les empreintes des fichiers effectivement lus — dont le rapport de préparation,
le contrat, les localisations, le mapping, le manifeste, les tables et les images —
sont revérifiées avant publication. Une source auxiliaire ne peut être reprise
d'une ancienne base que si son client, son mapping et sa compatibilité étaient
déjà établis ; la règle existante refuse de la mélanger avec des sources connues
qui ont changé. Une entrée déclarée dans la préparation mais dont le fichier a
disparu est un échec, pas une absence confirmée.

`export-catalogue` conserve le parcours exploratoire des mainteneurs. Il indique
explicitement qu'aucun contrat client n'a été sélectionné et n'attribue pas une
compatibilité à ses nouveaux probes.

## Provenance et couverture SQLite

`catalogue_manifest` enregistre maintenant la distribution vérifiée dans ce
parcours. `catalogue_sources.compatibility_verified` distingue les tables lues
avec le contrat des autres sources, sans perdre leurs valeurs ou leurs champs
inconnus. Les états de couverture existants restent séparés : vérifié, non
interprété, absent après recherche, non recherché, échec et partiel.

Les compléments suivants réutilisent `catalogue_coverage` :

| Sujet | Contenu |
| --- | --- |
| `pipeline.schema_set` | Client, contrat et empreinte, mapping, révision du décodeur, protection, contexte et chemins virtuels de localisation ; erreurs de préparation conservées. |
| `pipeline.source_contracts` | Nombre de sources et de tables dont la compatibilité a été contrôlée ; les cartes et images restent distinctes. |
| `pipeline.skill_relations` | Contrôles de références du profil de compétences, nombres résolus/non résolus, exemples bornés et statut candidat des paramètres inférés. |
| `pipeline.relation_metrics` | Liens PNJ → compétences et candidats effets → altérations, avec résolution séparée de l'interprétation. |
| `family.<famille>.metrics` | Comptes projetés, liens de provenance, références non résolues et états des traductions de la famille. |
| `stats.retained_labels` | Éventuels anciens libellés employés en repli, avec origine non établie explicitement signalée. |

Les métriques complètent les contrôles métier détaillés des projections
#77–83. Elles ne certifient ni les unités inconnues ni l'interprétation de tous
les paramètres. Les relations non résolues restent dans les sources ou les tables
de références ; elles ne créent pas de fausses définitions pour satisfaire une
clé étrangère.

La métrique `family.recipes.metrics` cumule explicitement les deux familles
de provenance `craft_recipes` et `conversion_recipes` ; leurs identifiants restent
distincts dans les tables métier et dans les références.

```sql
SELECT region, region_state, reader_revision FROM catalogue_manifest;
SELECT name, compatibility_verified, state, row_count FROM catalogue_sources;
SELECT subject, state, diagnostic FROM catalogue_coverage
WHERE subject LIKE 'pipeline.%' OR subject LIKE 'family.%.metrics';
SELECT family, field, localized_state, count(*) FROM catalogue_texts
GROUP BY family, field, localized_state;
```

## Champs et textes

Les liens `catalogue_entity_sources` couvrent désormais aussi les sources
principales des objets, compétences, états et effets, ainsi que les lignes
`SkillString`/`SkillAbnormalString` correspondantes. Les autres familles utilisent
déjà ce référentiel partagé, avec leurs références et conditions typées.

`target_export::evidence::field(db, famille, id, champ)` fournit les entrées source
des champs principaux des objets et compétences : build de cette source,
empreinte du payload, table, ligne, chemin JSON et valeur originale. Le type,
par exemple, peut avoir plusieurs entrées (`SkillType` et `bIsStigmaSkill`) ;
leurs valeurs ne sont pas fondues dans une justification supposée.
`source_field(db, table, ligne, pointeur)` donne la même provenance pour tout
champ conservé, y compris les paramètres encore non interprétés.

Ces API distinguent champ non mappé, source indisponible, champ non présent et
valeur présente. Une valeur présente `null` reste `null` ; zéro reste zéro.
Leur origine est `client` parce qu'elles lisent des lignes extraites ; leur
interprétation reste séparée. Elles n'attribuent aucune origine client à un
champ qui n'a pas été extrait. Les autres familles gardent leur provenance de
ligne, leurs chemins de références/conditions/textes et leurs sources complètes ;
les bindings de champs projetés pourront être étendus sans inventer de relation.

Pour un texte, la provenance pointe vers sa clé source ; la localisation est
identifiée par `pipeline.schema_set`, et `catalogue_texts` conserve les états
`available`, `fallback_en`, `missing` et `no_reference`. Noms et descriptions
EN/localisés restent stockés séparément ; le repli anglais ne remplace pas un
original manquant. Les descriptions et leurs marqueurs `{...}` restent intactes.

Les libellés actuels de statistiques extraits du client ont priorité. Les anciens
libellés ne remplissent que les valeurs manquantes, et leur traduction n'est
reprise que pour la même locale. Leur provenance d'origine peut être inconnue :
ce repli est signalé comme partiel, jamais présenté comme une nouvelle extraction.

## Références étudiées et limites

Les builders KiskEmu ont été relus localement au commit
`8fa7095fe2566fd847fcdb81d745616135cd0a63` :

- `tools/game_catalog.py` produit `catalog.sqlite`, `entries.jsonl`, des hashes de
  sources et des états de textes/liens. Il ne couvre que les objets et compétences.
  Ses chemins `research/local/...` ne sont pas repris dans le pipeline Aetheris.
- `world_npcs.py` distingue les données `NpcData`/`MapData` des PV/dégâts de
  calibration, des animations sociales observées et des liens de patrouille
  proposés par proximité. Ces estimations et surcharges ne sont pas importées.
- `world_objects.py` confirme les pistes `EnvObjData.UsageValue → GatherSource`
  et `MaterialGroup → GatherSourceMaterial`, avec liens de quêtes et volumes.
  Les valeurs de remplacement et placements de repli distribués par le serveur
  ne remplacent pas les ressources brutes Aetheris.
- `craft_data.py` et `map_events.py` servent à confronter les jointures de
  composants/résultats et événements/cartes. Leurs règles de serveur et leurs
  propres choix de donjons actifs ne deviennent pas des règles extraites du client.

Les identifiants de variantes, coordonnées et unités source sont conservés.
Une position de spawner décrit un emplacement catalogue, pas une présence
actuelle. Un nom d'arme ne définit pas la classe d'une compétence ; un contenu
interne n'est pas automatiquement disponible en jeu. Les formules serveur,
la transformation monde → image et les correspondances réseau restent hors
de cette preuve.

## Vérification

Les tests synthétiques du raccordement couvrent client/mapping/manifestes,
sélection de locale, export absent, intégrité des payloads, chemins de requête,
sortie dans les sources, annulation et reprise de sources compatibles. Ceux de
provenance vérifient zéro, null, origine inconnue d'un repli, source plus ancienne,
champ absent et descriptions originales. Les tests existants des projections
continuent de couvrir objets, compétences, recettes, quêtes et monde.

Les preuves du passage réel sont conservées localement sous
`target/game-data-validation/`, sans clé ni ligne du jeu ajoutée au dépôt.

### Contrôles sur le build 26581260

La vérification indépendante compare les probes du client avec les valeurs
SQLite, sans employer les fonctions de normalisation pour calculer les valeurs
attendues :

- 9 452 objets : niveaux, prix et textes anglais/français ;
- 16 283 compétences : MP, recharge, portée, usage de la portée de l'arme,
  niveau maximal et textes anglais/français ;
- 47 806 références de compétences de 13 536 PNJ : listes et ordre identiques,
  avec résolution de tous les identifiants ;
- 1 416 recettes et leurs 2 708 composants : produits, composants, quantités
  et références d'objets ;
- 1 142 références supplémentaires réparties entre spawners, objets de récolte,
  matériaux, quêtes et recettes : identités des cibles vérifiées dans les probes,
  ainsi que les champs sources lorsqu'ils appartiennent à ces probes ;
- 12 492 textes contenant des marqueurs : conservation exacte des originaux.

Les empreintes et nombres de lignes des 205 sources de tables compatibles sont
recoupés avec les probes indépendants. Les 1 994 autres sources ont leur propre
provenance de cartes ou d'images et ne portent pas ce drapeau de compatibilité.
Le catalogue contient 2 199 sources et 314 930 entrées suivies. Les valeurs
normalisées des objets et compétences et les empreintes métier des entrées
restent identiques à celles de la base de référence.

Une modification du normaliseur invalide néanmoins la comparaison entre ses
révisions : l'état `comparison_impossible` reste explicite, sans fabriquer des
changements de jeu à partir d'un changement de code d'extraction.

Validation logicielle : suite Linux sans fonctionnalités par défaut,
**362 tests réussis, 4 ignorés** ; **134 tests ciblés réussis sous Windows** ;
Clippy sans avertissement et compilation Windows de l'application et du CLI.
Les tests ignorés nécessitent des ressources ou conditions de test particulières
et ne sont pas comptés comme réussis. Aucun test visuel manuel n'est déduit de
la compilation.

Le passage final a publié `target/game-data-validation/data-43.sqlite` après
les contrôles d'intégrité, de clés étrangères et d'empreintes des entrées.
`catalogue-43-final-summary.json` et `catalogue-43-final-export.log` enregistrent
ce passage ; `catalogue-43-validation.json` enregistre l'audit indépendant,
sans écart sur les contrôles décrits ci-dessus. La base de référence `data.sqlite`
et le catalogue de l'utilisateur dans LocalAppData ne sont pas remplacés par
ce contrôle local.

Le cumul des recettes donne bien 2 934 liens de provenance et 1 712 états de
texte disponibles. Les 32 433 candidats effets → altérations ont une cible
existante ; cela ne valide pas leur interprétation. Les 55 contrôles de relations
de compétences signalent notamment 375 références manquantes vers des cibles
non déclarées partielles : clés SkillString (29), exceptions d'annulation (275),
filtres (44), groupes de niveaux d'effets (9), groupes d'altérations de conditions
(2) et boutons HUD (16). Ces diagnostics restent `partial`, pas une promesse
de complétude sémantique. Aucun ancien libellé de statistique n'a été nécessaire
comme repli lors de ce passage.
