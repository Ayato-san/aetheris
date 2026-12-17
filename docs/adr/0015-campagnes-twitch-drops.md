# Campagnes Twitch Drops depuis une source active et un stockage local

Aetheris consulte l’API tierce Sunkwi des campagnes Twitch Drops actives et conserve localement les campagnes AION 2 observées, plutôt que de maintenir un catalogue éditorial ou de dépendre dès maintenant d’un serveur central. Le besoin est de savoir quoi regarder pendant une campagne ; la découverte des campagnes futures et un historique antérieur à l’installation ne sont donc pas garantis. Une future API centrale pourra remplacer ou compléter cette source.

L’identité de campagne fournie par la source sert à conserver le masquage et les rappels, sous réserve de valider sa stabilité. Le catalogue vise initialement les campagnes accessibles en Europe ; une région non confirmée reste explicitement inconnue. La fraîcheur dépend du dernier scan Twitch réussi indiqué par la source, et non du seul succès du téléchargement : après 48 heures, le calendrier conserve les données datées mais le widget et les rappels sont suspendus.

Amendement du 17 décembre 2026 : le catalogue vise les récompenses de visionnage.
Le tableau source `timeBasedDrops` contient aussi des récompenses conditionnées
à un abonnement : son nom ne suffit pas à les qualifier. Les paliers avec
`requiredSubs > 0` sont exclus, même s’ils exigent aussi du visionnage. Une
campagne dont tous les paliers connus sont ainsi exclus est écartée ; une
campagne mixte conserve ses autres paliers. Une condition absente ou inconnue
reste inconnue, sans être assimilée à zéro abonnement. La même règle s’applique
aux campagnes déjà en cache, sans renouveler leur fraîcheur ni effacer leurs
états utilisateur. Les métadonnées source brutes restent conservées pour la
traçabilité. Voir la [spécification de la source](../twitch-drops.md).
