# Widget Drops interactif dans l’overlay

Le widget Twitch Drops est ajouté volontairement par le joueur et reçoit directement les clics, contrairement aux widgets d’overlay qui laissent passer la souris vers le jeu. Cette exception permet de consulter en jeu une fenêtre de récompenses à onglets et de masquer individuellement les campagnes ; le widget et sa fenêtre interceptent les clics sur leur surface visible. Le masquage d’une campagne reste indépendant du retrait du widget et des préférences de rappel.

## État de l’implémentation — 17 décembre 2026

La logique de sélection, de visibilité et de masquage est indépendante du rendu.
L’Overlay Editor est réouvert pour Drops seul, sans réactiver la boussole ni la
capture réseau. L’aperçu est fictif et ne modifie pas le catalogue réel. Le
design fourni par le joueur, le rendu des images et les essais interactifs
Windows restent à intégrer ; le présentateur natif actuel est provisoire.
Le périmètre implémenté et les validations restantes figurent dans
[la spécification du widget](../overlay-drops.md).
