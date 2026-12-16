# Extraction locale dans l’application

La page **Données du jeu** est disponible dans les builds de production. Le
coordinateur échange des commandes et de petits instantanés avec GPUI ; la
découverte, les empreintes, les lectures d’archives, les téléchargements et les
requêtes SQLite s’exécutent sur des threads de travail.

Une installation détectée ou modifiée déclenche une proposition, sans lancer
l’extraction. Le joueur peut choisir une autre installation, ajouter un dossier
copié, reporter ou accepter. L’accord est enregistré avant le lancement et porte
sur les entrées observées de cette installation. Une modification de ces entrées
rend une nouvelle proposition nécessaire. Le report et l’annulation persistent
après redémarrage. Chaque extraction exige un nouveau clic sur
**Extraire les données** : un ancien accord, un redémarrage ou un nouveau
schéma ne la lance pas. Les inventaires complets des archives et les migrations
de leurs empreintes attendent également ce clic.

## Choisir les fichiers du jeu

1. Dans Steam, ouvrir **AION2 → Propriétés → Fichiers installés → Parcourir**.
   Sélectionner ce dossier dans Aetheris. Il contient `Aion2/Content/Paks` ou
   `Content/Paks`. Une sélection directe du sous-dossier `Paks` est également
   ramenée au dossier du jeu lorsqu’il est identifiable.
2. Pour une installation Steam reconnue, le manifeste de sa bibliothèque
   `steamapps/appmanifest_3393110.acf` prévaut sur une sélection manuelle.
   Pour un dossier copié, utiliser le bouton
   **Choisir le manifeste Steam (.acf)…** et sélectionner ce fichier dans la
   bibliothèque d’origine. Aetheris vérifie l’AppID et conserve ce choix.
3. Cliquer sur **Extraire les données**. Aucun profil JSON, fichier de clé ou
   chemin de mapping n’est demandé au joueur.

Le lecteur embarque les éléments déjà validés pour le build Steam `26581260` :
matériel de lecture des archives, racine de dérivation du manifeste protégé,
schéma et mapping dont l’empreinte est déclarée par ce schéma. Les archives
vérifient les clés par leurs empreintes d’index ; la distribution est vérifiée
ensuite avec le sélecteur lu dans le client. Le manifeste Steam seul n’établit
pas la distribution.

Le mapping et le schéma sont préparés automatiquement sous `game-data/reader/`
à partir des ressources intégrées au binaire. Ils ne dépendent pas de fichiers
présents sur le poste du développeur. Aucun téléchargement n’est nécessaire pour
le build initial. Les éléments cryptographiques intégrés sont des candidats
vérifiés sur les archives sélectionnées. Chaque lecture reconstruit ses clés de
contenu et son contexte AppVersion.

Pour un build Steam inédit, le parcours automatique recherche un format
embarqué à partir de la distribution vérifiée et des tables d’objets et de
compétences. Il contrôle leurs chemins, leur provenance et leurs contrats de
décodage. Si ces tables correspondent à plusieurs mappings, les formats connus
de BMShopGoods et InputEvent servent à les départager. AppVersion sert de contexte cryptographique et aide à choisir entre
contrats partageant le même mapping. Le rapport et le catalogue portent le build
réel. Chaque table exportée reste soumise à son contrat de colonnes et à la
validation du pipeline. Un format inconnu ou un mapping ambigu est signalé, et
le dernier catalogue cohérent reste disponible en cas d’échec.

Le 11 décembre 2026, le chemin automatique a normalisé les tables réelles
d’une copie AppVersion `2.0.11` avec un manifeste de test au build inédit
`99999999`. SQLite a validé le catalogue de 9 452 objets et son identité.
Cet essai ne valide pas le client `27227437`. Sa trace Windows signale des
échecs en amont à l’étape de déchiffrement, dont `Skill.dat` et les huit
fichiers de traduction des tables de jeu.

Les profils JSON restent un mécanisme interne de test/mainteneur pour fournir
explicitement d’autres entrées au moteur. Ils ne font pas partie du parcours de
la page. Le choix du manifeste remplace une ancienne sélection de profil et ne
le traite jamais comme du JSON.

La lecture automatique extrait aussi les images en Rust, sans programme .NET
ni convertisseur externe. Elle lit les tables Unreal d’icônes d’items, de
compétences et d’interface, décode les textures, découpe les sprites dans leurs
atlas et produit les fonds larges et carrés des items. Elle récupère aussi les
textures de compétences sans entrée dans la table d’icônes. Les références
Unreal sont comparées sans tenir compte de la casse ; un nom de fichier ne
remplace jamais une liaison explicite manquante. Les fonds de cartes,
niveaux graphiques et références explicites de secteurs sont extraits par le
lecteur natif des cartes. Les images et leurs manifestes sont transmis ensemble
au générateur SQLite ; les PNG sont conservés dans le catalogue avec leurs liens.
Les assets absents ou non pris en charge restent signalés dans les rapports,
sans inventer de correspondance. `images.json` résume l’extraction dans le rapport
local. Un profil avancé peut encore fournir un dossier d’images explicite au
lieu de cette extraction automatique.

## Traitement et annulation

Chaque exécution initialise ses propres clés, contexte AppVersion, répertoire de
travail et indicateur d’annulation. La recherche AppVersion reste bornée par le
lecteur à 100 000 candidats, avec contrôle d’annulation. Une génération de requête
empêche un résultat ancien de devenir actif après sélection d’un autre client,
même lors d’un retour A → B → A.

Sous Windows, le thread du catalogue utilise `THREAD_PRIORITY_LOWEST`, sans
activer `THREAD_MODE_BACKGROUND_BEGIN` : la priorité CPU reste réduite, mais
les E/S disque et la mémoire ne sont plus pénalisées par ce mode. Les workers
de textures restent à `THREAD_PRIORITY_BELOW_NORMAL`. Chaque tâche démarre sur
un nouveau thread ; la priorité de l’interface et du processus du jeu reste
inchangée. Sous Linux, le thread conserve son incrément de nice de 10.
Le journal consigne la politique et la priorité CPU Windows constatée dans
`worker.scheduling` ; la priorité d’E/S est héritée du processus, sans mesure
directe de sa valeur. L’impact sur la durée totale reste à mesurer sur un import
réel, avec les mêmes données et des conditions de charge comparables.

Lorsque le jeu est actif ou son état inconnu, les notifications de progression ajoutent une temporisation. GPUI ne
reçoit au maximum qu’une notification toutes les 200 ms. L’annulation est
coopérative entre lectures et phases ; une opération native déjà bloquée peut
finir après la demande. Un résultat annulé ne peut pas activer de catalogue.

La détection périodique compare les métadonnées des archives et les empreintes
des entrées de configuration et du manifeste choisi. Une extraction acceptée vérifie également les
empreintes complètes des archives avant et après la construction. Une
modification en cours de traitement interdit la publication.

La construction du catalogue affiche 17 étapes, dont des sous-étapes distinctes
pour les changements, la couverture, la transaction, le compactage, l’intégrité
SQLite, les clés étrangères, les comptages, les empreintes des sources et la
publication. Le libellé courant et sa durée sont affichés même pendant une
opération SQLite qui ne produit pas de nouvelles notifications. Cette durée
indique le temps passé dans la sous-étape ; elle n’est pas une estimation du temps
restant. Les transitions et leurs durées sont conservées dans
`game-data/reports/<exécution>.progress.jsonl`, consultable avec le rapport local.
Les opérations SQLite natives restent susceptibles de différer l’annulation
jusqu’au retour de la requête ; fermer l’application interrompt son processus.

Le contrôle des clés étrangères affiche chaque table vérifiée et permet une
annulation entre les tables. Les gros BLOBs de `catalogue_sources` et
`catalogue_icons` sont stockés dans des tables ordinaires, avec des index de
clés séparés : les recherches de parents ne traversent pas les images et les
payloads compressés d’un arbre `WITHOUT ROWID`. Les petits référentiels
conservent leur stockage compact. Si la base précédente utilise l’ancien
stockage de BLOBs, le contrôle se fait sur une copie de travail indexée et
supprimée ensuite ; la base publiée n’est pas modifiée.

Diagnostic du 1er décembre 2026 : sur une copie du catalogue réel de
1 872 113 664 octets, le contrôle complet des clés étrangères avec ces index
compacts termine en 1,866 seconde, sans violation. Cette mesure concerne le
contrôle des relations, pas la durée totale d’extraction. Un test du plan SQLite
vérifie que les recherches utilisent bien les index de clés, plutôt que les
arbres contenant les BLOBs.

Les insertions et recherches répétées des ressources de cartes, références,
textes, icônes et relations d’items réutilisent les instructions SQLite
préparées. Le cache LRU est borné à 128 instructions par connexion d’export et
est libéré avec celle-ci. Les paramètres sont liés à chaque appel et effacés
lorsque l’instruction revient au cache. Ce cache ne conserve ni BLOBs ni
résultats de requêtes. Les transactions, contraintes et
contrôles restent identiques. `catalogue.statements` consigne la capacité et la
politique du cache dans les logs. Un test compare les valeurs de toutes les
tables avec le cache désactivé puis activé, sur deux builds avec références
ambiguës, modification de carte et suppression d’item. Le gain de durée reste
à mesurer sur l’import réel.

L’import d’obtention conserve ses deux instructions d’insertion préparées
pendant tout son traitement et mémorise les identifiants des types rencontrés.
Leur allocation conserve l’ordre du premier accès. Les clés `ID`, `Name` et
`Group` d’une table cible sont indexées seulement lorsqu’une route la référence,
au lieu de parcourir toutes les tables décodées. Ces index et identifiants sont
locaux à l’import. Les quantités, poids, chemins, règles de résolution et
traitements des références manquantes restent identiques.

Le calcul des empreintes des preuves filtre les familles directement dans
SQLite avec des paramètres liés, en utilisant le préfixe `family` de la clé
primaire. Il conserve l’ordre des preuves et le même calcul de hash ; une liste
vide ne lance aucune requête. Le test de filtres couvre aussi les familles
inconnues, répétées et regroupées.

Validation native Windows du 3 décembre 2026 avec
`real_acquisition_and_evidence_fingerprints_preserve_catalogue` : les 2 199
sources et 807 663 lignes du catalogue publié sont relues sans le modifier.
Le rejeu d’obtention passe de 5,053 s à 4,000 s, avec 335 687 sources, 382 911
routes, les mêmes 35 codes de types et les deux diagnostics identiques.
Le cumul des empreintes de preuves pour cinq groupes de familles passe de
4,481 s à 2,799 s ; les couples de hashes des 50 228 définitions sont identiques
avant et après. Le rejeu d’obtention utilise une base en mémoire et désactive
les clés étrangères sur cette base temporaire dépourvue des tables parents ;
les valeurs sont comparées au catalogue publié validé, en utilisant les codes
des types plutôt que leurs identifiants locaux. Les dépendances graphiques
activent la préservation de l’ordre des clés JSON et peuvent faire varier
l’allocation de ces identifiants dans un build de diagnostic. Les empreintes
sont comparées avec les mêmes fonctionnalités de compilation avant et après.
Ces mesures ciblées ne prédisent pas le gain sur l’import complet ; ses
contraintes et contrôles SQLite restent activés.

La projection des relations d’items conserve aussi son instruction d’insertion
préparée pour tout le traitement. Les noms d’items et les propriétaires de
coffres sont lus en deux requêtes groupées, plutôt que recherchés pour chaque
relation. Les tables nécessaires à la résolution des noms et des groupes de
composants sont indexées à leur premier accès. Ces index restent locaux à
l’export ; les règles de résolution et de dédoublonnage sont conservées. Le
test des coffres couvre plusieurs items partageant le même groupe de récompenses,
dans les deux directions : obtention et utilisation.

Validation native Windows du 3 décembre 2026 avec
`real_item_relation_projection_preserves_values` : le rejeu passe de 4,044 s à
3,304 s. Les 560 869 relations conservent la même empreinte complète avant et
après. Le catalogue publié est ouvert en lecture seule ; les écritures vont
dans des tables temporaires en mémoire, sans contrôle des clés étrangères sur
cette connexion de diagnostic. Les champs hors noms sont aussi comparés
directement à la projection publiée. Les traductions sont reconstruites depuis
les textes conservés en base ; certaines clés de boutiques ne sont pas retenues,
donc les noms sont vérifiés par la comparaison des empreintes entre les deux
versions du rejeu. Cette mesure ne prédit pas le gain sur l’import complet.

Le suivi des changements conserve ses instructions d’insertion et ses mises à
jour de liens de versions pendant l’écriture des entrées. Les instructions de
mise à jour sont préparées au premier accès à leur table. Les identifiants de
builds sont mémorisés pendant l’enregistrement, y compris pour les familles et
les entrées disparues, en conservant l’ordre d’allocation au premier accès. Ce
traitement conserve les règles de comparaison, les empreintes et le dernier
changement observé ; il n’ajoute aucun historique de valeurs.

Validation native Windows du 3 décembre 2026 avec
`real_change_entry_writes_preserve_states_and_versions` sur une copie de
validation contenant 314 930 entrées réelles : l’écriture d’un premier import
passe de 3,013 s à 1,598 s, et celle d’une réimportation comparable sans changement
de 3,343 s à 1,627 s. Les empreintes complètes des entrées, des liens vers les
versions, du dictionnaire de builds et du résumé restent identiques pour chaque
scénario. Le test fixe un profil de comparaison commun et réutilise les hashes
existants : il mesure l’écriture, pas leur calcul. La source est ouverte en
lecture seule ; les écritures vont dans des tables temporaires en mémoire,
avec les projections réduites aux clés et liens de versions. Les clés étrangères
sont désactivées seulement sur cette connexion de diagnostic. Les tests d’export
continuent de couvrir modifications, suppressions, réapparitions et comparaisons
impossibles avec le schéma complet. Le gain sur l’import complet reste à mesurer.

Le compactage n’est plus systématique : `VACUUM` est exécuté seulement si les
pages entièrement libres représentent au moins 32 Mio et 10 % des pages de la
base. Le catalogue étant reconstruit dans un fichier neuf, cela évite de réécrire
tous les BLOBs lorsqu’il reste peu d’espace récupérable. Ce seuil ne mesure pas
l’espace inutilisé à l’intérieur des pages encore occupées. Les contrôles
d’intégrité et de clés étrangères s’exécutent aussi quand le compactage est
omis. Si la base dépasse la limite de lecture du catalogue de 2 Gio, le
compactage est tenté même sous ces seuils, puis la limite reste vérifiée lors
de la publication.

## Journal de performances

Pour mesurer les performances en local sous Windows, compiler les trois
programmes avec le profil optimisé de développement :

```powershell
cargo build --locked --profile profiling --bin aetheris --bin aetheris-companion --bin aetheris-update-helper
```

Lancer `target\profiling\aetheris-companion.exe` (ou
`target\windows\profiling\aetheris-companion.exe` si `CARGO_TARGET_DIR` vaut
`target\windows`). Ce profil hérite des optimisations de `release`, mais garde
les assertions de développement, le lancement local sans manifeste de
distribution et la page Database. Son dossier doit rester distinct d’une
distribution signée. Le profil `release` continue d’exiger `release.json` et
`release.sig`. Les fichiers et contrôles de l’extraction sont identiques ; les
assertions de développement peuvent encore ajouter un surcoût aux mesures.

Chaque extraction crée deux fichiers persistants sous
`%LOCALAPPDATA%\Aetheris\logs\game-data\` :

- `extraction-<exécution>.jsonl` : début et fin de chaque bloc avec horodatage
  UTC RFC 3339, identifiant du thread, bloc parent, ressource traitée, volume et
  durée en microsecondes ; les échecs de blocs sont indiqués ;
- `extraction-<exécution>.summary.json` : cumuls par bloc classés par temps
  propre décroissant, nombre d’appels, volume, échecs, durée maximale et
ressource la plus lente.

Les événements `block_metrics` et le champ `metrics` du résumé conservent la
décision `catalogue.compaction`, les pages libres, les seuils appliqués, les
tailles SQLite avant/après et les octets récupérés. La décision est écrite avant
un éventuel `VACUUM` ; une interruption peut donc laisser son état à `decided`.
Les sous-blocs `world.*` et `relations.*` distinguent les imports d’images, PNJ,
cartes, ressources, progressions et relations d’obtention sans additionner deux
fois leur durée dans le temps propre du parent.

Les positions de `world_hierarchy_entries` sont attribuées par un compteur
local à chaque ressource `MapDataHierarchy`, partagé par toutes ses lignes
source. Une ligne vide ne consomme aucune position. Ce compteur évite de
recompter les entrées SQLite déjà insérées avant chaque ligne, tout en gardant
les mêmes positions et références. Le test ignoré
`real_hierarchy_preserves_source_entries` reçoit `AETHERIS_TEST_CATALOGUE`,
ouvre la base publiée en lecture seule et rejoue ses lignes source en mémoire.
Il compare les positions et valeurs source des entrées au catalogue publié ;
les références résolues sont couvertes séparément par les tests de projection.
Sur les 741 lignes source et 146 594 entrées du catalogue de validation, ce rejeu
optimisé sous Windows passe de 3,467 s à 1,681 s, avec des positions et valeurs
source identiques. Il utilise une base en mémoire et un petit jeu de cibles de
référence : ce résultat ne prédit pas directement le gain dans l'import complet
sur disque, où `world.asset` mesurait 14,671 s pour cette ressource.

Les mesures détaillées distinguent désormais :

- `inventory.read_bytes` et `inventory.sha256_bytes` : temps cumulé de lecture
  et de calcul SHA-256, agrégé par archive sans événement par tampon ; le débit
  en Mio/s se calcule avec `units / 1048576 / (duration_us / 1000000)` ;
- `world.asset` : chaque ressource de carte, avec son nom et son nombre de
  lignes, puis `world.spawner_links` pour les jointures finales ;
- `world.texture_read_verify` et `world.texture_insert` : lecture/vérification
  d’un PNG puis insertion de son BLOB et de ses références. Les unités du
  second bloc sont les octets du PNG ;
- `changes.fingerprints` : calcul par famille, `changes.source_evidence` pour
  les dépendances des items/skills/abnormals, et `changes.write_entries` /
  `changes.write_missing_entries` pour l’enregistrement des résultats.

Sous Windows, les blocs mesurés indiquent aussi `thread_cpu_us`, le temps CPU
noyau + utilisateur du thread, conservé dans le résumé. Il inclut ses enfants
sur le même thread, mais pas les workers délégués. La résolution du compteur
peut donner zéro sur les opérations courtes. Un temps CPU faible par rapport
au temps écoulé indique des attentes (disque, ordonnancement, etc.), sans
identifier seul leur cause. Les blocs accumulés de lecture/SHA-256 n’ont pas
ce compteur ; utiliser leur parent `inventory.hash_bytes`. Les anciens résumés
restent lisibles et le champ est absent sur les plateformes non prises en
charge. Ces mesures n’altèrent ni les données publiées ni les contrôles SQLite.

`duration_us` et `total_us` incluent les sous-blocs ; `self_duration_us` et
`self_us` soustraient les sous-blocs mesurés. Les durées utilisent une horloge
monotone, indépendamment de l’horodatage civil. Les volumes des blocs suffixés
`_bytes` sont des octets, ceux de `persist_source_rows` et `catalogue.items`
sont des lignes ; les autres comptent les opérations ou fichiers du bloc.
Le nombre d’appels et le maximum permettent de distinguer un grand nombre de
petites opérations d’un fichier particulièrement coûteux.

Le même journal accompagne construction, publication et nettoyage. Il reste
présent après la suppression de `game-data/`, y compris en cas d’échec ou
d’annulation. Le début des grandes étapes et des contrôles de tables est écrit
immédiatement. Les événements par fichier sont tamponnés et vidés lors des
notifications espacées d’une seconde ainsi qu’à la fin du travail, sans synchronisation disque
pour chaque fichier. Un arrêt brutal peut laisser un bloc commencé sans fin ;
le résumé correspond alors à la dernière session terminée.

Le profilage couvre les empreintes des archives, leur montage et leurs fichiers,
le contexte de clés, le déchiffrement, les tables décodées, les icônes et sprites,
les packages de cartes, les familles normalisées, la compression des sources,
les contrôles SQLite par table, les vérifications finales, la copie publiée et
le nettoyage. Les mesures sont des temps écoulés, incluant I/O, attente et
limitation de priorité pendant le jeu. Elles servent à sélectionner les blocs
à étudier pour une parallélisation ; elles ne mesurent pas le temps CPU seul.

Les inventaires complets des archives
calculent les SHA-256 avec deux workers maximum, ou un seul sur les machines
ayant au plus deux processeurs logiques. Les fichiers sont traités par taille
décroissante, par paires de tailles voisines, puis les résultats retrouvent
l’ordre lexicographique initial. Chaque worker lit un fichier à la fois avec
un tampon de 256 Kio ; les deux résultats en vol et les notifications de
progression restent bornés. Les threads Windows utilisent une priorité CPU
`THREAD_PRIORITY_LOWEST`, avec priorité d’E/S héritée, sans mode arrière-plan.

La progression cumulée est transmise au coordinateur pendant les gros fichiers,
et reste monotone ; les callbacks de l’application ne sont pas exécutés sur
les workers. Le coordinateur vérifie l’annulation au plus toutes les 50 ms de
son attente, tandis que les lecteurs la contrôlent entre tampons. Les threads
sont rejoints avant tout retour d’erreur ou d’annulation ; une lecture système
bloquée doit toujours se terminer. Les types, tailles et dates de modification
sont contrôlés autour de chaque lecture, puis revérifiés après la collecte des
résultats. Les liens symboliques restent refusés. Une modification détectée
interdit de retourner un inventaire exploitable.

`inventory.workers` indique les workers, fichiers, octets, tampons et politique
d’ordonnancement. `inventory.wait_worker` mesure l’attente du coordinateur ;
les durées par fichier se chevauchent entre workers, comme pour les textures.
Le test ignoré `real_parallel_inventory_matches_serial`, avec
`AETHERIS_TEST_CLIENT` pointant sur l’installation, compare les résultats complets
avec un puis deux workers en lecture seule. Le deuxième passage peut bénéficier
du cache disque ; le gain de l’import réel se mesure séparément dans les logs.

Validation native Windows du 2 décembre 2026 : les 821 archives
(89 467 567 291 octets) produisent exactement les mêmes tailles, chemins et
SHA-256 avec un et deux workers. Un passage complet prend 61,833 s avec un
worker puis 34,182 s avec deux (environ 45 % de moins). Les deux passages
utilisent le même tri par taille et une priorité CPU réduite ; le second
peut bénéficier du cache disque. Il s’agit du contrôle d’archives seul,
pas d’une mesure de l’import complet.

Les textures de cartes sont traitées par deux workers au maximum (un seul sur
les machines ayant au plus deux processeurs logiques). L’inventaire d’archives
et le mapping restent partagés en lecture ; seul le cache de noms est verrouillé.
Chaque worker traite un package à la fois dans un dossier temporaire séparé.
Le coordinateur fusionne les résultats dans l’ordre de l’inventaire, contrôle
les doublons et applique les limites globales avant de résoudre les secteurs.
Les dossiers `.texture-workers` sont supprimés à la fin ou en cas d’erreur.
Les plafonds de dimensions, de chunks d’archives, de taille par PNG et de volume
publié restent appliqués. La mémoire de travail augmente avec les deux packages
simultanés, sans file d’attente de textures ou de résultats non bornée.

Les sous-blocs `texture.*` séparent la lecture du package et du bulk, le
décryptage, la décompression, le décodage des pixels, l’encodage PNG et l’écriture.
Les durées `texture.io_bytes`, `texture.decrypt_bytes` et
`texture.decompress_bytes` sont cumulées par chunk dans des événements
`block_accumulated`, pour éviter un événement par bloc de compression. Leurs
volumes sont des octets ; ceux du décodage et de l’encodage sont des pixels.
Les sous-blocs `sprite.*` mesurent aussi la lecture PNG des atlas et l’encodage
des sprites. `maps.wait_worker` mesure l’attente du coordinateur.

Les sprites partagent désormais la résolution de leur atlas par identité
d’export cuite : package cible et hash public, ou index local explicitement
distinct. La résolution vérifie toujours les indices et dépendances du sprite ;
le premier accès vérifie l’export réel et sa classe `Texture2D`. Les accès
suivants évitent de relire ce package tant que l’atlas décodé reste en cache.
Le cache d’identités contient au plus 32 entrées et est vidé avec le cache
d’atlas existant (16 atlas, 64 Mio). Il ne conserve ni package supplémentaire
ni nouveau tampon de pixels. `images.atlas_imports` consigne son activation,
le nombre de réutilisations et les limites. Le traitement reste séquentiel.

Le test ignoré `real_atlas_import_cache_preserves_images` reçoit
`AETHERIS_TEST_CLIENT` et extrait les icônes et sprites sans puis avec
réutilisation des imports.
Il compare les octets de tous les PNG et manifestes, les alias, les comptes
et les erreurs. Les dossiers temporaires sont supprimés à la fin ; les
archives du jeu et la base publiée ne sont pas modifiées.
Validation native Windows du 2 décembre 2026 : 17 211 fichiers identiques,
dont les manifestes, 17 209 images disponibles, 2 447 sprites et 836 alias,
avec les mêmes 629 erreurs d’assets. La réutilisation évite 2 315 relectures
d’atlas ; le cumul séquentiel `images.sprite_package` passe de 23,094 s à
2,517 s, et toute l’extraction icônes/sprites de 74,060 s à 41,139 s.
Le second passage peut bénéficier du cache disque ; cette mesure ne prédit
pas le gain sur l’import complet incluant les archives, cartes et SQLite.

Les événements des workers gardent leur thread et leur horodatage d’origine,
avec des identifiants de spans uniques pour toute l’exécution. Ils sont relayés
au journal lors de la collecte : l’ordre des lignes peut différer de l’ordre
chronologique. Les durées de workers se chevauchent entre elles et avec le temps
du coordinateur ; leur somme n’est pas une durée totale d’import.

Avant le changement de compression PNG, validation native Windows du 2 décembre
2026 : l’extraction complète des cartes
prend 109,987 s avec un worker et 63,762 s avec deux. Les 221 niveaux et les
manifestes sont identiques entre les deux passages ; les 1 758 PNG correspondent
octet pour octet au catalogue déjà publié (970 139 081 octets au total), sans
erreur de texture ou de niveau. Ces mesures locales incluent le montage et les
I/O ; le second passage peut bénéficier du cache disque et ne prédit pas le gain
sur l’import complet ni sur d’autres machines.

Les textures natives utilisent maintenant le niveau DEFLATE 3 avec le filtre
Paeth, toujours sans perte. Les pixels RGBA, y compris les couleurs des pixels
transparents, restent identiques ; les octets PNG et leurs SHA-256 changent.
Les sprites découpés gardent leur encodeur actuel. La politique appliquée est
journalisée dans `images.png_encoding` et participe à la révision du modèle.
Les limites de 16 Mio par PNG, de 1 Gio par extraction et de 2 Gio pour le
catalogue restent appliquées.

Validation native Windows du 2 décembre 2026 sur les 7 727 PNG publiés : les
pixels restent identiques pour les deux réglages. Pour les 1 758 cartes,
l’encodage seul passe de 65,746 s à 30,113 s (environ 54 % de moins), et leur
volume passe de 970 139 081 à 982 223 209 octets (+1,25 %), sous la limite de
1 Gio. Cette mesure séquentielle sur les mêmes pixels ne prédit pas le temps
de l’import complet, qui inclut deux workers, les archives et SQLite.

Une extraction native complète avec ce réglage conserve 17 209 images
d’interface, 2 447 sprites, 836 alias, 221 niveaux et 1 758 textures de cartes,
avec les mêmes 629 erreurs de ressources préexistantes et aucune erreur de
carte. Les sorties représentent 1 055 249 644 octets pour l’interface et
982 223 209 octets pour les cartes, chacun sous son plafond de 1 Gio. Le test
utilise un dossier temporaire supprimé après vérification ; il ne publie pas
une nouvelle base dans le profil du joueur.

Le test ignoré `real_png_compression_profiles` compare les réglages sur un
catalogue ouvert en lecture seule. Sans option supplémentaire, il choisit
quatre images par tranche de taille et famille (cartes/autres). Avec
`AETHERIS_TEST_PNG_FULL=1`, il vérifie toutes les images. Pour comparer le
réglage initial au réglage retenu :

```powershell
$env:AETHERIS_TEST_BASELINE_DB = "$env:LOCALAPPDATA\Aetheris\data.sqlite"
$env:AETHERIS_TEST_PNG_FULL = "1"
$env:AETHERIS_TEST_PNG_PROFILE = "comparison"
cargo test --locked --profile profiling --lib --no-default-features real_png_compression_profiles -- --ignored --nocapture
```

Chaque encodage est décodé et comparé pixel par pixel. Les durées rapportées
mesurent uniquement l’encodage, sans inclure les lectures SQLite et le décodage
de vérification. La comparaison complète mesure aussi des sprites déjà découpés
pour vérifier les pixels ; leurs résultats de recompression ne prédisent pas
la taille du catalogue réel, puisque leur encodeur n’est pas changé dans le
pipeline. Le gain total et la taille SQLite finale se mesurent sur un import
complet ; les volumes des PNG ne suffisent pas à les déduire.

## Catalogues et rapports

Sous `%LOCALAPPDATA%\Aetheris` :

- `data.sqlite` : base publiée et utilisée par l’application, y compris Database ;
- `game-data-preferences.json` : installations, sélection et décisions persistées ;
- `game-data-active.json` : identité, empreinte et indication de péremption de
  `data.sqlite` ;
- `game-data-manager.lock` : verrou du coordinateur ;
- `game-data/` : espace temporaire de lecture, images, schémas, rapports et
  construction SQLite.

Après publication réussie de la base et de ses métadonnées, le contenu de
`game-data/` est supprimé. Les images sont déjà intégrées dans SQLite et restent
accessibles après ce nettoyage. Aucun catalogue supplémentaire n’est conservé
au redémarrage : l’application ouvre directement `data.sqlite`. Une lecture
suivante utilise cette base comme point de départ pour le suivi des changements.
Si le catalogue précédent a disparu depuis son inspection, la construction
continue sans historique et crée une base neuve. Un catalogue présent mais
invalide reste une erreur ; le diagnostic de fichier absent indique son chemin.
Les entrées temporaires et les rapports d’un traitement échoué restent
consultables jusqu’à la prochaine publication réussie.

Une extraction lancée par le joueur repart des archives si `game-data/` est
vide. Pour reprendre des tables déjà déchiffrées ou un catalogue dont l’export
s’est terminé, ce dossier doit contenir le point de reprise et les fichiers
correspondants. Aetheris vérifie le build, la distribution, les entrées de
configuration, la révision du lecteur et les empreintes des fichiers conservés.
Les nouveaux points de reprise s’appuient sur les métadonnées initiales des
archives et effectuent l’inventaire complet avant publication. Une reprise à la publication exige aussi
la même révision du normaliseur et le même catalogue précédent. Elle passe à
la publication après un seul inventaire. Des rapports seuls ne permettent
pas de reprendre une étape. Les points de reprise sont nettoyés après
publication et ne déclenchent aucun travail au démarrage.
Le répertoire de préparation SQLite reste plat pour respecter les limites de chemins Windows.

L’application vérifie le SHA-256, le format SQLite et l’identité du catalogue
publié au démarrage. La première inspection peut réutiliser cette vérification
pendant la même session si le chemin, l’empreinte attendue et les métadonnées
du fichier correspondent. Un fichier modifié est relu. Le calcul du SHA-256
reste optimisé dans le build debug. La recherche prépare les noms et les
facettes en arrière-plan. Le catalogue local courant est utilisé pour le client sélectionné ;
un ancien catalogue peut rester accessible avec un signalement de péremption. Le dernier
ensemble valide reste accessible pendant un traitement. Une annulation ou un
échec ne remplace pas la base publiée. Le remplacement de `data.sqlite` utilise
une copie temporaire synchronisée puis un remplacement atomique. Le SHA-256
du candidat est contrôlé pendant cette copie. Les lecteurs de
l’application utilisent directement cette base publiée.

Les données et **les noms** provenant d’un ancien client sont signalés dans
l’application, y compris dans Database. Un `data.sqlite` préexistant peut être
adopté après vérification, avec l’origine « précédent » et sans le déclarer
correspondant à l’installation courante. Si l’un des deux fichiers de
métadonnées manque, le gestionnaire reprend le rattachement conservé par
l’autre après avoir vérifié l’empreinte et l’identité de `data.sqlite`.
Sans rattachement vérifiable, la base publiée peut quand même servir de
référence à la prochaine extraction explicite de la même distribution.

**Lire le rapport local** affiche un aperçu borné à 32 Kio et 120 lignes, avec les
résultats de lecture et de couverture lorsqu’ils existent. Le chemin complet est
affiché pour consulter le reste localement. Les erreurs distinguent notamment
profil, identité, conteneur, codec, clé, contexte AppVersion, schéma, couverture,
modification de la source et stockage.

## Extraction locale et synchronisation future

Le parcours actuel fonctionne hors ligne avec le lecteur, les codecs, les schémas
et le mapping embarqués. Il ne distribue aucun catalogue préconstruit et ne
propose ni téléchargement ni import de bundles signés. La publication désigne
ici le remplacement atomique de `data.sqlite` sur le PC du joueur.

Après un échec pour schéma manquant, un nouveau lecteur compatible ou un profil
modifié rend une nouvelle tentative possible, sans la lancer. Le joueur doit
cliquer à nouveau sur **Extraire les données**, comme après une fermeture ou
une interruption. Cette règle remplace l’ancienne reprise automatique d’une
tentative acceptée, à la demande du propriétaire le 7 décembre 2026.

La [future synchronisation centrale de #45](game-data-resources.md) permettra au
premier client qui détecte un changement d’extraire et de contribuer les données
au serveur, puis aux autres clients de récupérer ces modifications. Cette API
n’est pas implémentée. Aucun envoi de fichiers du jeu, de catalogue ou de rapport
n’est effectué par le parcours actuel.

## Validation

Après retrait du parcours de bundles le 3 décembre 2026, la suite sans interface
graphique passe avec 351 tests sous Linux et 361 sous Windows ; Clippy passe
sur toutes les cibles et fonctionnalités sur les deux plateformes. Les tests
conservent la couverture des schémas embarqués, de l’extraction locale et du
dernier catalogue valide. Un cas vérifie que les anciennes préférences de
distribution sont ignorées tout en préservant la décision du joueur. Les essais
graphiques de sélection, annulation et redémarrage restent à consigner pour #46.

Les tests ciblés couvrent l’accord explicite et l’absence de reprise automatique, l’isolation des
résultats A → B → A, les chemins de profil, la détection de changements, les
contrôles de cache, la conservation de la base lors d’une publication annulée ou
corrompue et un cycle réel du coordinateur avec rapport puis annulation persistée
après redémarrage. Les tests du coordinateur utilisent de petits fichiers
synthétiques. Les ressources intégrées font aussi l’objet d’un contrôle de leur
compatibilité et de leur empreinte. Une régression exécutée sous Windows couvre
également la création du fichier SQLite et de son journal au niveau temporaire
le plus profond, puis la publication sous `Aetheris/data.sqlite`. Une erreur
d’ouverture SQLite est signalée comme un problème de stockage.

Des essais ignorés par défaut permettent de contrôler les index chiffrés réels,
de construire un catalogue complet sans profil JSON et de vérifier séparément
la normalisation d’une lecture existante. Ils reçoivent les chemins locaux par
`AETHERIS_TEST_CLIENT`, `AETHERIS_TEST_MANIFEST`, `AETHERIS_TEST_PREPARED` et
`AETHERIS_TEST_STORE`, sans chemin de développeur compilé dans l’application.
Les essais d’images utilisent aussi `AETHERIS_TEST_IMAGES`, `AETHERIS_TEST_WORK`,
`AETHERIS_IMAGE_REFERENCE` et `AETHERIS_IMAGE_NATIVE` pour vérifier l’extraction
native, l’import SQLite et les pixels face à la référence hors ligne.

Validation du 30 novembre 2026 sur le client fourni : lecture de 547 conteneurs,
2 390 fichiers extraits et 2 387 payloads décodés, contexte `2.0.11`. Le choix
automatique des traductions est vérifié parmi les catalogues des tables, de
l’interface et du démarrage : seul le catalogue lié à la table Item est utilisé.
La normalisation rejouée sur cette lecture produit 9 452 objets dans une base
de 649 695 232 octets ; `quick_check` et `foreign_key_check` réussissent. Aucun
profil de lecture manuel n’intervient dans ces essais.

Un test de publication vérifie aussi le nettoyage intégral de `game-data/`,
la conservation des images en base, le remplacement des références temporaires
dans les préférences et la réouverture directe de `data.sqlite` au redémarrage.
Il vérifie qu’un import suivant peut repartir de cette même base. Les 16 tests
du cycle local passent sous Linux et sous Windows.

Après raccourcissement des chemins de cache, les 15 tests ciblés passent aussi
nativement sous Windows, ainsi que Clippy et la compilation de l’application.
Un essai supplémentaire avec les données réelles a écrit les 9 452 items dans
la base temporaire Windows ; il a été interrompu après plus de 20 minutes dans
la dernière phase de contrôle. Cet essai complet Windows reste non validé.

La validation complète de #46 nécessite encore un parcours graphique sur un
client réel : acceptation, progression pendant le jeu, annulation, publication,
redémarrage et prise en compte d’un lecteur ou profil compatible. Les tests du coordinateur et la
compilation ne remplacent pas cette vérification.

Validation des images du 1er décembre 2026 : le parcours automatique Rust est
exécuté nativement sous Windows sur les archives fournies, sans .NET. Il extrait
2 447 sprites, 1 758 textures de cartes et 221 niveaux graphiques ; les cartes
ne signalent aucune erreur de niveau ou de texture. Le complément des textures
de compétences sans liaison de table est vérifié séparément sur ces archives.
L’import SQLite retrouve les 5 866 images disponibles de la référence hors
ligne, les 2 447 sprites et les sept paires de fonds d’items. La comparaison des
icônes vérifie les pixels ; pour les sprites et leurs alias, elle tient compte
de l’arrondi de transparence introduit par l’ancien outil Skia. Les 1 758
textures de cartes et les 221 descriptions de niveaux correspondent aussi à la
référence, pixels et placements compris. Les 295 tests
de bibliothèque passent sous Linux, et les 130 tests du domaine `game_data`
passent sous Windows. Les références à des assets absents des archives et les
matériaux qui ne sont pas des images restent explicitement signalés.


### Réutilisation du catalogue après un lancement Steam — 7 décembre 2026

Le fichier `appmanifest_3393110.acf` contient aussi des champs de suivi modifiés
sans mise à jour du jeu, notamment `LastPlayed`. L’ancienne empreinte portait
sur tous ses octets et pouvait reproposer une extraction pour le même build.
La détection rapide utilise désormais AppID, dossier installé, build installé,
langue montée et dépôts installés. Les champs de suivi et le build cible d’un
téléchargement ne sont pas assimilés au contenu déjà installé. Les chemins,
tailles et dates des archives continuent d’être surveillés.

Un catalogue valide muni de la nouvelle preuve de contenu est réutilisé sans
refaire l’inventaire SHA-256 complet des archives à chaque démarrage. Si
l’empreinte rapide change, une vérification des octets demandée par le joueur
permet de reconnaître les mêmes archives et de conserver le catalogue.
Les profils avancés modifiés restent invalidants.

Le même critère s’applique lorsque Steam réécrit le manifeste pendant une
extraction. Le normaliseur compare les champs installés et conserve le hash
brut observé pour la provenance. Avant activation, Aetheris vérifie les
empreintes des archives, les autres métadonnées et les champs installés.
Un changement de suivi seul permet la publication et le nettoyage habituel.

Pour un catalogue existant, une vérification complète après clic sur
**Extraire les données** migre les anciennes empreintes : elle réutilise le hash du manifeste conservé en base et compare
l’inventaire de toutes les archives, avec l’identité du client vérifiée. Elle
ne reconstruit pas les données métier. La provenance brute du manifeste reste
conservée. Une base altérée, un build différent ou des octets d’archives
différents ne sont pas acceptés sur le seul numéro de version.

Les régressions couvrent le lancement sans changement de contenu, les
manifestes détectés ou choisis manuellement, les changements de build/dépôt/langue,
la migration d’un ancien catalogue après clic et deux redémarrages sans
nouvelle offre d’extraction. Le maintien après une modification réelle des archives reste testé.


Validation du correctif : suite complète de 368 tests réussis, 23 ignorés ;
24 tests du cycle local réussis après les ajustements finaux, dont le redémarrage
avec un ancien catalogue et une identité client effacée par l’ancienne
invalidation. Clippy sans avertissement. Le test vérifie aussi qu’une inspection
suivante n’effectue plus d’inventaire complet des archives.

Le build Windows debug du correctif a réussi et a été déplacé vers
`~/projects/aetheris/target/windows/debug` avec la commande prescrite.
Le nouveau parcours reste à retester sur le PC de jeu.


### Extraction à lancement explicite — 7 décembre 2026

Seule la commande du bouton **Extraire les données** met une extraction en file.
L’inspection automatique vérifie les métadonnées et le catalogue existant ;
elle ne lit pas toutes les archives pour calculer leurs empreintes. Un changement
de sélection, de manifeste ou de profil et un report/une annulation retirent
les extractions encore en attente. L’accord enregistré ne vaut pas une demande
de reprise au démarrage ni à l’arrivée d’un schéma compatible.

Un test du coordinateur démarre et redémarre avec une tentative précédemment
acceptée, avec et sans attente de schéma, en simulant un jeu actif. Une
redétection ne lance rien ; le nouveau clic déclenche effectivement la tentative.
Un second test vérifie que la migration d’un ancien catalogue attend aussi
ce clic et réutilise la base, sans redécoder les fichiers identiques.


Validation du lancement explicite : 369 tests réussis et 23 ignorés pour la
suite complète ; les 25 tests du cycle local repassent après les derniers
ajustements. Clippy passe sans avertissement. Une nouvelle extraction manuelle
reste possible pour un catalogue déjà courant ; la réutilisation après
vérification concerne les anciennes empreintes ou les métadonnées modifiées.

Le build Windows debug du lancement explicite a réussi et a remplacé
`~/projects/aetheris/target/windows/debug` avec la commande prescrite.
La validation sur le PC de jeu reste à effectuer.


### Retour des sélecteurs natifs — 8 décembre 2026

Sur `epic-38`, deux risques ont été reproduits avant correction par des tests
ciblés : une détection périodique mise en file remplaçait une demande manuelle
encore en attente, et l’envoi à un coordinateur arrêté échouait sans retour
visible. Ces reproductions ne prouvent pas la cause du symptôme Windows signalé
(dialogue validé mais choix apparemment ignoré).

La page traite désormais séparément erreur native, canal du dialogue interrompu,
annulation et sélection vide/incohérente. Elle affiche immédiatement le chemin
soumis, puis un résultat associé au type et au chemin de cette demande.
Une révision quelconque du service ou la fin d’une autre tâche ne valent pas
confirmation. Un service arrêté ou indisponible est signalé près du sélecteur.
Le chemin précédent reste affiché dans les données confirmées pendant la
validation et après un rejet ou une annulation.

La validation d’un dossier choisi ne dépend plus de la recherche des autres
installations. Une détection périodique ne remplace pas une demande manuelle
en attente. Les erreurs du service sont observables même pour les anciens
appelants sans résultat de retour ; la page utilise l’envoi avec résultat.
La confirmation n’est publiée qu’après application et sauvegarde du choix.
Une nouvelle commande qui annule le contexte retire aussi les sélections
manuelles encore en file. Aucun de ces parcours ne met une extraction en file.

Dans GPUI Windows, `PathPromptOptions.prompt` définit le libellé du bouton de
validation du dialogue, pas son titre : il utilise désormais un texte court.
La source locale examinée est `gpui_windows/src/platform.rs::file_open_dialog`
à la révision Zed `1f32ec0c`. Cette adaptation n’établit pas à elle seule une
cause pour le symptôme observé.

Les tests emploient uniquement des dossiers temporaires, des archives factices
et des manifestes synthétiques. Les données du jeu et les préférences
personnelles ne sont pas modifiées. Les changements non committés du worktree
`85bf` ont été lus comme référence ; ses fichiers n’ont pas été modifiés et
aucun composant d’interface propre à l’epic #85 n’est intégré.


Validation disponible : 373 tests Linux réussis, 23 ignorés pour la suite sans
interface, puis 29 tests du cycle local réussis après le dernier contrôle des
résultats obsolètes. Les quatre tests de page GPUI passent sous Linux avec
un dialogue simulé ; l’exécutable doit être lancé avec le chargeur glibc Nix
correspondant à sa compilation dans cet environnement (un lancement direct
chargeait la libc système et s’arrêtait par SIGSEGV avant les tests).
Clippy passe sur toutes les cibles avec `ui-tests`, sans avertissement.
Les deux tests de reproduction initiale échouaient avant les corrections et
passent désormais.


Sous Windows, le code final a également exécuté nativement les dix tests ciblés
du service et les quatre tests de page, tous réussis :

```sh
cargo test --locked --lib --no-default-features game_data::local::service::tests
cargo test --locked --features ui-tests --bin aetheris ui::pages::game_data::selection_tests
```

Les tests GPUI simulent les réponses du dialogue natif ; les erreurs de dialogue
sont injectées. Aucun vrai dialogue Windows n’a été manipulé pendant cette
recette. La cause exacte du symptôme rapporté reste donc à confirmer sur le
poste concerné, malgré la reproduction et la correction des deux défauts
indépendants ci-dessus.

Le build Windows debug a réussi et a été déplacé vers
`~/projects/aetheris/target/windows/debug` avec la commande prescrite.
L’exécutable livré contient le nouveau retour de sélection pour le retest
du vrai dialogue sur le poste concerné.

### Démarrage du gestionnaire — 9 décembre 2026

Le message « Le gestionnaire de données est arrêté » signalé sur le build
profiling indique un canal de commande fermé. Il ne prouve pas l’absence d’un
exécutable externe : `Service::start` démarre le coordinateur dans un thread de
`aetheris.exe`, et `Task::Build` appelle directement le pipeline Rust. Aucun
processus d’extraction n’est lancé. Le script Windows construit désormais
explicitement les trois exécutables distribués : application, compagnon et
aide de mise à jour ; les outils CLI de diagnostic/release sont exclus.

Un test avec des préférences temporaires invalides reproduit l’arrêt du service
à l’initialisation. Avant correction, l’erreur n’indiquait pas le fichier et
une sélection suivante remplaçait sa cause par le message de canal fermé.
Désormais, les erreurs de création du dossier, de verrouillage et de lecture
ou écriture des préférences indiquent l’opération et le chemin concernés.
Une erreur fatale ultérieure reste également visible sur les commandes suivantes.

Après un échec d’initialisation, le thread conserve son canal et attend une
nouvelle commande explicite pour retenter l’initialisation. La sélection à
l’origine de cette tentative est transmise au coordinateur si le démarrage
réussit. Aucune boucle de relance périodique ni extraction automatique n’est
ajoutée. Les préférences invalides ne sont ni effacées ni réinitialisées.
Une cause persistante reste une erreur explicite ; cette correction ne permet
pas de conclure à la cause initiale sur le PC de jeu à partir du seul ancien
message générique.

Trois tests ciblent les préférences invalides (conservées octet pour octet),
la reprise après libération d’un verrou concurrent et la conservation d’une
erreur fatale d’écriture. Les reprises de sélection laissent le consentement
à `Offered` et ne créent aucun répertoire d’extraction. Toutes les fixtures
résident dans des dossiers temporaires ; aucun fichier du jeu ni configuration
personnelle n’est modifié pour ces tests.

Validation locale : 32 tests ciblés réussis (4 ignorés), Clippy tous targets
avec `ui-tests`, formatage, changelogs et diff vérifiés.

Validation native Windows : les 13 tests du service passent en debug et avec
`--profile profiling`. Les quatre tests de sélection GPUI passent également
en debug, avec dialogues simulés. Cela vérifie le mode profiling et les cas
de reprise sur fixtures ; aucune extraction complète du client réel ni
manipulation du dialogue natif sur le PC de jeu n’a été effectuée dans cette
recette.

Le build Windows profiling a réussi et a été livré avec la commande prescrite
vers `~/projects/aetheris/target/windows/profiling`. Le dossier contient
exactement `aetheris.exe`, `aetheris-companion.exe` et
`aetheris-update-helper.exe` à sa racine. Les nouveaux diagnostics sont présents
dans l’exécutable principal livré.

### Empreintes des preuves partagées — issue #86, 10 décembre 2026

Le calcul des empreintes sérialisait et parcourait à nouveau une ligne source
pour chaque entité qui la référençait. Dans le catalogue `27137957/global`, la
famille des familiers comporte 90 712 références pour 2 354 lignes distinctes.
Les références sont maintenant lues par source et position : une seule preuve
source/anglais/traduction est conservée et réutilisée pour les références
adjacentes. Le cache Rust ne contient qu’une ligne d’empreintes ; il ne retient
pas toutes les lignes ni les traductions. Le tri SQL reste à la charge de
SQLite. Les preuves de chaque entité sont toujours triées avant leur empreinte
finale : leurs multiplicité, provenance et limites de familles restent intactes.

La recherche des clés de texte réutilise également un tampon de chemin lors de
la descente JSON. Elle copie le chemin seulement quand une clé est reconnue et
ne descend pas dans les valeurs scalaires. Les chemins, indices de tableaux,
préfixes Unicode et règles des objets contenant `Value` restent identiques.
Ces deux changements n’ajoutent aucun worker ni déclenchement d’extraction.

#### Mesures ciblées Linux / WSL

Protocole : code de production de référence `600b66d`, puis code optimisé ;
profil Cargo `profiling`, `--lib --no-default-features`, sur Intel Core i7-13700
(24 processeurs logiques). Le test ignoré
`real_source_evidence_fingerprint_measurements` charge en lecture seule le même
catalogue `27137957/global`, soit 2 105 sources et 281 498 lignes utilisées par
les preuves. Le chargement/décompression est exclu des durées. Chaque groupe est
calculé trois fois dans chaque exécutable ; le tableau indique les médianes.
Les caches ne sont pas vidés et le CPU n’est pas épinglé. Les localisations du
rejeu sont vides ; un test distinct vérifie les traductions non vides et leur
modification entre appels.

| Groupe d’empreintes | Entités | Avant | Après | Réduction |
| --- | ---: | ---: | ---: | ---: |
| Recettes et quêtes | 2 937 | 82,052 ms | 47,835 ms | 41,7 % |
| Succès, titres et pass | 10 337 | 220,849 ms | 143,372 ms | 35,1 % |
| Familiers, ailes et apparences | 4 253 | 213,399 ms | 100,460 ms | 52,9 % |
| Daevanion | 6 492 | 144,736 ms | 59,478 ms | 58,9 % |
| Monde | 24 550 | 873,169 ms | 425,247 ms | 51,3 % |

Les 48 569 résultats ont exactement les mêmes empreintes avant/après, sur les
trois répétitions. Empreintes SHA-256 de la sérialisation des résultats complets
triés par groupe :

| Groupe | SHA-256 |
| --- | --- |
| Recettes/quêtes | `45f65b68a36150a45c388108017ac0a341df4501ebbc16dfdfdeb718c3f30452` |
| Succès | `e6c8e7ae2b727e07793020f4985dfd37361f455e8152df3695d8863a1300bff3` |
| Compagnons | `ef310b6585ff6173ca31c5887aae613bc933cc23a185f4103ff0bbb0d90ddc18` |
| Daevanion | `e6183fc8007ebf6958005f5f91a42eab66ebe7515207f451e78d39caa29e6a14` |
| Monde | `01ec89a32f66bbdfd3e7dc444829fc427a7122d5f0e9c31790d72f1c8b495623` |

La passe expérimentale avec seulement la réutilisation des preuves ralentissait
légèrement les empreintes monde (médiane 900 ms contre 873 ms), malgré ses gains
sur familiers et Daevanion. La réutilisation du tampon de chemins ramène ce
même groupe à 425 ms. Les résultats restent identiques aux trois étapes.

Le rejeu de la hiérarchie réelle vérifie aussi 147 529 entrées, depuis 746 lignes
sources, avec toutes les valeurs et positions identiques. Aucun gain du temps
de projection de cette hiérarchie n’est établi : les répétitions sous des charges
différentes ne sont pas une mesure comparable de l’import complet.

Les contrôles synthétiques vérifient explicitement les sources différentes à
position identique, les sources partagées entre familles et IDs, les filtres
répétés/vides/inconnus, les traductions absentes et modifiées, et les chemins de
textes imbriqués. Le format SQLite et les contrats de lecture restent inchangés.
L’empreinte existante de révision du modèle intègre ces sources modifiées ; les
règles de refus d’une comparaison entre révisions différentes restent appliquées.

Ces gains concernent uniquement les calculs mesurés. Ils ne constituent pas une
réduction démontrée du temps d’import complet, ni un avant/après comparable aux
410,07 s du client historique `26581260`. #86 reste ouverte pour les imports
complets, premier import puis réimportation, et la réactivité pendant le jeu.

Validation du code final : 294 tests de bibliothèque réussis sous Linux
(20 ignorés), Clippy tous targets avec `ui-tests`, formatage et changelogs.
Nativement sous Windows avec le profil `profiling`, les 85 tests ciblés de
projection passent (6 ignorés). Les deux tests réels ont ensuite été exécutés
explicitement sur une copie temporaire Windows du catalogue : les 15 mesures
d’empreintes retrouvent les cinq SHA-256 de référence ci-dessus et la hiérarchie
conserve ses 147 529 entrées. La copie de test est supprimée ; aucun fichier du
jeu ni configuration personnelle n’a été modifié. Les durées Windows de ces
passages ne constituent pas une comparaison avant/après Windows.

Le build Windows `profiling` de cette passe réussit et a été livré par la
commande prescrite dans `~/projects/aetheris/target/windows/profiling`.
La racine contient uniquement l’application et ses deux exécutables de mise à
jour. Pour la prochaine mesure complète de #86, lancer l’extraction explicitement
depuis ce build et conserver les journaux JSONL/résumés, le build du jeu, le
matériel et la charge ; mesurer séparément premier import et réimportation.

### Vérification des sources avant publication

Pour une extraction neuve, Aetheris relève au départ le build et les dépôts
installés, les paramètres de lecture et les métadonnées des archives (chemins,
tailles et dates). Il compare cette signature avant de lancer l’inventaire
SHA-256 complet, puis après celui-ci avant publication. Une modification
détectée bloque l’activation. Les changements de suivi Steam sont ignorés.
L’inventaire final enregistre une preuve de contenu ; sans empreinte initiale
il ne détecte pas une modification d’octets qui conserverait toutes les
métadonnées. Une reprise ou une vérification d’un ancien catalogue peut
nécessiter un inventaire dès le départ pour contrôler la preuve disponible.

### Extraction complète sur le PC de jeu — 15 décembre 2026

La trace Windows `7fa5aef48a4726292a57fb6c266581b1` confirme la construction,
la publication et le nettoyage du catalogue. Le manifeste fourni identifie
le build Steam `27280135`. Le journal se termine sur `complete`, avec
`local.publish` (24 s) puis `local.cleanup` (1 min 02 s) réussis. Le seul
refus individuel de lecture est `NavSignature.dat`, déjà hors périmètre.

La tentative a duré 1 h 27 min 58 s, nettoyage inclus. Les deux inventaires
complets ont pris 37 min 34 s et 35 min 57 s, soit environ 84 % de la durée.
Chaque inventaire a vérifié 886 fichiers totalisant 87,57 Go, avec deux
workers. Le déchiffrement a pris 40 s et l’export SQLite 4 min 34 s.
Il s’agit d’une référence de bout en bout pour #86. Cette trace ne contient
aucune reprise et ne fournit pas de comparaison avant/après sur le même client.
