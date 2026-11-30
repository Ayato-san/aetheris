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

## Profil de lecture

**Configurer la lecture…** sélectionne un fichier JSON local. Les chemins relatifs
sont résolus par rapport à ce fichier, jamais par rapport au répertoire courant.
Aucun chemin de recherche du poste des mainteneurs n’est inclus dans l’application.

```json
{
  "format": 1,
  "client": { "version": "26581260", "region": "global" },
  "archive_key_file": "archive.hex",
  "manifest_material_file": "manifest.hex",
  "steam_manifest": "appmanifest_3393110.acf",
  "schema_set": "schemas.json",
  "mapping": "mapping.usmap",
  "locale": "fr-FR"
}
```

Les deux fichiers de matériel de lecture contiennent chacun une clé de 32 octets
encodée en hexadécimal ; ils correspondent à deux usages distincts. Leurs valeurs
ne sont jamais écrites dans les préférences ni dans le rapport. Le profil ne les
incorpore pas. `client` est une déclaration vérifiée contre le manifeste Steam et
le sélecteur de distribution du client lu ; une langue ne prouve pas la région.
`steam_manifest` est facultatif pour une installation Steam reconnue. Il est
nécessaire pour une copie dont le manifeste ne peut pas être découvert.

`schema_set` et `mapping` sont facultatifs si des ressources signées compatibles
sont déjà installées. Fournis explicitement, ils désignent une paire locale
révisée ; le lecteur contrôle son empreinte, sa version et la compatibilité
client avant de l’utiliser. Il n’extrapole pas de schéma depuis un autre build.
La locale vaut `fr-FR` par défaut et doit correspondre à une entrée explicite du
jeu de schémas.

Le champ facultatif `images` désigne un répertoire d’images déjà extraites au
format du pipeline #43. Sans celui-ci, les images ne sont pas annoncées comme
extraites. Cette intégration n’effectue pas le portage complet de l’extracteur
mainteneur d’icônes et de sprites : elle ne lance pas de programme .NET sur le
poste du joueur et n’installe aucun codec implicitement.

## Traitement et annulation

Chaque exécution reçoit ses propres clés, contexte AppVersion, répertoire de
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
des entrées de configuration. Une extraction acceptée vérifie également les
empreintes complètes des archives avant et après la construction. Une
modification en cours de traitement interdit la publication.

## Catalogues et rapports

Sous `%LOCALAPPDATA%\Aetheris` :

- `data.sqlite` : copie publiée pour les futures liaisons entre fonctionnalités ;
- `game-data/preferences.json` : installations, sélection et décisions persistées ;
- `game-data/active.json` : référence vers un catalogue immuable et indication
  de péremption, utilisée par les consommateurs et la page Database ;
- `game-data/installations/<id>/catalogues/<exécution>/data.sqlite` : résultats
  locaux validés, isolés par installation ;
- `game-data/resources/<client>/` : ressources signées du client ;
- `game-data/work/<exécution>/` : entrées intermédiaires et rapports du lecteur ;
- `game-data/reports/<exécution>.json` : résultat et emplacement des diagnostics.

L’application vérifie le hash, le format SQLite et l’identité d’un catalogue
réutilisé. Le catalogue local courant est prioritaire sur le catalogue fourni
compatible, puis sur un ancien catalogue signalé comme périmé. Le dernier
ensemble valide reste accessible pendant un traitement. Une annulation ou un
échec ne remplace pas la base publiée. Le remplacement de `data.sqlite` utilise
une copie temporaire synchronisée puis un remplacement atomique. Les lecteurs de
l’application utilisent la référence immuable, publiée après cette opération.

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
après redémarrage. Ces tests utilisent de petits fichiers synthétiques, sans clé
ni archive du jeu.

La validation complète de #46 nécessite encore un parcours graphique sur un
client réel : acceptation, progression pendant le jeu, annulation, publication,
redémarrage et arrivée d’un schéma compatible. Les tests du coordinateur et la
compilation ne remplacent pas cette vérification.
