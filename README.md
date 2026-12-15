# RythmoCreate

Créateur de **bandes rythmo** pour le doublage amateur — Windows & Linux, **gratuit, 100 % local, sans compte**.

- Transcription automatique des dialogues (Whisper, local, GPU NVIDIA si dispo)
- Calage mot par mot sur l'audio (alignement forcé)
- Bande dynamique : couleurs par personnage, lettres étirées sur la durée réelle, barre de synchro, bips de décompte, repères de plans
- Aperçu d'extrait puis export du film complet : **vidéo incrustée** + **bande seule avec transparence** (ProRes 4444) en une passe

Mode d'emploi : [docs/GUIDE.md](docs/GUIDE.md). Voir [docs/DESIGN.md](docs/DESIGN.md) pour l'architecture et la feuille de route, et [docs/TODO_WINDOWS_RTX.md](docs/TODO_WINDOWS_RTX.md) pour la mise en place Windows + GPU NVIDIA.

## Prérequis

- Rust stable récent (`rustup`)
- `ffmpeg` / `ffprobe` dans le PATH (ou variables `RYTHMO_FFMPEG` / `RYTHMO_FFPROBE`)

## Application

```sh
cargo run --release -p rythmo-app            # ou : rythmo-app film.mkv / rythmo-app projet.rythmo.json
```

1. **Fichier → Ouvrir une vidéo**, choisir la piste audio (VF/VO) et la langue.
2. **Analyser les dialogues** (film entier ou extrait) : transcription + calage mot par mot + plans.
3. Corriger dans la timeline : glisser un mot pour le déplacer, ses bords pour l'étirer, double-clic pour le texte,
   `1`-`9` pour attribuer une réplique à un personnage, `N` pour ajouter un mot, `Ctrl+Z` pour annuler.
4. Régler le style (vitesse, hauteur, barre de synchro, effets) et vérifier avec **Aperçu de l'extrait**
   (Maj + glisser sur la règle pour choisir l'extrait).
5. **Exporter** : vidéo incrustée et/ou bande seule transparente, film entier ou extrait.

## Ligne de commande

```sh
cargo build --release
./target/release/rythmo demo -o demo.rythmo.json
./target/release/rythmo frame demo.rythmo.json -t 5.3 -o frame.png
./target/release/rythmo export demo.rythmo.json -v film.mp4 --burned sortie.mp4 --band bande.mov --start 0 --duration 12
./target/release/rythmo analyze film.mkv -o projet.json --isolate        # ou une adresse YouTube (yt-dlp)
./target/release/rythmo import-subs film.srt -m film.mkv -o projet.json --speakers
./target/release/rythmo export-subs projet.json -o film.vtt --names
./target/release/rythmo models --download all                            # tout préparer pour le hors-ligne
```

## Paquet Linux (AppImage)

```sh
packaging/linux/build-appimage.sh          # ajoute --cuda pour une version GPU NVIDIA
```

Le script télécharge dans `target/packaging-cache` un ffmpeg statique, yt-dlp et appimagetool, puis produit
`target/RythmoCreate-x86_64.AppImage` (application ; `./RythmoCreate-x86_64.AppImage cli …` pour la ligne de commande).
Détails des composants tiers : [packaging/THIRD_PARTY.md](packaging/THIRD_PARTY.md).

## Licence

Code : MIT. Polices IBM Plex et Lilita One : SIL Open Font License (voir `assets/fonts`).
