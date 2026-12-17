# Widget Twitch Drops — issue #73

Ce jalon met en place le comportement de l’[ADR 0016](adr/0016-widget-drops-interactif.md)
en attendant le design demandé au joueur. Il conserve le filtrage des récompenses
de visionnage de l’[ADR 0015](adr/0015-campagnes-twitch-drops.md).
Le calendrier #72 et les rappels #74 ne sont pas ajoutés par ce jalon.

## État actuel

La page Overlay Editor apparaît sous Accueil. Le widget Drops est retiré par
défaut ; un ajout explicite et sa position/taille sont enregistrés dans
`overlay.json`. Les fichiers anciens contenant seulement `compass` restent
compatibles et n’ajoutent pas Drops. L’activation de la boussole reste ignorée :
cette page ne démarre aucune capture réseau.

Le runtime est conservé pendant les changements de page et recréé au démarrage
après le chargement des paramètres. Il lit le même service que les futurs
calendrier et rappels, dont le cache contient déjà les décisions utilisateur.
Le widget est absent en jeu sans campagne admissible. L’aperçu de l’éditeur
utilise exclusivement des données fictives, identifiées comme telles, même
si la source réelle est indisponible ou si le widget est retiré.

`overlay::drops::Widget` calcule sa liste à partir de la date courante et du
snapshot : campagnes actives, source fraîche, région admissible, présence dans
la source et absence de masquage. L’expiration s’applique sans nouvelle réponse
HTTP. L’ordre est la fin UTC croissante puis l’ID, indépendamment de l’ordre
des réponses. L’ouverture sélectionne la première campagne ; une actualisation
conserve la sélection si elle existe encore. Masquer ou perdre une sélection
passe à la première restante ; perdre toutes les campagnes ferme la popup.
Une campagne ultérieure non masquée rétablit le bouton sans ouvrir la popup.

`Service::set_hidden(id, bool)` modifie uniquement le masquage contre le dernier
état durable, sans remplacer la région ni les rappels. La réponse confirme la
sauvegarde SQLite et la publication du snapshot partagé. Le présentateur attend
cette confirmation : une erreur laisse la campagne visible et affiche l’erreur.
Les décisions survivent au retrait/réajout du widget, à un changement de titre
ou de dates, à une disparition/réapparition et au redémarrage. La future fiche
calendrier peut utiliser cette même méthode avec `false`, sans activer le widget.

## Présentateur Windows provisoire

Une fenêtre Win32 dédiée, sans activation et sans transparence aux clics,
intercepte toute sa surface visible. Elle suit uniquement le client AION 2
reconnu au premier plan en release. En debug, elle utilise le sélecteur commun
de processus de `widget-foundation`, y compris la vérification de l’instance
du processus plutôt que du seul PID. Le bouton affiche le nombre de campagnes ; la popup
contient la navigation entre campagnes, les noms et paliers, le temps de
visionnage, les conditions connues et le lien officiel. La molette fait défiler
les récompenses. Le second clic sur le bouton, Échap, un clic extérieur ou la
perte du premier plan ferment la popup. Les clics extérieurs sont observés sans
capture, injection ou renvoi synthétique : l’entrée originale reste destinée
au jeu. La validation effective dépend du comportement Windows et du jeu.

La position relative est bornée à la zone cliente et la taille est configurable
de 50 à 200 %. Ces contrôles sont provisoires : le choix de cible est partagé
avec la fondation commune, mais les paramètres restent isolés dans `Config`
pour leur future intégration complète. Leur écriture recharge les préférences
les plus récentes des autres widgets avant de remplacer uniquement le bloc Drops.

## Tester sans le jeu (build debug Windows)

1. Ouvrir Overlay Editor et activer le widget Twitch Drops.
2. Dans « Processus cible de l’overlay (debug) », choisir un processus avec une
   fenêtre visible, puis mettre cette fenêtre au premier plan. « Actualiser »
   renouvelle la liste. « Aion 2 (automatique) » rétablit la cible normale.
3. En l’absence de campagne admissible, activer « Afficher une campagne fictive
   dans le widget (debug) ». Le bouton et la campagne portent une mention fictive.
4. Tester ouverture, fermeture et masquage. Un masquage fictif reste uniquement
   en mémoire ; désactiver puis réactiver la campagne fictive le réinitialise.

Les commandes sont regroupées sous « Test sur la fenêtre cible (debug) », avant
la section « Aperçu dans l’éditeur ». Le bouton Drops de ce dernier ouvre
uniquement l’aperçu interne ; il n’active pas les données fictives de la fenêtre
cible. Le bouton de test affiche « Désactiver la campagne fictive (debug) »
une fois les données fictives activées sur cette fenêtre.

La cible sélectionnée et l’activation des données fictives ne sont pas
persistées. La simulation ne modifie ni les données source, ni la fraîcheur,
ni les rappels ou le masquage des campagnes réelles. Elle ne s’affiche pas si
le widget est retiré. Ces commandes sont absentes des builds release.

## À terminer après réception du design

- Appliquer le design définitif du bouton, des onglets et de la popup.
- Charger et afficher les images des récompenses avec repli en cas d’échec ;
  le présentateur actuel utilise toujours une alternative textuelle.
- Adapter les textes longs, les grands nombres d’onglets et les paramètres au
  système commun des widgets.
- Relier la fiche et le réaffichage du calendrier après #29 et #72.
- Tester en jeu Windows : interception complète, clic extérieur transmis,
  Échap sans prise de focus, molette, multi-écrans/DPI, placement et reprise
  après disparition ou péremption des campagnes. Aucune validation réelle de
  ces interactions n’est revendiquée par les tests automatisés.

L’issue #73 reste donc en cours. Les tests de domaine couvrent sélection stable,
simultanéité, masquage, retrait/réajout, expiration hors ligne, réapparition,
données manquantes, persistance et indépendance des rappels.

## Vérification native contrôlée

Le test Windows `debug_overlay_is_visible_and_painted_on_a_selected_process`
ouvre brièvement une fenêtre hôte, la choisit comme cible debug, active les
données fictives, puis vérifie la visibilité et un pixel de fond peint par le
véritable thread du widget. Il rétablit ensuite la fenêtre précédemment active.
La vérification impose aussi la bande TOPMOST, le résultat de `WindowFromPoint`
et un pixel du bureau composé, plutôt que le seul contenu du DC de la fenêtre.
Il est ignoré par défaut car il utilise le bureau interactif :

```sh
cargo test --locked --lib --no-default-features debug_overlay_is_visible_and_painted_on_a_selected_process -- --ignored --nocapture
```

Cette vérification a réussi le 17 décembre 2026 sans AION 2. Elle confirme le
rendu sur une fenêtre de test ; elle ne reproduit pas à elle seule une sélection
de navigateur, son plein écran, les clics ni la configuration de l’utilisateur.

Le contrôle sur l’instance réelle a ensuite montré un retour réussi de
`SetWindowPos` sans le style TOPMOST, le navigateur recevant les points censés
appartenir au widget. La promotion avec `SWP_NOSENDCHANGING` et
`SWP_NOOWNERZORDER` a rétabli le style et permis une capture visible du widget
sur Zen Browser. Le correctif appartient au
[socle natif commun](overlay.md#fenêtres-natives-communes), sur
`widget-foundation`. Le présentateur Drops utilise `overlay::native::Window`
en mode interactif pour la création, le placement, le traitement borné des
messages et la destruction ; il conserve ses données et ses actions propres.
