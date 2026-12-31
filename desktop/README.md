# Suwayomi Desktop

Interface native en Rust (sans web). Les extensions Mihon sont exécutées par Suwayomi-Server, lancé sans interface.

## Windows

Téléchargez `Suwayomi-Windows` (onglet **Actions** du dépôt GitHub, « Desktop Windows package », section Artifacts), décompressez tout, puis lancez `Suwayomi.exe`. Java et le moteur sont inclus.

Au premier lancement : ouvrez **Extensions**, cliquez sur **Ajouter** (dépôt Keiyoushi), puis installez vos sources.

## Depuis les sources

    cargo run --release

Il faut Rust. Sous Linux, il faut aussi OpenGL et `libxkbcommon-x11`, plus Java 21 et `Suwayomi-Server.jar` pour les extensions (chemin dans Réglages).

- Fichiers locaux : un dossier par série, avec des sous-dossiers ou des CBZ/ZIP par chapitre.
- Clic droit sur un chapitre : lu, marque-page, téléchargement. Sur une catégorie : supprimer. Sur un champ : coller, copier.
- Lecteur : flèches ou Espace, Ctrl + molette pour zoomer, F pour le plein écran, Échap pour fermer.
- En cas de plantage, envoyez `%APPDATA%\suwayomi-desktop\crash.log`.

## Pas encore fait

Suivi (MyAnimeList, AniList…), qui demande une connexion par navigateur, et images AVIF.
