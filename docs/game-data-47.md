# Catalogue et analyse du combat — issue 47

## Comportement

L’historique lit le catalogue local publié pendant le travail d’analyse en
arrière-plan. La transaction SQLite est en lecture seule ; seuls les noms des
IDs observés sont conservés en mémoire. Aucun import, téléchargement ou changement
de catalogue n’est déclenché par cette consultation.

Les champs reconnus du décodeur expérimental restent la limite de l’intégration :

| Champ observé | Recherche | Limite |
| --- | --- | --- |
| Compétence des impacts et ticks `04 38` / `05 38` reconnus | `skills.id`, égalité exacte | Pas de division d’ID ni de rapprochement par nom. |
| Code de définition du préfixe d’apparition `41 36` reconnu | `world_npcs.id`, égalité exacte | L’ID d’instance réseau n’est jamais utilisé comme ID de définition. |
| État appliqué | Lecteur typé `Kind::Abnormal` → `skill_abnormals.id` disponible | Aucun événement d’application d’état n’est décodé ou inventé par ce changement. Les messages non reconnus restent consultables sous forme brute. |

Les noms capturés des joueurs et des propriétaires restent des preuves distinctes.
Un nom de créature du catalogue n’intervient jamais dans l’attribution des dégâts
à un propriétaire. Les dégâts, les événements originaux et leurs octets ne
changent pas. Les variantes sont regroupées uniquement lorsque le client fournit
un représentant par `Skill.DamageAnalyzerSkillIdOverride`. Le nom affiché est
celui de cette compétence de référence ; les IDs réellement observés restent
dans `skill_ids`, tandis que `catalogue_skill_id` conserve le représentant.
Une égalité de noms, un temps de recharge partagé ou des IDs proches ne crée
aucun regroupement. Une cible absente ou sans nom, un cycle ou des sources
ambiguës conserve les compétences séparées.

Sur le catalogue `26581260/global`, Fulguration et ses paliers de charge pointent
vers `17060000` (**Fulguration / Bolt**). La variante observée `17060343`, nommée
**Fulguration MAX / Bolt MAX**, prend donc le nom de base dans le bilan. Les
définitions `17730000`, `17730001` et `17730002` du passif pointent toutes vers
`17730000` (**Grâce des Seigneurs Empyréens**). La capture Zikel contient les deux
dernières : elles forment une seule ligne de **258 473 dégâts**. La relation est
lue dans les lignes sources déjà conservées dans le catalogue : aucun nouvel
import n’est nécessaire. Les chaînes de représentants sont suivies seulement
lorsque chaque lien est explicite et résolu.

Les traductions suivent la langue demandée, si elle existe dans le catalogue,
puis l’anglais. Une traduction vide reste manquante. Sans nom du catalogue,
l’historique conserve le rapprochement Questlog existant avec sa provenance,
ou affiche `Compétence <ID>`. Une créature inconnue conserve son ID d’instance
et son code de définition dans l’interface.

Le lecteur exige le format SQLite 18, l’identité du build et la distribution
vérifiée du manifeste. Une incohérence avec les métadonnées de sélection provoque
un refus. Une distribution explicitement différente est refusée ; un build
différent ou un catalogue signalé périmé produit un avertissement. L’API accepte
l’identité du client de la capture lorsqu’elle est établie.

Les captures importées ne contiennent actuellement aucune identité de client
vérifiée. L’interface ne leur attribue donc pas la version de l’installation
actuelle : elle affiche « version et distribution de la capture inconnues :
correspondance non vérifiée ». Elle consulte le catalogue publié sélectionné par
le gestionnaire local, y compris son indication de péremption, sans rechercher un
catalogue d’une autre installation en arrière-plan.

Sans catalogue, en cas de fichier illisible ou de format incompatible, l’analyse
reste utilisable avec les IDs et les noms de référence. Les noms, leur origine,
le build, la distribution, la langue et l’installation sont figés dans chaque
bilan. Réouvrir un ancien bilan ne consulte pas le catalogue courant. Les bilans
enregistrés avant l’ajout de ces champs restent lisibles.

## Vérification disponible

Les tests synthétiques utilisent les schémas SQLite de production et couvrent :

- les espaces de noms compétence, état et créature pour un même entier ;
- le français, l’anglais, une langue indisponible, les textes vides et les IDs absents ;
- les builds différents, la distribution incompatible, le catalogue périmé,
  les métadonnées remplacées et le format non pris en charge ;
- l’absence de modification du catalogue lors de la lecture ;
- la conservation des montants et de l’attribution des invocations ;
- les variantes distinctes, les noms conservés après remplacement du catalogue,
  l’ouverture des anciens bilans, les changements d’installation A → B → A
  et le fonctionnement sans catalogue ou avec un fichier absent.
- le regroupement des paliers de charge et des effets dépendants via le champ
  explicite du client, la conservation de chaque ID observé, les cycles, cibles
  absentes ou sans nom et les définitions contradictoires.

La vérification réelle en lecture seule utilise le catalogue déjà publié
`26581260/global`, langue `fr-FR`, et les messages Zikel indépendamment conservés
dans `tests/fixtures/zikel-messages.json`. Les références utilisateur sont
`base-doc/first-analyze/zikel_competences.csv` et
`AION2_ZIKEL_DIVINE_AURA_RESEARCH_MEMORY.md` dans le worktree principal.
La version exacte de la capture demeure inconnue.

Quatorze IDs de compétences sont comparés aux noms anglais de cette référence.
Deux différences sont conservées explicitement : le client écrit **Noble Aura**,
contre **Nobble Aura** dans la référence ; la définition `17060343` porte
**Bolt MAX**, contre **Bolt** dans la référence. Son représentant explicite
`17060000` porte bien **Bolt** et fournit le nom affiché. Le code de définition `2920652` correspond à
**Divine Aura / Aura sacrée**, identifié indépendamment comme invocation dans
ce combat. Le test exige la présence de cette invocation dans la fixture.
Le bilan conserve **4 807 725 dégâts**, dont **369 626 d’invocation**, ainsi que
les mêmes événements, attributions et octets de preuve.

```sh
cargo test --locked --no-default-features combat_history
AETHERIS_TEST_CATALOGUE=/chemin/data.sqlite cargo test --locked --lib --no-default-features real_catalogue_resolves_independently_recorded_zikel_ids -- --ignored --nocapture
```

## Validation restante

### Exécution sur le poste client réel reçue le 4 décembre 2026

Le propriétaire du projet confirme que les traces proviennent du PC client et
des fichiers réels du jeu à jour. Elles sont conservées hors Git dans le
worktree principal, sous `base-doc/` :

| Pièce | SHA-256 |
| --- | --- |
| `appmanifest_3393110.acf` | `42e6dbcd07f37441a3e4aea8c08461691ed7fdf6e4c2c7d6755485a73fd02ea7` |
| `extraction-1feb90112765074b1b42518c332ce638.jsonl` | `a96e24de20dd69d7093e4351c2babc698c963cb8f4d218377af833b6e82a1898` |
| `extraction-1feb90112765074b1b42518c332ce638.summary.json` | `1b031f943d33f23d3fcc6d267a85466966708b43a32bb25d1d49e7a241ec60b1` |
| `1feb90112765074b1b42518c332ce638.json` (diagnostic reçu le 5 décembre) | `0037830d6b639bdc1acf56f1b02557718aaa89b89753cead11b35b1eb0f36a69` |

Le manifeste identifie AION 2, AppID `3393110`, build installé et cible
`27056241`, dépôt `3393111`, manifeste de dépôt `2270553711711592400`.
La langue Steam `english` n'établit pas à elle seule la distribution du client.
Le diagnostic détaillé confirme séparément l'identité reconnue
`27056241/global`.

L'exécution du **3 décembre 2026, 17:29:35 → 18:08:37 UTC**, se termine avec
`status: failed`. Les traces établissent :

- inventaire de **886 fichiers**, **87 571 471 580 octets**, sans échec déclaré ;
- **553 montages** et **2 399 extractions**, sans échec déclaré ;
- **2 396 traitements de déchiffrement réussis**, dont **363 tables principales**,
  **7 tables de démarrage** et **24 localisations** ;
- un seul traitement de fichier en échec :
  `AION2/Content/Data/Map/Start/NavSignature.dat` ;
- aucune étape de décodage des schémas, de normalisation, d'images ou de
  publication du catalogue enregistrée dans ce journal.

Le temps total est d'environ **39 min 02 s**, dont **37 min 52 s** pour
l'inventaire initial. Les temps cumulés des workers ne sont pas additionnés
pour reconstituer ce temps écoulé.

Le lecteur actuel n'a pas de branche pour `NavSignature.dat` : sous `Data/Map`,
il prend explicitement en charge `MapData.dat`. Cela fournit une piste de
diagnostic, sans établir le contenu de `NavSignature.dat` ni l'erreur finale du
worker. Ces traces de chronométrage n'enregistrent pas le texte de l'exception.
Les enveloppes `assets.decrypt` et `local.build` peuvent indiquer
`success: true` alors que le résultat métier contient un échec ; le statut final
`failed` reste le résultat du traitement.

Le diagnostic détaillé reçu le 5 décembre identifie la **cause finale** :
`failure.kind = "schema"`, avec le message
`No declared schema/mapping pair for selected client`.
Le traitement a reconnu la distribution, puis échoué lors de la sélection du
contrat et du mapping, avant les images et la construction du catalogue.
L'échec de `NavSignature.dat` est distinct : il ne constitue pas l'erreur finale
renvoyée par le worker dans ce rapport.

Le code intégré ne déclare actuellement qu'un couple schéma/mapping pour
`26581260/global`. Le nouveau build exige un contrat explicitement validé avec
les fichiers décodés de cette extraction et le mapping approprié, puis son
intégration aux ressources du lecteur. Modifier uniquement le numéro du build
dans l'ancien contrat ne prouverait pas sa compatibilité.
Le dossier de travail et les fichiers décodés ont ensuite été reçus le
5 décembre ; leur contrôle est détaillé ci-dessous.

Cette exécution confirme un essai réel du nouveau build, mais ne valide pas
encore l'import du catalogue, les relations, sa réouverture ou l'intégration au
combat sur ce build.

### Contrôle des fichiers décodés reçus le 5 décembre 2026

Le dossier `base-doc/1feb90112765074b1b42518c332ce638` contient les fichiers de
travail. `reader.json` confirme `app_version: "2.0.14"`, l'état `partial` et
l'erreur exacte `NavSignature.dat: unsupported protected asset family`.
Son SHA-256 est
`245c6d5572ecf63a3e22d5bfe034a32be0ec2a6db635a447206fd87d088a1f9b` ; celui de
`decoded/decryption.json` est
`0fce6d03286585b77b894f66c0c9af5b3cf3b0f07ac0326b7a7805b77b277190`.

Les **2 396 payloads** déclarés sont présents, avec les tailles et SHA-256
attendus, pour **1 064 195 851 octets**. Quinze chemins ont une différence de
casse du répertoire `Aion2`/`AION2` lors du transfert depuis Windows ; ils ont
été résolus par leur chemin insensible à la casse, sans modifier les sources.
La révision du lecteur inscrite dans le rapport correspond à celle du contrat
embarqué.

Les **353 tables** du contrat `26581260/global` ont été confrontées
individuellement au mapping embarqué, SHA-256
`019f06284f923aa5f12660c5debbefcb99f3a424a16b4d62b8d2fdfd4997ea44`.
**351 tables**, soit **967 058 lignes**, se décodent intégralement avec les
mêmes versions internes et empreintes de colonnes que dans l'ancien contrat.
Les **24 localisations** sont également analysables et conservent leurs
namespaces et versions de contrat. Il s'agit de contrôles exploratoires :
aucune identité n'a été ajoutée à `compatible_clients`.

| Table | Résultat avec le mapping embarqué |
| --- | --- |
| `BMShopGoods` | 36 colonnes au lieu de 35 ; les 35 précédentes sont conservées et la colonne supplémentaire porte l'empreinte `1367335137`. Refus : `schema leaf count does not match column hashes`. |
| `InputEvent` | Toujours 15 colonnes, mais les 9 dernières empreintes changent. Refus : `row 0, offset 439: invalid boolean`. Le décodage avec l'ancien mapping ne peut pas être utilisé. |

Les payloads concernés sont identifiés par leurs SHA-256 :

- `BMShopGoods.bin` : `55663c1ffa558f51a91292411e5225f86979a67733b278112b02d502d62afef9` ;
- `InputEvent.bin` : `13dfb569f9d358c2ef6bb72a87bb008c1f3436fcd235b5d9376dc1e47a02c6ef`.

Un second mapping disponible localement, issu de
`Aion2_Client_Decoding/dependencies/AION2-5.3.2.0.usmap`, SHA-256
`12513ea504185d279c4fa1d585ad684476ff1ecac36b4a2fcb524afb1d48d45c`, a également
été essayé sur ces deux tables : il échoue sur leur nombre de feuilles.

Quelques projections sources importantes ont pu être entièrement lues :

| Table | Lignes | Colonnes |
| --- | ---: | ---: |
| `Item` | 9 548 | 125 |
| `Skill` | 16 284 | 105 |
| `SkillAbnormal` | 6 711 | 33 |
| `NpcData` | 13 560 | 81 |

Les rapports exploratoires restent dans `/tmp/aetheris-27056241-probes/`,
notamment `summary.json`. Les fichiers complets du jeu et les lignes extraites
ne sont pas ajoutés à Git.

Ce premier contrôle a motivé l'adaptation décrite ci-dessous. `NavSignature.dat`
reste un sujet distinct de couverture du lecteur ; aucune validation complète
de la 47 n'est déclarée.

### Adaptation du contrat 27056241/global

La recherche dans les références publiques et les mappings disponibles n'a
pas fourni de dump plus récent. La mise à jour est donc limitée aux changements
de sérialisation vérifiés directement dans les payloads réels, sans inventer
de nom de propriété ou de signification métier :

- `BMShopGoods` : les 35 anciennes colonnes sont inchangées. Chaque ligne
  comporte ensuite exactement un octet, nul dans les 337 lignes reçues.
  Il est conservé comme entier non signé sous `Uninterpreted_1367335137`.
  Ce constat ne prouve pas qu'il s'agit d'un booléen ou d'une permission.
- `InputEvent` : les 6 premières colonnes sont inchangées. Les 9 suivantes
  contiennent des chaînes d'enum `EAionInputContextState::Allow/Deny`, sur
  l'intégralité des 178 lignes. Elles sont nommées `Uninterpreted_<hash>`
  d'après les nouvelles empreintes, sans reprendre les anciens noms de booléens.

Deux lectures distinctes ont consommé intégralement ces tables : une lecture
indépendante des primitives, puis le décodeur Rust avec le mapping adapté.
Les nombres de lignes et l'absence d'octets restants sont vérifiés.

Le mapping adapté, `resources/game-data/steam-27056241.usmap`, porte le SHA-256
`2434f447839e2ca6a577ba8ee925ac4fedfbe32705e29e8c726af71f403f6864`.
Le script `tools/game-data/prepare_27056241_mapping.py` le reproduit à l'identique
depuis le mapping original, dont l'empreinte est exigée. Les autres structures
et leurs propriétés restent inchangées. La nouvelle définition d'enum décrit
son nom textuel ; aucun code numérique d'état n'est déduit des chaînes.

Le contrat `resources/game-data/steam-27056241-global.schemas.json` déclare
**353 tables et 24 localisations**, le contexte **2.0.14**, la révision exacte
du lecteur et le nouveau mapping. Son brouillon a été créé par le décodeur sur
les **377 entrées réelles**. Le lecteur local choisit le couple par build et
distribution ; le contrat `26581260/global` n'a pas été élargi.

Les tests synthétiques vérifient les états Allow/Deny, le refus de leur lecture
comme booléens, la conservation de l'octet de boutique y compris à 255, les
troncatures, les octets supplémentaires et le refus d'un client incompatible.
Les tests d'amorçage vérifient la sélection du nouveau mapping, la distribution
et l'isolation du contrat historique.

La construction du catalogue sur les fichiers réels s'est ensuite terminée
avec un code de sortie nul, jusqu'à `catalogue ready`, dans
`/tmp/aetheris-27056241-validation/data.sqlite` (**721 358 848 octets**).
Le manifeste SQLite indique `27056241/global`, distribution vérifiée,
`fr-FR` et l'empreinte du mapping adapté. Le constructeur a exécuté ses contrôles
d'intégrité et revérifié **2 217 entrées de provenance** avant publication dans
ce dossier temporaire. Une réouverture en lecture seule et un second contrôle
des clés étrangères ne signalent aucune violation.

| Famille | Définitions projetées |
| --- | ---: |
| Objets | 9 548 |
| Compétences | 16 284 |
| États | 6 711 |
| PNJ/créatures | 13 560 |
| Recettes | 1 508 |
| Quêtes | 1 429 |
| Succès | 6 476 |
| Familiers | 216 |
| Ailes | 92 |

La base conserve **2 207 sources** : **205 tables** dont le contrat est vérifié
et **2 002 ressources de cartes** relevant du lecteur séparé. Les autres tables
du contrat ont été contrôlées par le brouillon, mais ne sont pas toutes utilisées
par les projections métier actuelles.

Ce résultat ne signifie pas une couverture complète : les diagnostics conservent
deux échecs de sources déjà hors contrat (`FieldEventPlatformerDilemma` et
`GlobalSetting`), des relations non résolues et des interprétations partielles.
Le test n'a pas fourni d'images : textures et sprites ne sont pas validés par cet
export. Il s'agit d'une base initiale, sans comparaison avec le catalogue du
build précédent. Le catalogue actif de l'utilisateur n'a pas été modifié.

Validation de code associée : **364 tests réussis**, **23 ignorés**, Clippy
sans avertissement et reproduction du mapping adaptée à l'octet près. Le build
Windows debug a réussi et a été déplacé dans le dossier du worktree principal
avec la commande demandée par le propriétaire du projet.

Le décodage du nouveau contrat et la construction du catalogue ont ainsi été
rejoués sur l'extraction réelle 2.0.14 / Steam `27056241`. L'issue 47 reste ouverte
pour les compléments de recette : couverture de `NavSignature.dat`, comparaison
indépendante des valeurs métier, parcours graphique et images, comparaison avec
le catalogue précédent et usage du combat sur ce build. La résolution des
événements d'application d'états attend toujours un décodage réseau et une
correspondance indépendamment établis.


## Extraction du build 27137957 (5 décembre)

Le run réel `ccb27164646c2feb852b500866c17e2d` échouait avant la sélection
du contrat : `identity`, « Distribution du client non reconnue. ».
Le `DefaultBuildConfig.ini` extrait de `pakchunk0-Windows.pak` indique
`GLOBAL_QA_LIVECOPY`. Le manifeste Steam fourni indique `27137957`, toujours
avec AppVersion `2.0.14`. Ce sélecteur précis est désormais reconnu comme
`global`, sans accepter les autres sélecteurs QA par préfixe.

La comparaison des rapports de déchiffrement montre 2 394 fichiers communs,
tous identiques par SHA-256 déchiffré, 27 fichiers de cartes supplémentaires
et deux fichiers retirés. Les 377 entrées du contrat précédent ont été relues
avec le mapping adapté : le brouillon produit les mêmes layouts et métadonnées.
Un contrat distinct `steam-27137957-global.schemas.json` déclare uniquement
`27137957/global` et conserve la casse exacte des chemins du nouveau rapport
(369 chemins diffèrent en casse du contrat 27056241). Cela évite le rejet
« declared payload missing from decryption report » après l’identification.
Le contrat précédent reste inchangé et réservé à son build.


Validation terminée avec le test réel
`real_prepared_client_normalizes_with_automatic_inputs` : sélection automatique
de la distribution, du contrat et du mapping, puis export complet avec le
manifeste Steam fourni. La base temporaire
`/tmp/aetheris-27137957-validation/catalogues/381f8276437a14ea15274ead4ec90da8.sqlite`
fait 725 696 512 octets ; elle contient 9 548 objets et 16 284 compétences.
L'identité `27137957/global` et `PRAGMA quick_check` sont vérifiées par le test.
Une réouverture en lecture seule confirme l'absence de violation de clé étrangère.
Le catalogue actif n'a pas été remplacé. Les images et le parcours Windows
complet restent à vérifier sur le client : cette recette réutilise les fichiers
déjà extraits, sans les archives PAK/IoStore originales.

La suite complète passe (365 tests, 23 ignorés), les tests locaux ciblés
repassent après l'isolation des contrats par identifiant, et Clippy ne signale
aucun avertissement. Cette isolation empêche deux builds partageant un mapping
d'écraser leur fichier `schemas.json`. Le build Windows debug a réussi et a
été déplacé vers `~/projects/aetheris/target/windows/debug` avec la commande
prescrite. L'exécutable livré contient le nouveau contrat et le sélecteur
`GLOBAL_QA_LIVECOPY`.


## Comparaison externe Questlog — 7 décembre 2026

Le propriétaire a fourni dans `base-doc/` sept réponses JSON de l’API Questlog :
cinq pages d’objets, une page de compétences et une page de recettes.
La comparaison utilise en lecture seule le catalogue `27137957/global` issu
du test réel précédent. Elle rapproche les identifiants numériques, sans
rapprochement approximatif par nom. Les fichiers externes et leurs lignes ne
sont pas ajoutés au dépôt.

| Contrôle | Résultat |
| --- | --- |
| Objets : IDs et noms anglais | 200/200 identifiants uniques présents, noms identiques |
| Compétences : IDs et noms anglais | 40/40 présents, noms identiques |
| Recettes : IDs et noms anglais | 40/40 présents, noms identiques |
| Ingrédients des recettes : ID et quantité, sans dépendre de l’ordre | 40/40 listes identiques, 191 lignes au total |
| Noms anglais des ingrédients | 191/191 identiques, sur 31 objets distincts |
| Nom de recette présent parmi les résultats locaux | 40/40 |
| Références d’icônes des compétences | 30/32 identiques ; 8 réponses sans icône ne sont pas comparées |

Pour comparer une référence d’icône, le préfixe Questlog
`/assets/Game/UI/Resource/Texture/` et le suffixe d’objet après le point sont
retirés ; la casse et le reste du chemin sont conservés. Deux différences
subsistent :

| ID | Nom anglais | Questlog | Champ `SkillIcon` extrait et catalogue Aetheris |
| --- | --- | --- | --- |
| 11250000 | Zikel’s Blessing | `Skill/ICON_GL_SKILL_040` | `Skill/ICON_GL_SKILL_024` |
| 11400000 | Lunge Stance | `Skill/ICON_GL_SKILL_024` | `Skill/ICON_GL_SKILL_040` |

Les valeurs locales sont également présentes dans le probe de la table `Skill`
du build 27056241, dont les payloads communs sont identiques au build 27137957.
Ce contrôle vérifie la cohérence interne, sans constituer une troisième source
indépendante. L’inversion n’est pas attribuée à une erreur de Questlog ou du
client faute de provenance/version externe vérifiée ; aucune correction des
valeurs extraites n’est appliquée.

### Portée de cette preuve

Ces réponses apportent une corroboration externe concrète des IDs, noms anglais
et relations ingrédients/quantités. Elles ne contiennent ni build Steam, ni
AppVersion, ni distribution, ni version du lecteur ou mapping de Questlog.
`createdAt` est un champ par entrée : il ne prouve pas le build source.
La provenance Questlog est déclarée par le propriétaire ; aucune requête réseau
n’est nécessaire à cette comparaison et aucune provenance technique indépendante
de leur pipeline n’est établie par ces JSON.

Il ne s’agit pas d’une comparaison des octets déchiffrés de #41. Les réponses
ne couvrent pas les layouts adaptés `BMShopGoods`/`InputEvent`, les localisations
françaises, toutes les colonnes ni toutes les familles. Les catégories et grades
externes n’ont pas été assimilés aux enums internes sans établir leur
correspondance. Le résultat enrichit #42/#47 mais ne suffit pas à lui seul à
valider intégralement ces issues ou à lever la comparaison de lecture de #41.

### Empreintes des réponses comparées

| Fichier | SHA-256 |
| --- | --- |
| `item.list.customization-page1.json` | `69b78c5a954f55aa354f67643e9989412c2342dcebfbcfd273a7f561d3864e9e` |
| `item.list.customization-page2.json` | `732c158a988edef81fb1fa987e00a1f2793a5850f8d0ac1dcd2522528597da6d` |
| `item.list.customization-page3.json` | `5ae083c4ff9ce28a12e30505ecfcf4134775c7d23bd0d315141927da4d8cee67` |
| `item.list.customization-page4.json` | `98212cba794f792b7e10765c460d6552719d653bb7efededb841229d4ff8abcc` |
| `item.list.customization-page5.json` | `2c5274f8dae2d88968706038934ee534685cdea640327e870bb2486e6ee18c20` |
| `recipe.list.customization-page1.json` | `2a4d67487c928ec106d74a19be897b48ad139470078c62e73c07b37f5fbef05e` |
| `skill.list.customization-page1.json` | `e71d3afd3d94fecc53f49fb7d55d930783a3221e03d5d88f14a2d5915de979e7` |


## Acceptation des données — 7 décembre 2026

Le propriétaire confirme que l’extraction fonctionne sur son PC de jeu et
demande de considérer les données extraites comme correctes pour cette recette.
Cette acceptation utilisateur est retenue pour le client testé ; elle n’est
pas présentée comme une comparaison byte-à-byte avec un autre lecteur.
Les concordances et les deux différences d’icônes Questlog restent documentées
ci-dessus. La comparaison indépendante des octets n’est plus un préalable
imposé à cette acceptation ; les preuves effectivement obtenues restent
identifiées comme telles.

## Complément d’intégration combat — 10 décembre 2026

L’acceptation des données par le propriétaire le 7 décembre reste acquise pour
le client testé. Les vérifications suivantes portent sur l’exploitation de ces
données dans le combat ; elles ne demandent pas une nouvelle extraction par un
logiciel externe et n’intègrent aucune fonctionnalité de l’epic #85.

Deux défauts ont été reproduits par des tests en échec avant correction :

- Sans catalogue, un bilan contenant uniquement l’ID `17730001` ou uniquement
  `17730002` annonçait les deux IDs. Le regroupement de repli utilisait la liste
  comme clé et y ajoutait un ID non observé. Il conserve désormais uniquement
  les IDs des événements retenus, indépendamment de leur ordre. Le regroupement
  et ses totaux restent identiques lorsque les deux variantes sont présentes ;
  restreindre la fenêtre ne conserve que les IDs effectivement présents dedans.
- Chaque résolution sans catalogue ajoutait un nouvel avertissement. Une
  résolution ultérieure réussie pouvait conserver l’avertissement d’absence.
  L’analyse suit désormais l’avertissement de sa résolution courante : une
  nouvelle tentative le remplace, et une réussite le retire. Les limites du
  décodage réseau restent conservées. Un échec de lecture est également
  consigné lorsque l’appelant utilise directement `resolve_catalogue`.

Le test réel `real_catalogue_resolves_independently_recorded_zikel_ids` accepte
maintenant `AETHERIS_TEST_BUILD` (valeur historique par défaut : `26581260`) et
vérifie l’identité attendue contre le manifeste SQLite. Il a été rejoué en
lecture seule sur les deux catalogues issus des données réelles disponibles :

| Catalogue | Résultat vérifié |
| --- | --- |
| `27056241/global` | 14 IDs de compétences, définition NPC `2920652`, noms français/anglais, Fulguration et regroupement du passif |
| `27137957/global` | Mêmes vérifications avec le contrat du nouveau build |

Dans les deux cas, le bilan conserve exactement **4 807 725 dégâts**, dont
**369 626 d’invocation**, **258 473** pour le passif et **13 lignes** de
compétences. Les événements et leurs octets restent identiques au bilan sans
résolution de catalogue. Les deux différences de noms avec la référence Zikel
restent explicites : `Noble Aura` et le nom de définition `Bolt MAX`, dont le
représentant porte `Bolt` / `Fulguration`.

Le test enregistre le bilan dans une base d’historique temporaire, ferme cette
base, rend le catalogue indisponible pour l’analyse puis rouvre l’historique.
Le bilan relu est identique, noms, provenance, IDs et événements compris.
Une résolution avec le catalogue signalé périmé conserve les dégâts et affiche
l’avertissement de péremption, sans conserver un ancien avertissement d’absence.
Aucun catalogue actif ni configuration personnelle n’est modifié.

La capture Zikel reste de version inconnue : ces contrôles démontrent la
résolution de ses IDs dans chaque catalogue testé, sans attribuer artificiellement
le build du catalogue à la capture. L’avertissement de correspondance non
vérifiée reste affiché et enregistré.

```sh
AETHERIS_TEST_CATALOGUE=/chemin/catalogue.sqlite AETHERIS_TEST_BUILD=27137957 cargo test --locked --lib --no-default-features real_catalogue_resolves_independently_recorded_zikel_ids -- --ignored --nocapture
```

### État des critères

| Critère de #47 | Preuve / limite actuelle |
| --- | --- |
| Résolution des identifiants établis | Compétences et NPC contrôlés sur les deux catalogues réels ; espaces de noms et états contrôlés sur fixtures. Aucun événement réseau d’application d’état n’est inventé. |
| Noms périmés et fonctionnement sans catalogue | Tests réels et synthétiques ; correction des IDs du repli et des avertissements de nouvelle résolution. |
| Sélection, langues, absences et incompatibilités | Fixtures couvrant français/anglais, langues absentes, distribution incompatible, changement de build et A → B → A. |
| Parcours sur les données du client réel | Extractions et normalisations documentées ci-dessus ; données acceptées par le propriétaire. |
| Familles et relations | Contrats et comparaisons documentés ci-dessus, avec leurs exclusions. `NavSignature.dat` et les sources hors contrat ne sont pas déclarés décodés. |
| Conservation des résultats | Réouverture des bilans enregistrés vérifiée ; tests du stockage et du coordinateur déjà documentés pour le maintien du catalogue précédent. |

La recette manuelle du parcours Windows sur le PC de jeu reste à confirmer avec
#46, notamment après la correction du démarrage du gestionnaire. Les contrôles
sur catalogues préparés ne constituent pas une nouvelle extraction complète
PAK/IoStore ni un test manuel du dialogue Windows. L’issue n’est pas fermée par
ces seuls contrôles.

Validation du code final : 18 tests ciblés réussis et un test réel ignoré par
défaut, sous Linux et nativement sous Windows. Ce dernier a ensuite été exécuté
explicitement avec chacun des deux catalogues réels : les deux passages
réussissent sur chaque plateforme. Clippy tous targets avec `ui-tests`,
formatage, changelogs et diff passent également.

Le premier accès SQLite Windows au catalogue directement par le partage WSL
s’est arrêté sur `database is locked`. Les passages Windows réussis utilisent
des copies temporaires dans le dossier temporaire Windows, supprimées après les
tests ; les fichiers sources restent en lecture seule. Ce résultat ne permet
pas d’attribuer l’ancien arrêt du gestionnaire sur le PC de jeu à ce verrou de
l’environnement de test.

Le build Windows debug du code final a réussi. Il a été livré dans
`~/projects/aetheris/target/windows/debug` avec la commande de build et de
déplacement prescrite. L’exécutable inclut les corrections #47 ainsi que le
correctif du gestionnaire de démarrage préparé précédemment pour #46.

## Acceptation de la recette combat — 10 décembre 2026

Après communication de la recette manuelle du build debug, le propriétaire
confirme « c’est bon ». Cette confirmation valide l’affichage des noms, le
regroupement de Fulguration et du passif, la conservation des dégâts et des IDs
observés, puis la réouverture du bilan enregistré après redémarrage.

L’acceptation des données réelles du 7 décembre, les contrôles automatisés et
cette recette manuelle permettent de valider le périmètre de l’issue #47.
La version exacte de la capture Zikel reste inconnue ; aucun événement réseau
d’application d’état non établi ni famille hors contrat n’est déclaré validé.
La recette complète propre à #46 et les mesures de #86 conservent leur suivi.
Cette acceptation fonctionnelle précède le commit des derniers correctifs ;
leur intégration à `main` reste distincte de la clôture de la recette.
