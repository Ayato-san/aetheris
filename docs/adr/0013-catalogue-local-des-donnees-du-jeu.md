# Catalogue extrait localement et synchronisation future des données du jeu

Statut : accepté ; décision révisée le 3 décembre 2026.

Aetheris construit son catalogue SQLite à partir des fichiers du client Aion 2 sélectionné par le joueur. Les schémas, mappings et codecs nécessaires aux clients pris en charge accompagnent le lecteur ; aucun catalogue préconstruit ni bundle de données préparé par les mainteneurs n’est requis. L’extraction reste possible sans réseau et conserve le dernier catalogue valide en cas d’annulation, d’erreur ou de changement des fichiers du jeu.

À terme, une API centrale partagera les modifications entre clients Aetheris : le premier client qui découvre des changements effectue l’extraction et contribue les résultats au serveur, puis les autres clients récupèrent les modifications correspondant à leur version du jeu. La sélection du contributeur, la validation des contributions et le contrat de synchronisation sont à définir dans #45. Cette évolution n’est pas encore implémentée et ne conditionne pas l’extraction locale. Elle concerne les données de référence du jeu ; aucun envoi des archives du jeu, des combats, des personnages ou des rapports locaux n’en découle.

L’extraction est proposée au joueur et exécutée en arrière-plan, y compris pendant le jeu ; elle peut être reportée ou annulée. Un dossier copié peut servir de source. Les clés et le contexte de lecture sont reconstruits pour chaque installation. Les versions et distributions compatibles sont déclarées explicitement : un décodage structurel réussi ne prouve pas la signification des champs.

Une publication partielle reste possible après validation des relations. Les dernières données fiables d’une famille en échec peuvent être conservées avec leur build et leur couverture signalés ; si les relations entre familles ne peuvent être garanties, le dernier ensemble cohérent reste actif. Les données périmées, y compris leurs noms, sont signalées. Les valeurs estimées ou inconnues ne sont pas présentées comme des données extraites fiables.

Cette décision remplace le repli sur un catalogue fourni et le canal GitHub de bundles signés initialement prévus dans cet ADR. La signature des mises à jour de l’application reste indépendante de cette décision. La cible détaillée et les règles de comparaison sont suivies dans [Données du jeu : cible d’extraction et inventaire](../game-data-target.md).
