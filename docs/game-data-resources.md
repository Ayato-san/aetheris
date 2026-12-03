# Synchronisation centrale des données — sous-issue 45

Le périmètre de #45 est révisé le 3 décembre 2026 conformément à
[l’ADR 13](adr/0013-catalogue-local-des-donnees-du-jeu.md).
Aetheris extrait les données du client installé et conserve son catalogue local
dans `%LOCALAPPDATA%\Aetheris\data.sqlite`. La distribution d’un catalogue
préconstruit par bundles signés et le canal GitHub `game-data-global` sont retirés.
Les signatures des mises à jour de l’application restent indépendantes.

## Parcours prévu à terme

1. Un client Aetheris constate une nouvelle version ou des changements du jeu.
2. Il interroge le serveur central pour savoir si les modifications compatibles
   sont disponibles ou si une extraction doit être effectuée.
3. Le premier client chargé de cette extraction lit ses fichiers locaux et
   contribue les résultats au serveur.
4. Le serveur valide et publie ces données pour les autres clients concernés.
5. Les autres clients récupèrent les modifications et mettent à jour leur
   catalogue local de façon atomique.

## Contrats à définir avant implémentation

- Identité exacte des données : build, distribution, langue, lecteur et couverture.
- Coordination des extractions concurrentes, reprise si le contributeur échoue
  et déduplication des contributions.
- Format des modifications, référence nécessaire pour les appliquer et amorçage
  d’un client sans catalogue local.
- Validation côté serveur des contributions et contrôle d’intégrité et d’origine
  des réponses avant application locale.
- Comportement hors ligne ou serveur indisponible : le lecteur local et le dernier
  catalogue valide restent utilisables.
- Données transmises et contrôle du partage : données de référence extraites,
  sans archives du jeu, clés de lecture, combats, personnages ni rapports locaux.

## État actuel

L’API et le serveur ne sont pas implémentés. Le parcours de #46 est entièrement
local et ne dépend d’aucune publication de ressources. Les schémas, mappings et
codecs nécessaires aux clients pris en charge accompagnent le lecteur.
Le CLI `aetheris-game-data reader-profile` décrit les capacités et la provenance
du lecteur compilé ; les outils de préparation, signature, installation et
publication de bundles ont été retirés.

La validation de #45 devra couvrir plusieurs clients, la concurrence entre
contributeurs, une contribution interrompue, des modifications incompatibles ou
corrompues, la reprise et la conservation du catalogue valide en cas d’échec.
