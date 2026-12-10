# Consignes pour les agents

## ADR et cohérence de la spécification

Avant toute modification de la logique du projet (comportement métier, interface,
architecture, persistance, protocole, installation ou mise à jour) :

1. Lire tous les ADR de `docs/adr/`, en tenant compte de leur statut et des
   amendements ou remplacements explicitement indiqués.
2. Lire les spécifications liées par les ADR concernés et les définitions
   pertinentes de `GLOSSARY.md`. Identifier les décisions et invariants que la
   modification doit respecter avant de modifier le code.
3. Vérifier que le changement demandé est compatible avec ces décisions. Si la
   demande implique une évolution, documenter cette évolution avant de
   l'implémenter. Si des sources se contredisent sans amendement explicite et que
   la demande ne permet pas de trancher, demander une clarification.

Les ADR constituent la référence des décisions du projet. Le code existant ne
justifie pas à lui seul une dérogation à une décision documentée.

Pour chaque modification de logique :

- Rattacher le changement aux ADR et spécifications concernés dans le compte
  rendu ; pour un nouveau domaine sans ADR, le signaler et documenter les
  nouvelles décisions structurantes.
- Amender l'ADR concerné pour une évolution de sa décision ; créer un nouvel ADR
  pour une nouvelle décision structurante ou le remplacement d'une décision.
  Conserver le contexte, la justification et les conséquences, et expliciter les
  liens de remplacement pour préserver l'historique.
- Mettre à jour les spécifications liées, le `README.md` et `GLOSSARY.md` lorsque
  le comportement ou les termes qu'ils décrivent changent. Une correction qui
  rétablit un comportement déjà spécifié ne nécessite pas un nouvel ADR.
- Livrer le code et sa documentation ensemble. Vérifier avant de terminer que
  chaque changement de comportement est couvert par la spécification et que les
  vérifications pertinentes confirment les invariants documentés. Indiquer les
  validations effectuées et celles restant à faire.

## Tests utilisateurs sous Windows

Lorsqu'une validation par l'utilisateur est nécessaire, préparer la build Windows
avec l'une des commandes suivantes, depuis le checkout contenant les changements.
Utiliser `--profiling` pour mesurer les performances et `--debug` pour les essais
fonctionnels et le diagnostic.

Avant d'exécuter la chaîne, vérifier que les chemins absolus de la source
`./target/windows/<profil>` et de la destination
`~/projects/aetheris/target/windows/<profil>` sont distincts. S'ils désignent le
même dossier, exécuter uniquement la compilation : la build est déjà à
destination et le `rm -rf` la supprimerait.

Profiling :

```sh
./build-windows.sh --profiling && rm -rf ~/projects/aetheris/target/windows/profiling && mv -fv ./target/windows/profiling ~/projects/aetheris/target/windows/
```

Debug :

```sh
./build-windows.sh --debug && rm -rf ~/projects/aetheris/target/windows/debug && mv -fv ./target/windows/debug ~/projects/aetheris/target/windows/
```

Une compilation réussie prépare le test utilisateur ; elle ne constitue pas une
validation en conditions réelles. Rapporter séparément les résultats des tests
automatisés et ceux des essais réellement effectués par l'utilisateur.

## Git

- Utiliser Conventional Commits : `<type>(<scope optionnel>): <sujet>`.
- Préférer `feat`, `fix`, `docs`, `refactor`, `test`, `chore`, `style`, `ci`, `build`.
- Garder un sujet concis et impératif et des commits atomiques, avec un seul
  changement cohérent par commit.
- Inspecter `git diff` et `git status` avant chaque commit.
- Omettre toute attribution à une IA ou mention de génération automatique dans
  les messages de commit.
