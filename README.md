# OrbitWeave

Lanceur radial pour Windows 10 et 11 : une roue posée sur le bureau, avec tes applis, sites, dossiers et enchaînements d'actions rangés en sections.

La version 2 est réécrite en Rust : elle s'ouvre plus vite et prend beaucoup moins de place et de mémoire que la version 1.

## Installer

1. Télécharge **OrbitWeave-…-Setup.exe** dans la [dernière version](https://github.com/gfloxe/OrbitWeave/releases/latest).
2. Lance-le. Pas besoin de droits administrateur, ni d'autre chose à installer.
3. La roue apparaît sur le bureau. Elle peut se lancer avec Windows (case cochée par défaut).

Depuis la version 1, tes boutons, profils et réglages sont repris. Seuls les thèmes disparaissent : il n'y a plus qu'un style.

Windows SmartScreen peut afficher « Windows a protégé votre ordinateur » : l'installateur n'est pas signé. Clique sur « Informations complémentaires », puis « Exécuter quand même ».

## Mises à jour

OrbitWeave regarde au démarrage, puis toutes les 6 heures, si une version plus récente est publiée ici. Quand c'est le cas, **Plus de réglages → Réglages → Mettre à jour** la télécharge, vérifie son empreinte, l'installe et relance la roue.

## Utilisation

- **Ouvrir une section** : la survoler (ou cliquer, selon le réglage), puis cliquer sur un bouton.
- **Rond du milieu** : clic pour replier ou redéployer la roue ; clic droit pour la modifier, ouvrir les réglages ou quitter.
- **Mode Modifier** : déplacer, ajouter ou retirer des boutons, des colonnes et des sections.
- **Glisser un fichier, une appli ou un lien** sur un bouton le remplace ou l'ajoute ; dans le vide, il crée un bouton.
- **Raccourci** : Ctrl + Alt + W par défaut, modifiable dans les réglages.
- **Icône près de l'horloge** : réglages rapides, et **Plus de réglages** pour le panneau complet (boutons, icônes, profils, export et import).

Si la roue ne s'ouvre plus correctement, garde Maj enfoncée en la lançant : elle démarre avec l'interface d'origine.

Les données sont dans `%APPDATA%\OrbitWeave`.

## Construire depuis le code

Il faut [Rust](https://rustup.rs) et, pour l'installateur, [Inno Setup 6](https://jrsoftware.org/isinfo.php).

```powershell
cargo test
cargo build --release
pwsh installer/construire.ps1
```

Seule la version installée se met à jour toute seule. Les licences des bibliothèques utilisées sont dans `LICENCES.txt`.
