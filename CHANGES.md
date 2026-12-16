# Notes de version stables d’Aetheris

## PENDING

### Add

- La fiche d’un objet affiche dans **Obtention** les changements observés des
  sources de butin, avec les builds et les limites de comparaison.

- Historique des combats : résolution des noms par le catalogue local avec
  traductions, provenance et signalement des données potentiellement périmées.
  Regroupement des variantes de charge et effets dépendants selon les liens
  explicites du client.

- Historique expérimental des combats dans **Enregistrement → Historique** :
  analyse d’une capture importée, choix de la cible et du joueur local, puis
  enregistrement d’un bilan consultable même après suppression de la capture.
  Les dégâts, le DPS et les indicateurs par compétence sont regroupés dans un
  tableau unique, avec les indicateurs de coups affichés en pourcentage.

- Service Windows de capture réseau, installé et configuré par l’assistant,
  permettant de capturer le trafic du jeu sans lancer Aetheris en administrateur.

- Installeur Windows avec raccourcis au choix et mises à jour sans nouvelle
  demande administrateur. Une mise à jour attend la fermeture d’Aetheris dans
  toutes les sessions Windows. Le ZIP reste disponible pour l’installation manuelle.
- Pour une installation via l’assistant, référence Engine.ini propre à chaque
  utilisateur, avec import facultatif depuis un ancien dossier ZIP. La
  désinstallation conserve les données personnelles et les réglages du jeu.

- Fenêtre de progression pendant l’installation des mises à jour, avec les
  étapes en cours et un redémarrage automatique. Tenter de relancer Aetheris
  pendant l’installation affiche cette fenêtre sans ouvrir une seconde instance.

- Première version d’Aetheris pour Windows, avec un éditeur des réglages
  d’Aion 2 accessible depuis la navigation latérale.
- Détection automatique du fichier `Engine.ini`, avec sélection manuelle si
  nécessaire. Les réglages sont regroupés en 13 catégories et accompagnés
  d’explications, de leur valeur actuelle et de conseils de configuration.
- Application des réglages conseillés ou retour à l’état d’origine, par
  catégorie ou pour l’ensemble du fichier. Les commentaires et les réglages
  personnels non concernés sont conservés.
- Enregistrement automatique des réglages, avec vérification des valeurs
  saisies. Une saisie invalide reste disponible pour correction et empêche la
  fermeture de l’application tant qu’elle n’est pas corrigée.
- Conseils tenant compte de la carte graphique et de l’écran du jeu. La carte
  graphique peut être corrigée manuellement ; la résolution conseillée n’est
  appliquée que sur demande.
- Affichage de l’état d’Aion 2 dans la barre de titre. Les réglages restent
  consultables mais leur modification est bloquée pendant que le jeu tourne
  ou lorsque son état ne peut pas être déterminé. Après enregistrement,
  `Engine.ini` est protégé en lecture seule.
- Compagnon de lancement proposant un diagnostic en cas de crash ou d’échec
  au démarrage, avec accès au journal local et possibilité de relancer Aetheris.
  Un nouveau lancement active la fenêtre déjà ouverte.
- Mises à jour avec choix entre les canaux stable et préversion depuis le
  numéro de version affiché dans la barre latérale. Les fichiers téléchargés
  sont vérifiés avant installation et les données personnelles sont préservées.
- Réparation des fichiers de l’application endommagés et possibilité de revenir
  à la version précédente si une installation échoue ou si l’application
  plante au premier lancement après une mise à jour.

### Modify

- Le catalogue local s’ouvre plus vite en mode debug. Aetheris évite de relire
  le même catalogue juste après sa vérification et prépare plus vite la recherche.

- Extraction locale : un seul inventaire complet des archives à la fin
  d’une extraction neuve, après vérification rapide de l’installation Steam.

- Extraction locale : au clic de relance, reprise du catalogue construit ou
  des tables déjà déchiffrées si l’installation est toujours identique.

- Calcul des empreintes du catalogue accéléré par réutilisation des preuves des
  lignes sources partagées et des tampons de chemins de traduction, avec les
  mêmes empreintes de contenu et de traduction.

- Rendu du contenu visible partagé entre les pages Accueil, Engine.ini et
  Design System, ainsi que les tables, les listes Combat et les options des Select.

- Défilement d’Engine.ini accéléré : seules les catégories visibles sont rendues,
  en conservant les brouillons et le focus des champs hors écran.

- Suppression du déclenchement différé après saisie dans les champs de recherche ;
  la recherche attend la validation du champ.

- Les listes Select se ferment au clic extérieur, y compris juste à côté du champ.

- Barres de défilement au style Penpot affichées automatiquement quand le
  contenu dépasse son conteneur, dans les pages, les listes, les tableaux et
  les panneaux, avec déplacement à la souris.

- Les composants du design system reprennent les styles Penpot : couleurs,
  dimensions, focus, survol et police Montserrat intégrée. Leur apparence est
  centralisée dans un fichier de tokens JSON modifiable.

- Interface Engine.ini harmonisée : contrôles partagés, thème sombre neutre et
  focus visible au clavier. Les champs se valident avec Enter, Tab ou en quittant
  le champ ; attendre deux secondes ne suffit plus à appliquer une saisie.
- En cas d’échec de sauvegarde, les valeurs validées restent affichées et une
  action permet de réessayer. Escape annule le brouillon d’un champ.

### Fixes

- Catalogue local : suivi des écarts entre exports même après un changement
  de lecteur ou de mapping, avec indication des limites de la comparaison.

- Extraction locale : lancer le jeu pendant l’import ne bloque plus la
  publication lorsque Steam modifie uniquement ses informations de suivi.

- Extraction locale : prise en charge des blocs compressés à préfixe court
  dans les tables et les traductions.

- Catalogue local : un nouveau build Steam peut être extrait avec le même
  exécutable lorsque ses tables correspondent aux formats pris en charge.

- Historique des combats : les variantes regroupées conservent uniquement les
  identifiants réellement observés dans la fenêtre sélectionnée, même sans
  catalogue. Les avertissements de catalogue sont actualisés après une nouvelle
  résolution sans effacer les limites du décodage de la capture.

- Données du jeu : les erreurs de démarrage conservent leur cause et le chemin
  concerné. Une nouvelle sélection ou recherche peut retenter l’initialisation
  sans relancer Aetheris. L’extraction reste intégrée à l’application principale.

- Données du jeu : les sélections manuelles affichent le chemin pendant sa
  validation, puis le résultat ou l’erreur près du sélecteur. Une annulation
  conserve le choix précédent ; la détection automatique ne remplace plus
  une sélection en attente. L’extraction reste soumise au clic explicite.

- Extraction locale : chaque tentative attend le clic sur « Extraire les données ».
  Aucune reprise automatique au démarrage ou après mise à jour des schémas ;
  les vérifications complètes des archives attendent également ce clic.

- Catalogue local : un lancement du jeu sans mise à jour ne redemande plus
  l’extraction lorsque Steam modifie seulement les informations de suivi du
  manifeste. Le catalogue existant est conservé après vérification du contenu.

- Catalogue local : reconnaissance de `GLOBAL_QA_LIVECOPY` et contrat du build
  Steam `27137957`, avec les chemins exacts de son extraction.

- Catalogue local : prise en charge du contrat Steam `27056241/global` (2.0.14),
  en conservant séparément celui de l’ancien build.

- Lecteur des données du jeu : prise en charge des nouveaux préfixes LZ4 et
  conteneurs de tables ATBK introduits en 2.0.14. L’activation d’un nouveau
  build reste conditionnée à la validation de ses schémas.

- Capture Windows : demande d’un tampon de réception de 8 Mio par interface
  pour mieux absorber les rafales ; affichage de la taille réellement accordée.

- Capture réseau : maintien de la réception pendant une analyse longue pour
  éviter une coupure de la connexion au service. Les erreurs de cette liaison
  locale sont désormais identifiées dans le diagnostic.

- Capture réseau : détection du jeu lancé avec un autre compte administrateur
  dans la même session Windows, sans devoir élever Aetheris.

- Réparation et mise à jour Windows : attente de la fermeture effective des
  programmes avant leur remplacement, pour éviter les erreurs d’accès refusé
  sur les exécutables. Une relance pendant l’installation ne garde plus le
  compagnon bloqué en arrière-plan ; les processus encore ouverts sont indiqués.

- Correction de l’installation du service de capture lors d’une mise à jour
  automatique depuis une ancienne version ; son absence ou un échec de démarrage
  produit désormais un message précis.
