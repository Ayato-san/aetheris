# Protection des données — lecteurs de la sous-issue 41

Le module `game_data::protection` traite les payloads déjà sortis des archives :

- manifeste de clés version 2 : dérivation BLAKE3 du matériel fourni localement,
  AES-256-ECB et entrées de 48 octets ;
- tables version 2 : AES-256-ECB puis décompression d’un bloc LZ4 ;
- tables version 3 : flot AES avec compteur little-endian sur les huit derniers
  octets, initialisés à zéro ;
- localisation protégée version 2, dont l’en-tête diffère de celui des tables ;
- branche XOR des payloads de cartes, à sélectionner explicitement par famille.

Les tailles et versions sont contrôlées avant allocation. Les payloads sont
limités à 256 Mio. Une clé manquante, une troncature, une taille incohérente ou
une version inconnue provoquent une erreur. Les payloads déchiffrés ne sont pas
considérés comme des tables valides avant le décodage avec un schéma compatible.
Les fichiers protégés par ces formats ne comportent pas ici de contrôle
d’authenticité cryptographique : une décryption réussie seule n’est pas une
validation.

Aucune clé de contenu ni ressource du jeu n’est embarquée. Une constante
de dérivation d’en-tête identifie le profil de référence ; elle ne remplace
pas le matériel local du manifeste ni les clés de contenu. `KeyRing` reçoit le matériel de dérivation par l’appelant et ne
permet pas sa sérialisation dans un rapport. AES est fourni par RustCrypto,
BLAKE3 par la bibliothèque officielle et LZ4 par `lz4_flex`.

Les tests utilisent uniquement des fichiers synthétiques. Ils contrôlent les
deux familles compressées, les clés absentes, toutes les troncatures des petits
exemples et le compteur à l’aide de deux blocs AES calculés indépendamment avec
OpenSSL. Les résultats sur le client fourni sont documentés dans [la lecture intégrée](game-data-41.md).

Les lecteurs `archives::Pak` (v11) et `archives::iostore::IoStore` (v5)
acceptent les blocs None/Oodle et les clés AES fournies localement. PAK exige
un index complet et des entrées compactes ; les entrées non compactes sont
refusées. Les indices PAK sont vérifiés par SHA-1 ; les signatures RSA des
conteneurs ne sont pas authentifiées. Les extractions conservent les hashes
SHA-256 et l’origine de chaque fichier, appliquent les patchs et suppressions,
et rendent explicite toute tentative incomplète. Aucun rapport de déchiffrement
ne constitue à lui seul une preuve de validité d’un catalogue.

Le profil supplémentaire `from_current_manifest` / `current_table` /
`current_localization` décrit les références d’octobre 2026 : préfixe opaque de
8 octets du manifeste, seeds dérivés des noms, en-têtes masqués BLAKE3, AES/LZ4
avec préfixe déchiffré de 32 octets ou flot AES avec nonce dérivé de la clé.
Le nom « current » désigne cette variante de référence, sans détection
automatique ni garantie sur les mises à jour du jeu.

L’extension du 3 décembre 2026 prend en charge les deux préfixes LZ4 observés
(`0x20` et `0x30`) pour les tables et localisations, avec décompression à la
taille brute exacte. Les flux acceptent les ordres taille/type et type/taille
uniquement si la taille correspond exactement au payload restant. Le type 4
emploie le même compteur AES que le type 3, puis exige un conteneur ATBK v1
à la position suivant l’en-tête de colonnes ; aucune recherche arbitraire de
la signature n’est effectuée.

ATBK est normalisé en en-tête de table, nombre de lignes et lignes successives.
L’index LZ4 fournit le nombre de lignes et la taille compressée de chaque bloc,
puis les tailles des lignes. Les bornes, sommes de lignes, couverture des blocs,
varints et tailles brutes sont contrôlées avant publication du résultat. Une
ligne peut dépasser les 64 Kio nominaux d’un bloc ; le plafond du payload reste
de 256 Mio et les lignes/blocs sont limités à un million. La partie de recherche
de l’index et les hashes de blocs ne sont pas interprétés ni authentifiés.

Référence : [PR CUE4Parse #492](https://github.com/FabianFG/CUE4Parse/pull/492),
commit `581646ab615005d75c490d20f297fd4f394d60f6`. Des fixtures synthétiques
indépendantes vérifient ces formats et les rejets, avec une ligne de 70 Ko.
Cela ne valide pas encore le client réel 2.0.14 / Steam `27056241` : le mapping,
les schémas et les relations métier de ce build restent à vérifier. Le contrat
embarqué conserve uniquement la compatibilité `26581260/global` ; sa révision
de lecteur inclut désormais le module ATBK. Voir [l’analyse des versions](game-data-key-versions.md).

`from_versioned_manifest` essaie le profil sans version, puis les versions
numériques `major.minor.patch` (major et minor de 0 à 9, patch de 0 à 999).
Il dérive le contexte BLAKE3 `AION2.TableKey.AppVersion` avec la version,
puis la clé du manifeste à partir du matériel local et de ce contexte. Chaque
candidat doit avoir les huit octets réservés nuls dans **tous** ses enregistrements.
Le profil sans version contrôle désormais aussi ces octets, évitant d’accepter
des clés aléatoires obtenues avec du matériel erroné. La version trouvée est
rapportée comme contexte cryptographique ; elle ne devient pas automatiquement
une identité d’installation validée. Les clés ne figurent jamais dans le rapport.

Le contexte versionné modifie la racine de dérivation des en-têtes. Les tables
compressées et L10N appliquent en plus la permutation des quatre champs obtenue
depuis cette racine : type, taille brute, taille compressée et taille alignée.
Les tables en flot conservent leur en-tête de deux champs et leur clé de masque
distincte, y compris lorsque le payload fait moins de huit octets.
Les limites de taille restent contrôlées avant AES et LZ4. Le contenu L10N est
ensuite lu par le parseur de chaînes, avec contrôle des doublons et du suffixe optionnel
de quatre octets nuls observé sur cette copie.

Cette adaptation de la [PR #471](https://github.com/FabianFG/CUE4Parse/pull/471)
(commit `6d792d8b1e1bfde4a965c3e5c0c404f68da2a67b`, non fusionnée lors de la lecture)
valide le manifeste de la copie avec `AppVersion = 2.0.11`, les 24 localisations
et, après intégration de la permutation documentée dans KiskEmu, le
déchiffrement des 370 tables, dont Skill, Item et NpcData. Les 161 WorldMap et
le fichier NavSignature étaient refusés à cette étape. La branche XOR WorldMap
a ensuite été ajoutée pour #81 ; seul NavSignature reste non pris en charge.
Le déchiffrement des tables ne vaut pas validation de leur contenu métier ; voir
[le parcours intégré et ses résultats réels](game-data-41.md).
Les cartes XOR ne sont pas considérées comme des tables métier décodées.

### Blocs compressés courts observés avec AppVersion 2.0.15

Le rapport de lecture du client `27227437` indique AppVersion `2.0.15`
et 371 erreurs de longueur sur des blocs compressés. Les en-têtes de
`Skill.dat` et des localisations anglaise et française fournis séparément
se lisent avec le même contexte. Leurs tailles alignées concordent toutes
avec un préfixe de 16 octets : la taille compressée, augmentée de ces 16
octets puis alignée sur 16, égale exactement la taille chiffrée.

Le lecteur accepte ce préfixe quand cette égalité est vérifiée et que LZ4
produit exactement la taille brute annoncée. Le choix dépend des longueurs
observées et ne requiert aucune liste de versions Steam ou AppVersion.
Les variantes de 32 et 48 octets restent prises en charge.

Le manifeste de clés fourni ensuite a confirmé AppVersion `2.0.15` et le
déchiffrement des trois fichiers réels. `Skill.dat` contient 16 284 lignes
en version de table 13 et respecte les contrats de colonnes embarqués pour
`27056241` et `27137957`. Les fichiers anglais et français contiennent
chacun 153 348 chaînes dans l’espace de noms `AION2`. Le manifeste Steam
fourni indique `27280135`. Cet essai local couvre les fichiers isolés ; la
lecture de toutes les archives et l’activation du catalogue sur le PC de
jeu restent à valider.

La variante de permutation est vérifiée contre la copie locale KiskEmu épinglée
à `8fa7095fe2566fd847fcdb81d745616135cd0a63`, fichiers
`third_party/CUE4Parse/CUE4Parse/GameTypes/Aion2/Encryption/Dat/`.
Elle partage la permutation entre tables compressées et localisations, sans
introduire le dictionnaire statique de cette référence. Les fixtures synthétiques
couvrent aussi A → B → A, les lectures concurrentes, une mauvaise permutation,
les fichiers renommés, le contexte introuvable et une queue réservée altérée
dans un enregistrement autre que le premier.

IoStore expose désormais l’empreinte SHA-256 des octets du TOC et accepte une
empreinte de référence avec `IoStore::open_with_hash` ou le dernier argument
optionnel de `probe-iostore`. Une différence est une erreur avant parsing.
Cette empreinte ne valide pas les signatures. Le rapport expose explicitement
`signatures_verified: false` et `package_dependencies_verified: false`.
Les IDs de chunks doivent être uniques dans le conteneur ; les plages physiques,
le padding AES et les tailles des fichiers doivent tenir dans chaque partition.
Les extrémités logiques doivent référencer des octets de bloc, sans atteindre
son padding. Chaque chunk extrait est limité à 64 Mio. Les tests couvrent deux
partitions avec Oodle et AES, les codecs absents, les tailles incohérentes,
les UCAS tronqués et le dépassement de cette limite.

La réévaluation de repak à `355b5f62f51959c7cc6dd5a51708646ef483065d`
confirme son périmètre PAK. Le lecteur Rust existant est conservé : ajouter son
loader Oodle optionnel introduirait une voie de téléchargement qui n’est pas
nécessaire ici. IoStore et les protections DAT restent des lecteurs distincts.
`oozextract` fonctionne hors ligne, sans DLL à préparer ni téléchargement au
montage. Un codec non pris en charge est refusé explicitement. Aucun pont
CUE4Parse natif ni module ACL n’est construit ou requis pour ces catalogues.
Unex cible Unity et n’est pas un backend Aion 2.

Références de format :
[CUE4Parse, protection DAT](https://github.com/FabianFG/CUE4Parse/tree/ec6595e/CUE4Parse/GameTypes/Aion2/Encryption/Dat),
[manifeste](https://github.com/FabianFG/CUE4Parse/blob/ec6595e/CUE4Parse/GameTypes/Aion2/Objects/FAion2KeyManifestFile.cs).
Le décodeur Oodle utilise [oozextract](https://github.com/lvlvllvlvllvlvl/oozextract)
(version verrouillée dans Cargo.lock, licence MIT). Les ressources externes
conservent leurs propres conditions de redistribution.

```sh
cargo test --locked --no-default-features --test game_data_protection
```

## Intégration du parcours de lecture

`reader::read_client` enchaîne désormais extraction PAK/IoStore et déchiffrement
avec progression et annulation coopérative. La recherche AppVersion est annulable
entre candidats. Les noms IoStore conservent leur casse pour les dérivations de
clés ; seules les identités de recherche sont normalisées. Les clés d’archives,
le matériel du manifeste et les clés de contenu gardent leurs rôles distincts.
Voir [le contrat et la validation de #41](game-data-41.md).
