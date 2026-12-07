# Versions du client et clés d’extraction AION 2

Analyse statique du 3 décembre 2026, après mise à jour des dépôts de
`~/digging/aion-metters`, puis adaptation du lecteur Rust et tests sur fixtures.
À cette date, aucun import réel de client 2.0.14 n'avait été exécuté. Le
[complément du 5 décembre](game-data-47.md#adaptation-du-contrat-27056241global)
documente le contrat ajouté et le catalogue construit depuis l'extraction
réelle reçue. Aucune clé de contenu n'est reproduite dans cette note.

## Deux changements distincts

| Version du client | Changement observé dans les sources | Conséquence |
| --- | --- | --- |
| Avant 2.0.11 | Clé du manifeste dérivée sans version applicative. | Ancien profil de dérivation. |
| Depuis 2.0.11, associé au 11 novembre 2026 par les sources | La version entre dans la dérivation de la clé de `key_manifest.dat`, des masques et de la permutation des en-têtes. | Une seule dérivation fixe ne suffit plus. |
| 2.0.14 | Préfixe avant LZ4 porté de `0x20` à `0x30`, évolution des en-têtes de flux et conteneurs ATBK pour certaines tables. | Trouver la bonne clé ne suffit plus : il faut aussi adapter le lecteur. |

Le seuil **2.0.11** est explicitement documenté par le
[lecteur Python](https://github.com/SkeeveAN/Aion-DPS-Meter/blob/f2722a020cde87089fc0238739703cdca2bebbb0/Tools/aion2-dat/aion2dat.py#L274-L335)
et le [commit KiskEmu du 11 novembre](https://github.com/Doxylamin/KiskEmu/commit/6b039af940b33ed69185d9951523ef297d2cca16).
Le seuil **2.0.14** figure dans les
[changements de préfixe](https://github.com/SkeeveAN/Aion-DPS-Meter/commit/a010e4de1ce8fd02b05618ae18831ae79ec46943)
et [d’ATBK](https://github.com/SkeeveAN/Aion-DPS-Meter/commit/fcd331b297827cb90746a4ebd3fac056804f4e30).
Ce sont des constats des auteurs sur leurs clients ; ils ne prouvent pas que
toutes les régions ou distributions ont basculé simultanément.

## De quelle clé parle-t-on ?

La clé AES des archives PAK/IoStore et les clés des payloads `.dat` constituent
deux couches. Le changement versionné identifié ici concerne **le manifeste
des clés des tables**, pas une rotation démontrée de la clé AES des archives.
Le [parcours de montage et de déchiffrement](https://github.com/SemaAlter/Aion2_Client_Decoding/blob/46fb22f36b8556c61f9a8c60ecef688222009552/README.md#client-version)
sépare ces étapes ; ce dépôt référence un client Steam du 9 octobre 2026,
build `25800038`, et avertit seulement que les versions suivantes peuvent
changer clés ou formats. Cet avertissement ne date aucune rotation précise.

Dans le manifeste, après un préfixe de huit octets, chaque enregistrement
déchiffré comporte un identifiant de huit octets, une clé AES de 32 octets et
huit octets réservés. La dérivation observée est :

```text
Ancien profil : Kmanifest = BLAKE3(matériel_manifeste)
Profil versionné :
  contexte = BLAKE3(ASCII("AION2.TableKey.AppVersion") || ASCII("X.Y.Z"))
  Kmanifest = BLAKE3(matériel_manifeste || contexte)
```

La version n’étant pas stockée dans le manifeste, les lecteurs essaient des
versions numériques et contrôlent les huit octets réservés de tous les
enregistrements. Le Python privilégie `2.0.x`, puis cherche dans
`0.0.0`–`9.9.999`. Le contexte change également la racine des masques
d’en-têtes et la permutation de leurs quatre champs. Sources :
[manifeste KiskEmu](https://github.com/Doxylamin/KiskEmu/blob/f5e86a484bde22e90d52e11162f14b21de7e85d8/third_party/CUE4Parse/CUE4Parse/GameTypes/Aion2/Objects/FAion2KeyManifestFile.cs#L25-L104),
[dérivation et permutation Python](https://github.com/SkeeveAN/Aion-DPS-Meter/blob/f2722a020cde87089fc0238739703cdca2bebbb0/Tools/aion2-dat/aion2dat.py#L279-L347).
Ces contrôles de structure ne constituent pas une authentification cryptographique.

## Historique et limites des références

- La [PR CUE4Parse #471](https://github.com/FabianFG/CUE4Parse/pull/471)
  introduit le support versionné ; elle reste ouverte lors de cette lecture.
  KiskEmu dispose de son adaptation depuis le commit `6b039af` du 11 novembre.
  Le Python l’attribue explicitement à cette PR ; son adaptation apparaît dans
  le [commit `8717b59f` du 13 novembre](https://github.com/SkeeveAN/Aion-DPS-Meter/commit/8717b59f198fc0a9fdf5e1df88c84912ec80e003).
- La [PR CUE4Parse #492](https://github.com/FabianFG/CUE4Parse/pull/492),
  ouverte le 2 décembre, décrit le client 2.0.14 / Steam `27056241` : la
  dérivation versionnée reste applicable, mais le préfixe LZ4, l’ordre
  type/taille des flux et le type 4 / ATBK demandent une adaptation. Ses
  résultats annoncés ne sont pas reproduits ici.
- Le Python traite ces évolutions dans les commits `a010e4de`, `fcd331b2`, puis
  [ `5db3eb29`](https://github.com/SkeeveAN/Aion-DPS-Meter/commit/5db3eb29b93f7fa6f21ea3fdeea92b0ef2c4df6e).
  Le dernier annonce 24 tables ATBK prises en charge, y compris les lignes
  dépassant la taille nominale d’un bloc. La PR #492 en compte 23 : ces
  comptages ne sont pas assimilés, faute de comparaison des jeux de fichiers.
- Le checkout CUE4Parse principal, au commit `099b91b3`, conserve la
  [dérivation sans version](https://github.com/FabianFG/CUE4Parse/blob/099b91b3b673d59f83026abeb1a4a10746513d3b/CUE4Parse/GameTypes/Aion2/Objects/FAion2KeyManifestFile.cs).
  Il faut donc distinguer ce checkout, les PR ouvertes et le fork KiskEmu.
- FModelMats, au commit `effa42c5`, propose la gestion générique des clés
  d’archives dans
  [AesManagerViewModel](https://github.com/MeyouVA/FModelMats/blob/effa42c50dbe7890d1ab47d9eb642c4dd1008876/FModel/ViewModels/AesManagerViewModel.cs).
  Cette interface n’établit aucun seuil de rotation propre à AION 2.

## Conséquences pour Aetheris

Le changement 2.0.11 est **déjà traité** par `from_versioned_manifest`, les
masques et la permutation documentés dans
[la protection des données](game-data-protection.md), et implémentés dans
[protection.rs](../src/game_data/protection.rs).

L’adaptation locale du 3 décembre ajoute les préfixes LZ4 de 32 et 48 octets,
les deux ordres d’en-tête des flux, le type 4 et la normalisation ATBK fondée
sur l’index. Les fixtures indépendantes et les rejets sont décrits dans
[la protection des données](game-data-protection.md) et
[leur provenance](../tests/fixtures/README.md).

Le contrat historique reste limité au build Steam `26581260`. Le 5 décembre,
un [contrat distinct pour `27056241/global`](game-data-47.md#adaptation-du-contrat-27056241global)
a été intégré après contrôle des fichiers réels reçus : 353 tables,
24 localisations et construction du catalogue. Deux layouts sont adaptés avec
les champs non interprétés conservés sous leur empreinte. La seule découverte
d'un contexte cryptographique valide ne constitue toujours pas une déclaration
de compatibilité pour un autre build.

Pour l’epic #38, vérifier et adapter ces couches de lecture (#41/#42), avec
des fixtures de régression dans la validation #47, doit précéder la recette
#46 sur le client actuel et les mesures #86. La validation historique du build
`26581260` reste distincte de cette extension de compatibilité.


Le build Steam `27137957` est traité par un contrat distinct, vérifié sur
l’extraction réelle du 5 décembre. Son sélecteur `GLOBAL_QA_LIVECOPY` est
reconnu comme distribution globale ; les tables et localisations déclarées
restent identiques au build `27056241`. Voir la [recette #47](game-data-47.md#extraction-du-build-27137957-5-décembre).
