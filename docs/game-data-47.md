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

Cette intégration ne valide pas le parcours réel 2.0.14 / Steam `27056241`.
La recette des issues 41 et 42 est différée par le propriétaire du projet.
L’issue 47 reste ouverte pour cette recette, la comparaison indépendante du
nouveau client, le parcours graphique et la vérification des familles et des
relations réellement prises en charge. La résolution des événements d’application
d’états attend un décodage réseau et une correspondance indépendamment établis.
