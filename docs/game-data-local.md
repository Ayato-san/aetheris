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
après redémarrage.

## Choisir les fichiers du jeu

1. Dans Steam, ouvrir **AION2 → Propriétés → Fichiers installés → Parcourir**.
   Sélectionner ce dossier dans Aetheris. Il contient `Aion2/Content/Paks` ou
   `Content/Paks`. Une sélection directe du sous-dossier `Paks` est également
   ramenée au dossier du jeu lorsqu’il est identifiable.
2. Pour une installation Steam reconnue, le manifeste est découvert dans
   `steamapps/appmanifest_3393110.acf`. Pour un dossier copié, utiliser le bouton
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

Le mapping et le schéma sont préparés automatiquement sous `game-data/bundled/`
à partir des ressources intégrées au binaire. Ils ne dépendent pas de fichiers
présents sur le poste du développeur. Aucun téléchargement n’est nécessaire pour
le build initial. Les ressources signées compatibles peuvent apporter de nouveaux
schémas. Les éléments cryptographiques intégrés sont des candidats vérifiés sur
les archives sélectionnées ; un client incompatible avec ces éléments reste
refusé. Chaque lecture reconstruit ses clés de contenu et son contexte AppVersion.
Aucun schéma d’un autre build n’est utilisé en repli.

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

Les threads ont une priorité abaissée. Lorsque le jeu est actif ou son état
inconnu, les notifications de progression ajoutent une temporisation. GPUI ne
reçoit au maximum qu’une notification toutes les 200 ms. L’annulation est
coopérative entre lectures et phases ; une opération native ou réseau déjà
bloquée peut finir après la demande. Un téléchargement annulé ne bloque plus
le coordinateur et son résultat ne peut pas activer de catalogue.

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
Les entrées temporaires et les rapports d’un traitement échoué restent
consultables jusqu’à la prochaine publication réussie. Le répertoire de
préparation SQLite reste plat pour respecter les limites de chemins Windows.

L’application vérifie le hash, le format SQLite et l’identité d’un catalogue
réutilisé. Le catalogue local courant est prioritaire sur le catalogue fourni
compatible, puis sur un ancien catalogue signalé comme périmé. Le dernier
ensemble valide reste accessible pendant un traitement. Une annulation ou un
échec ne remplace pas la base publiée. Le remplacement de `data.sqlite` utilise
une copie temporaire synchronisée puis un remplacement atomique. Les lecteurs de
l’application utilisent directement cette base publiée.

Les données et **les noms** provenant d’un ancien client sont signalés dans
l’application, y compris dans Database. Un `data.sqlite` préexistant peut être
adopté après vérification, avec l’origine « précédent » et sans le déclarer
correspondant à l’installation courante.

**Lire le rapport local** affiche un aperçu borné à 32 Kio et 120 lignes, avec les
résultats de lecture et de couverture lorsqu’ils existent. Le chemin complet est
affiché pour consulter le reste localement. Les erreurs distinguent notamment
profil, identité, conteneur, codec, clé, contexte AppVersion, schéma, couverture,
modification de la source et stockage.

## Ressources et confidentialité

Le mode initial est hors ligne. L’autorisation de rechercher les ressources est
une action distincte de l’accord d’extraction. Une importation locale signée est
également possible. Les mises à jour utilisent les contrats de signature, de
cache et de repli de [#45](game-data-resources.md). La publication du premier
canal signé de production reste nécessaire pour valider le téléchargement réel.
Aucun envoi de fichiers du jeu, catalogue ou rapport n’est implémenté.

Après un échec pour schéma manquant, l’arrivée d’un nouveau jeu de ressources
relance uniquement une extraction toujours acceptée sur les mêmes entrées. Un
report ou une annulation désactive cette reprise. Les autres échecs nécessitent
une nouvelle action explicite. Les schémas locaux sont surveillés lors de la
détection périodique ; les recherches réseau autorisées sont espacées de quinze
minutes et respectent aussi les délais de nouvelle tentative de #45.

## Validation

Les tests ciblés couvrent l’accord et la reprise conditionnelle, l’isolation des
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
redémarrage et arrivée d’un schéma compatible. Les tests du coordinateur et la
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
