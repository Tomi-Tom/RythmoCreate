# RythmoCreate

Créateur de **bandes rythmo** pour le doublage amateur — Windows & Linux, **gratuit, 100 % local, sans compte**.

- Transcription automatique des dialogues (Whisper, local, GPU NVIDIA si dispo)
- Calage mot par mot sur l'audio (alignement forcé)
- Bande dynamique : couleurs par personnage, lettres étirées sur la durée réelle, barre de synchro, bips de décompte, repères de plans
- Aperçu d'extrait puis export du film complet : **vidéo incrustée** + **bande seule avec transparence** (ProRes 4444) en une passe

Voir [docs/DESIGN.md](docs/DESIGN.md) pour l'architecture et la feuille de route, et [docs/TODO_WINDOWS_RTX.md](docs/TODO_WINDOWS_RTX.md) pour la mise en place Windows + GPU NVIDIA.

## Prérequis

- Rust stable récent (`rustup`)
- `ffmpeg` / `ffprobe` dans le PATH (ou variables `RYTHMO_FFMPEG` / `RYTHMO_FFPROBE`)

## Essai rapide

```sh
cargo build --release
./target/release/rythmo demo -o demo.rythmo.json
./target/release/rythmo frame demo.rythmo.json -t 5.3 -o frame.png
./target/release/rythmo export demo.rythmo.json -v film.mp4 --burned sortie.mp4 --band bande.mov --start 0 --duration 12
```

## Licence

Code : MIT. Police Lilita One : SIL Open Font License (voir `assets/fonts`).
