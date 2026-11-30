# Ressources signées — sous-issue 45

Les ressources du jeu ont une révision indépendante des versions de
l'application. Un bundle contient `resources.json`, sa signature Ed25519 brute
`resources.sig` et les fichiers déclarés. La signature porte sur les octets
exacts du manifeste, dont la révision, les couples client/région, chemins,
SHA-256, tailles et types de fichiers.

Le moteur sait préparer, signer, télécharger, vérifier et installer ces bundles.
Un premier bundle réel est préparé localement pour `26581260 / global`.
**Sa signature de production et sa publication initiale restent à exécuter** :
le canal GitHub `game-data-global` n'existait pas lors de la vérification.
Le raccordement au worker et au démarrage de l'application appartient à #46.

## Préparation hors ligne

```sh
aetheris-game-data reader-profile > reader.json
aetheris-game-data prepare-resources plan.json bundle
aetheris-game-data archive-resources bundle aetheris-game-data-unsigned.zip
```

La préparation ne crée ni clé ni signature de test. `plan.json` donne les
sources explicitement ; les chemins relatifs sont résolus depuis ce fichier :

```json
{
  "revision": 1,
  "compatible_clients": [{ "version": "26581260", "region": "global" }],
  "files": [
    { "source": "data.sqlite", "path": "data.sqlite", "kind": "catalogue" },
    { "source": "steam.schemas.json", "path": "schemas.json", "kind": "schema_set" },
    { "source": "client.usmap", "path": "mapping.usmap", "kind": "mapping" },
    { "source": "reader.json", "path": "reader.json", "kind": "reader_profile" },
    { "source": "reader-notices.txt", "path": "NOTICE.txt", "kind": "notice" }
  ]
}
```

La sortie doit être un dossier neuf. Les copies sont bornées, contrôlées et
synchronisées avant le renommage final. Les sources, clés, mappings et lignes
du jeu ne sont pas ajoutés à Git. Le bundle est préparé avec le même catalogue
métier que #43, sans nouveau format SQLite ni migration.

Les limites sont **64 Kio par manifeste, 2 Gio par fichier et 4 Gio par bundle**.
Les fichiers SQLite réels de #43 dépassent l'ancienne limite de 512 Mio ; les
copies et téléchargements se font en flux. Les lecteurs de JSON gardent leurs
propres limites plus petites. Les chemins sont relatifs, sans traversée,
liens symboliques, collisions de casse, noms réservés Windows ni conflit entre
un fichier et son sous-dossier. Les noms du manifeste et de la signature sont
réservés indépendamment de la casse.

## Contrôles métier et de lecture

Types acceptés : `schema`, `schema_set`, `mapping`, `catalogue`,
`reader_profile`, `notice`.

- Le `schema_set` doit déclarer les clients pris en charge et correspondre au
  lecteur, à la protection et au contexte AppVersion. Le mapping de même
  empreinte doit être présent ; son parsing et ses layouts sont vérifiés.
- Un catalogue métier doit porter l'application ID Aetheris et le format 18,
  avoir les tables et colonnes attendues, une identité vérifiée et la preuve
  `pipeline.schema_set` correspondante. Le contrat embarqué doit correspondre
  à celui utilisé pour le construire. `quick_check` et `foreign_key_check`
  doivent réussir ; les sidecars SQLite non vides sont refusés.
- Le format d'import revu de #44 reste également accepté comme catalogue.
- Un mapping seul reçoit un contrôle d'intégrité ; cela n'établit pas sa
  compatibilité avec un client quelconque.
- Les notices sont conservées comme fichiers signés, sans exécution.

Le profil `reader.json` décrit les capacités réellement présentes : lecteur
Rust, décodeur exact, empreinte du `Cargo.lock`, codecs intégrés
`oozextract 0.5.7` et `lz4_flex 0.11.6`, absence de DLL externe, d'ACL, de
repak et de dépendance .NET en production. Une modification d'une dépendance
GUI dans le lockfile n'invalide pas à elle seule la compatibilité du lecteur ;
les versions des codecs et la révision du décodeur restent contrôlées.

La référence KiskEmu est la copie vendored au commit
`8fa7095fe2566fd847fcdb81d745616135cd0a63`, arbre CUE4Parse
`11aab6111219ea72a0bf831008cbaeb5b06a9b12`. Cette identité inclut ses fichiers
Aion 2 modifiés et son writer supplémentaire ; la seule base amont ne les
reproduit pas. C'est une référence de format, pas un binaire fourni au joueur.

Le convertisseur d'icônes des mainteneurs reste épinglé séparément à CUE4Parse
`4d2301a8eb129f593f1c76ff82612400801f1a94`, avec les modifications de dépendance
`Microsoft.Bcl.Memory=10.0.15` et `CentralPackageTransitivePinningEnabled=true`.
Il n'est pas distribué dans ces ressources. Aucun sous-module ACL/RTM ni pont
natif n'est construit ici ; le clone récursif voisin et la copie vendored ne
sont pas confondus. Il n'y a donc pas de capacité ACL à prétendre validée.

Le lecteur d'archives utilise les codecs Rust verrouillés, sans téléchargement
Oodle et sans DLL propriétaire. Les formats inconnus restent refusés. Les
notices et textes de licences de ces dépendances sont dans
[`reader-notices.txt`](../resources/game-data/reader-notices.txt). Ces notices ne
constituent pas une licence des données, images ou mappings du jeu. Les profils
restent Unreal/Aion 2 ; aucune base Unity `.tpk` n'est nécessaire.

## Signature et publication indépendante

Les outils utilisent la clé publique compilée `AETHERIS_PUBLIC_KEY`. La commande
de signature lit `AETHERIS_SIGNING_KEY` uniquement dans l'environnement du
signataire et exige qu'elle corresponde à cette clé publique. Aucun mode ne
contourne la vérification du client :

```sh
aetheris-game-data sign-resources bundle
aetheris-game-data verify-resources bundle
```

Le workflow manuel [.github/workflows/game-data.yml](../.github/workflows/game-data.yml)
utilise l'environnement protégé `release` et les mêmes clés que les programmes.
Il s'exécute depuis `main`. Les sources Rust, le lockfile et les contrats
versionnés sont extraits avec des fins de ligne LF sous Windows comme sous
Linux, afin de préserver leurs empreintes.
Il reçoit le tag source d'une archive relue, son SHA-256 explicite, la révision
attendue et le canal. L'archive doit s'appeler `aetheris-game-data-unsigned.zip`.
Elle est décompressée vers un dossier neuf, avec contrôle des bornes, des
entrées déclarées et des hashes, puis toutes les ressources sont vérifiées
avant signature.

La publication crée une révision `game-data-global-rN` immuable et actualise
le canal `game-data-global`. Elle ne modifie ni la version de l'app ni ses tags
SemVer. Les assets GitHub utilisent des noms plats. Le script authentifie le
manifeste déjà présent sur le canal avant de contrôler sa révision. Les
payloads sont envoyés avant le manifeste et la signature ; une interruption
intermédiaire fait échouer la vérification des clients, qui gardent leur
bundle précédent. Une révision publique existante n'est pas réécrite ; sa
signature peut permettre de reprendre une actualisation du canal interrompue.

La commande de staging et celle de vérification des seules métadonnées sont
également utilisables manuellement :

```sh
aetheris-game-data stage-resources aetheris-game-data-unsigned.zip SHA256 nouveau-bundle
aetheris-game-data verify-resource-manifest bundle
```

`verify-resource-manifest` authentifie uniquement le manifeste. Elle ne certifie
pas la présence ou l'intégrité de ses payloads, contrairement à
`verify-resources`.

## Installation, téléchargement et repli hors ligne

```sh
aetheris-game-data install-resources bundle ressources identity.json
aetheris-game-data update-resources auto ressources identity.json
aetheris-game-data update-resources auto ressources identity.json offline
aetheris-game-data update-resources auto ressources identity.json force
aetheris-game-data resource-status ressources
```

`auto` sélectionne le dépôt de distribution de l'application et
`https://github.com/<dépôt>/releases/download/game-data-<région>/`.
Une URL HTTPS de dossier explicite peut le remplacer. Les identifiants de
connexion, query strings, fragments et HTTP sont refusés ; les chemins des
fichiers sont ajoutés comme segments d'URL, jamais comme redirection arbitraire.
Les requêtes ne contiennent aucun fichier, rapport ou clé du jeu.

Le moteur télécharge le petit manifeste et sa signature, vérifie leur origine,
la compatibilité et la révision, puis seulement les payloads déclarés. Une
révision déjà installée et intacte ne déclenche pas leur téléchargement. Les
lectures en flux contrôlent les tailles, hashes et annulations. Les connexions
ont un délai de 10 secondes et la requête entière de 30 minutes ; une lecture
réseau bloquée reste soumise à ce dernier délai. L'appel doit rester dans le
worker, pas dans le rendu de l'interface.

Les fichiers sont installés sous `versions/<hash-du-manifeste>/`. Seul le
remplacement atomique d'`active.json` active le bundle, sous verrou. Les anciennes
versions restent présentes. Une révision plus ancienne ou réutilisée avec un
autre contenu est refusée. La preuve signée de la révision précédente doit aussi
correspondre au hash de son pointeur ; ses payloads peuvent être corrompus sans
empêcher une nouvelle révision signée de les réparer.

Le résultat indique `updated`, `current`, `deferred`, `offline` ou `unavailable`,
avec le dossier utilisable, la révision, l'éventuel catalogue correspondant au
client et l'erreur. La sélection de catalogue contrôle l'identité propre de
chaque SQLite, même si le manifeste couvre plusieurs clients. Elle ne nécessite
pas les fichiers du jeu. Les ressources fournies restent immuables ; cet appel
ne remplace pas le catalogue extrait dans `%LOCALAPPDATA%\Aetheris\data.sqlite`.
La priorité local/fourni est à raccorder dans #46.

Les stores doivent être distincts par client et canal fonctionnel. Une mise à
jour active remplace le bundle complet de son store ; un canal de schémas seul
n'est pas un catalogue fourni. Le canal initial global contient les deux.
L'API accepte un store explicite afin de garder ces ensembles cohérents.

La lecture du cache recontrôle signature et fichiers sans réseau. Après une
vérification réussie, le prochain contrôle est prévu une heure plus tard ; après
échec, quinze minutes plus tard. Le fichier local `check-<hash>.json` porte ce
délai par client/canal, sans conférer aucune authenticité. `force` ignore le
délai, `offline` ne tente aucune connexion. L'application doit rappeler le moteur
au démarrage et périodiquement (#46) ; aucun thread caché n'est lancé par l'API.

## Validation

Les tests distinguent les fixtures de transport, la validation du bundle réel
et les lectures du client. Ils couvrent signatures, corruption, troncature,
dépassement de taille, mauvaises identités, rejeu, annulation, nettoyage du
staging, absence de réseau, vérification différée, reprise et utilisation du
catalogue sans client installé. Les tests de publication contrôlent l'ordre
d'envoi et le refus d'une révision plus ancienne avant tout upload.

```sh
cargo test --locked --no-default-features --test game_data_resources
python3 -m unittest discover -s scripts -p 'test_game_data_publication.py'
```

Le passage réel prépare cinq fichiers pour `26581260 / global`, dont
`data.sqlite` de **1 872 764 928 octets**, depuis le catalogue validé par #43.
Le contrat et le mapping ont les mêmes empreintes que cette extraction.
Les preuves locales sont sous `target/game-data-validation/resources-45-*`.
Aucun manifeste de test n'est distribué comme catalogue officiel. La publication
HTTPS réelle et son installation sur un poste de joueur restent à vérifier ;
les validations de décodage client antérieures #41/#42/#43 et la future #47 ne
sont pas remplacées par ces tests de signature ou par une compilation Windows.

Dernière validation du code : **372 tests Linux réussis, 4 ignorés** ;
**31 tests ciblés Windows réussis**, dont les 14 cas de ressources et les
tests de schémas/archives ; **34 tests Python réussis** pour les outils de
publication et les scripts existants. Clippy passe sans avertissement, y
compris avec toutes les fonctionnalités sous Windows. L'application et le CLI
Windows sont compilés dans `target/windows/debug/`. Aucun test graphique n'est
déduit de ces compilations.

L'archive locale à relire est
`target/game-data-validation/aetheris-game-data-unsigned.zip`,
de **1 303 221 573 octets**, SHA-256
`2e79e4938391c840703e57c0da349ecaa58cc9240493dbae252f44cf0f524334`.
L'audit indépendant `resources-45-archive-validation.json` vérifie les cinq
entrées décompressées contre le manifeste. Elle est volontairement **non
signée** et ne peut pas être installée par un client de production dans cet
état. Sa préparation et son audit ne publient rien et ne remplacent pas la
base du joueur. Les logs sont sous `target/resources-45-*.log`.
