# Suwayomi Desktop

Interface native en Rust (sans web). Les extensions Mihon sont exécutées par Suwayomi-Server, lancé sans interface.

## Lancer

    cargo run --release

Il faut Rust. Sous Linux, il faut aussi OpenGL et `libxkbcommon-x11`.

- Fichiers locaux : un dossier par série, avec des sous-dossiers ou des CBZ/ZIP par chapitre.
- Extensions Mihon : installez Java 21+, téléchargez `Suwayomi-Server.jar`, indiquez son chemin dans Réglages, puis ajoutez le dépôt Keiyoushi dans Extensions.

## Pas encore fait

Filtres et préférences des sources, catégories, téléchargements, suivi (trackers), sauvegardes, images AVIF.
