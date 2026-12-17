# Socle commun des widgets d’overlay

## Fenêtres natives communes

`overlay::native::Window` possède la fenêtre Win32 et la détruit sur son thread
de création. Le présentateur texte et les présentateurs personnalisés utilisent
la même création de fenêtre et le même placement ; ils conservent leurs propres
données de dessin, leurs actions et leur politique de capture.
Les présentateurs personnalisés obtiennent la cible via
`overlay::current_target_bounds()`, qui applique la même sélection debug et les
mêmes vérifications de premier plan que les fenêtres communes.

`create` initialise une fenêtre cachée, layered, TOPMOST, sans activation et
absente de la barre des tâches. `Input::Passthrough` laisse passer les clics ;
`Input::Interactive` les conserve pour le présentateur. La procédure fournie doit
supporter la création avant l’attachement des données utilisateur, qui restent
valides jusqu’à la destruction du propriétaire natif.

`show(WidgetBounds)` applique la position sans activation ni changement de l’ordre
des propriétaires, puis vérifie effectivement le style TOPMOST. Une erreur ou
des dimensions invalides masquent la fenêtre ; un retour réussi de
`SetWindowPos` seul ne suffit pas à annoncer sa disponibilité.
`dispatch_messages` borne le traitement des messages pour que le rendu ne bloque
pas le rafraîchissement, les contrôles de visibilité ou l’arrêt du présentateur.

Les tests Windows vérifient les deux modes d’entrée, la destruction, le rejet
des dimensions invalides et la reprise après une file de messages qui se
réalimente. Un test volontairement ignoré utilise le bureau interactif pour
vérifier le style TOPMOST, le hit-test, le maintien du focus et un pixel du
bureau composé :

```sh
cargo test --locked --lib --no-default-features native_window_is_topmost_hit_testable_and_painted_on_desktop -- --ignored --nocapture
```

Le [widget Drops](overlay-drops.md) partage la sélection de cible décrite
ci-dessous et conserve son rendu interactif dédié. La boussole reste retirée.

## Choisir une cible de test en debug

Les builds debug Windows proposent un sélecteur de processus dans Overlay
Editor. Les fenêtres des widgets suivent le processus choisi lorsqu’il est
au premier plan ; aucune présence du jeu n’est alors nécessaire. La cible est
temporaire, vérifiée par son instance de processus et réinitialisée au lancement.
Les builds release utilisent exclusivement la détection normale d’AION 2.
Le widget Drops propose aussi une campagne fictive temporaire pour les tests
sans donnée réelle ; son masquage ne modifie pas le catalogue partagé.

## Interface commune des widgets

`overlay::widget` fournit la configuration et le cycle de présentation communs.
Chaque widget fournit son contenu via `WidgetContent::snapshot` ; le rendu reçoit
une copie sans conserver le verrou du suivi réseau. `None` masque le widget.
`Widget::new`, `configure`, `update_content` et `show` permettent de l’initialiser,
de modifier ses réglages, de remplacer son contenu et de produire son affichage.

| Réglage | Comportement |
| --- | --- |
| `x`, `y` | Position en pixels par rapport à la zone client du jeu. |
| `width`, `height` | Largeur et hauteur maximale avant zoom, de 1 à 4096 pixels. La hauteur affichée suit le contenu jusqu’à cette limite. |
| `enabled` | Activation du widget ; avec un consommateur réseau, abonnement à ses opcodes uniquement pendant l’activation. |
| `privacy` | `Public` ou `ExcludeFromCapture`. Un widget privé reste masqué si les protections natives et la qualification de capture ne sont pas vérifiées. |
| `growth` | `TopDown` conserve le haut à `y`, `BottomUp` conserve le bas à `y`. L’ordre du contenu reste identique. |
| `zoom` | Facteur de 0,25 à 4 : `1.0` vaut 100 %. Agrandit le contenu et le fond autour de l’ancrage, sans déplacer `x` et `y`. La taille finale reste limitée à 4096 pixels par axe. |
| `opacity` | Opacité de tout le widget entre 0 et 1. |
| `background_opacity` | Opacité du fond entre 0 et 1, multipliée par l’opacité globale. Un fond à 0 conserve le contenu visible. |

Les configurations invalides sont rejetées avant modification du widget.
Sous Windows, `WidgetWindow::new` affiche automatiquement un contenu `TextFrame`
lorsque le jeu est au premier plan. `configure` applique les réglages et
`update_content` remplace le contenu. Une source personnalisée peut produire un
nouveau `TextFrame` depuis son modèle à chaque actualisation, toutes les 50 ms.
Le même moteur natif prend en charge la géométrie, le zoom, les deux opacités,
le passage des clics, le masquage et l’exclusion des captures.

```rust
use aetheris::overlay::{WidgetWindow, widget::{Growth, TextFrame, WidgetConfig}};

let widget = WidgetWindow::new(
    WidgetConfig {
        x: 20,
        y: 500,
        growth: Growth::BottomUp,
        zoom: 1.25,
        background_opacity: 0.5,
        ..WidgetConfig::default()
    },
    TextFrame { text: "Mon widget".into(), height: 40 },
)?;
widget.update_content(TextFrame { text: "Contenu actualisé".into(), height: 60 })?;
// Conserver `widget` pendant toute sa durée d’affichage.
```

Pour un widget alimenté par le réseau, `WidgetWindow::with_consumer` associe une
source de contenu à un `capture::widgets::Consumer` qui déclare ses opcodes et ses
filtres d’entités. `configure` gère alors aussi l’abonnement suivant `enabled`.
`WidgetSubscription` fournit ce même cycle aux widgets ayant un rendu spécifique. La désactivation retire l’abonnement et réinitialise le
suivi ; les livraisons déjà en attente sont ignorées. Le dernier désabonnement
libère le pipeline partagé. Détruire le widget arrête sa fenêtre et son abonnement.


## Traitement partagé

`capture::widgets` utilise le lecteur IPC de `capture::shared`, également utilisé
par Combat Debug. Les widgets partagent un réassembleur incrémental, le tramage
et la décompression, puis déclarent leurs besoins par opcode et entité.
Les annonces de découverte restent analysées sans filtre d’entité ; les retraits
et mouvements ne sont distribués que pour les identifiants suivis. Les filtres
sont réévalués entre deux messages, même dans une enveloppe compressée.

La direction serveur est attribuée à l’adresse locale connue de la capture,
sans deviner les ports. Le flux doit être synchronisé par trois ticks serveur
cohérents. Une seule connexion synchronisée alimente le monde suivi. Les corps
client chiffrés restent ignorés ; aucun filtrage ne prétend y lire les opcodes.
Combat Debug garde son analyse et sa sauvegarde explicites des preuves brutes.
Une nouvelle connexion TCP reste candidate jusqu’à cette synchronisation : son
SYN, ses erreurs, sa fermeture ou ses trous de réassemblage n’effacent pas le
monde de la connexion du jeu déjà reconnue. Après remplacement par une nouvelle
connexion reconnue, les paquets de l’ancienne connexion ne reprennent pas le suivi.

Les buffers sont bornés à huit flux, 1 Mio de tampon et d’historique par flux,
128 segments en attente et 8 Mio de décompression par alimentation, sur quatre
niveaux au maximum. Trois secondes sans progression du réassemblage en attente,
un chevauchement contradictoire, un paquet tronqué ou dix secondes de silence
du flux synchronisé invalident le suivi. Les données conservées par les consommateurs ont leurs propres limites.

La boussole reste retirée tant que sa source passive n’est pas validée.

Les fenêtres privées vérifient leur affinité et la composition DWM à chaque affichage.
La qualification reste limitée à Windows 26200.9711, OBS 33.0.1 et au style de jeu
validé par les essais de capture du 13–14 novembre 2026 ; les autres configurations
restent masquées.
