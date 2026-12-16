# Catalogue extrait localement et synchronisation future des données du jeu

Statut : accepté. Décision révisée le 3 décembre 2026, puis amendée le
10 décembre pour la compatibilité des nouveaux builds Steam et le 15 décembre
pour la sélection du manifeste et la reprise du catalogue publié, puis le
16 décembre pour le suivi des différences entre profils de lecture.

Aetheris construit son catalogue SQLite à partir des fichiers du client Aion 2 sélectionné par le joueur. Les schémas, mappings et codecs nécessaires aux clients pris en charge accompagnent le lecteur ; aucun catalogue préconstruit ni bundle de données préparé par les mainteneurs n’est requis. L’extraction reste possible sans réseau et conserve le dernier catalogue valide en cas d’annulation, d’erreur ou de changement des fichiers du jeu.

À terme, une API centrale partagera les modifications entre clients Aetheris : le premier client qui découvre des changements effectue l’extraction et contribue les résultats au serveur, puis les autres clients récupèrent les modifications correspondant à leur version du jeu. La sélection du contributeur, la validation des contributions et le contrat de synchronisation sont à définir dans #45. Cette évolution n’est pas encore implémentée et ne conditionne pas l’extraction locale. Elle concerne les données de référence du jeu ; aucun envoi des archives du jeu, des combats, des personnages ou des rapports locaux n’en découle.

L’extraction est proposée au joueur et exécutée en arrière-plan, y compris pendant le jeu ; elle peut être reportée ou annulée. Un dossier copié peut servir de source. Les clés et le contexte de lecture sont reconstruits pour chaque installation. Le build Steam identifie la source et sa provenance. Une mise à jour du jeu qui conserve des formats connus doit être analysable avec le même exécutable Aetheris. Les contrats embarqués décrivent les distributions et les formats déjà étudiés. Pour un build inédit, le lecteur sélectionne un contrat compatible avec la distribution et les tables de référence lues dans le client, puis vérifie les entrées utilisées contre leurs contrats existants, dont la version de table et les empreintes exactes des colonnes. Il utilise le contexte cryptographique observé dans le client. Un décodage structurel réussi ne suffit pas à attribuer un sens à des champs inconnus. Si les vérifications échouent ou que le mapping reste ambigu, le lecteur signale le blocage et applique les règles de conservation ci-dessous.

Une publication partielle reste possible après validation des relations. Les dernières données fiables d’une famille en échec peuvent être conservées avec leur build et leur couverture signalés ; si les relations entre familles ne peuvent être garanties, le dernier ensemble cohérent reste actif. Les données périmées, y compris leurs noms, sont signalées. Les valeurs estimées ou inconnues ne sont pas présentées comme des données extraites fiables.

Le manifeste de la bibliothèque Steam contenant le jeu est prioritaire pour une
installation détectée. Un dossier copié utilise le manifeste d’origine choisi
par le joueur. Si les métadonnées locales ne suffisent plus à rattacher
`data.sqlite` à l’installation, la base reste accessible avec son avertissement
de péremption. Lors d’une extraction autorisée, elle peut servir de référence
de comparaison si sa distribution correspond à celle vérifiée dans le client.
Le suivi compare les entrées observées à la référence fiable de la même
distribution, y compris si le lecteur ou le mapping a changé. Il signale les
écarts entre les données extraites et indique les changements de profil dans
la couverture. Une entrée manquante n’est déclarée supprimée que si les profils
sont compatibles et que la lecture permet d’établir son absence.

Cette décision remplace le repli sur un catalogue fourni et le canal GitHub de bundles signés initialement prévus dans cet ADR. La signature des mises à jour de l’application reste indépendante de cette décision. La cible détaillée et les règles de comparaison sont suivies dans [Données du jeu : cible d’extraction et inventaire](../game-data-target.md).
