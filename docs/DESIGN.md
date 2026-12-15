# RythmoCreate — Design

Logiciel de bureau **Windows / Linux**, **gratuit, 100 % local, sans compte ni crédits**,
qui génère des **bandes rythmo** pour des films complets (doublage amateur, qualité soignée).

## Objectifs

1. Extraire **tous les dialogues** d'un film (VF d'abord, VO ensuite) par reconnaissance vocale locale.
2. Caler **chaque mot** (début + durée) sur l'audio, le plus précisément possible.
3. Éditer / corriger (texte, timing, personnages) dans une timeline.
4. Prévisualiser un extrait en temps réel avec les options (vitesse de défilement, style…).
5. Exporter le film complet : **vidéo avec bande incrustée** et **bande seule (alpha)** en une passe.

Non-objectifs (v1) : adaptation/traduction automatique VO→VF, collaboration en ligne.

## Pipeline d'analyse

```
film.mkv ──ffmpeg──▶ audio 16 kHz mono (piste choisie : VF ou VO)
   │
   ├─▶ VAD (Silero, ONNX)          → zones de parole (évite les hallucinations dans les silences)
   ├─▶ [option] séparation voix (MDX-Net ONNX) → voix isolée de la musique / bruitages
   ├─▶ ASR Whisper (whisper.cpp via whisper-rs, CUDA si dispo) → segments + mots (timestamps DTW)
   ├─▶ Alignement forcé CTC (wav2vec2 ONNX, Viterbi en Rust) → bornes par mot ~20-50 ms
   └─▶ Locuteurs : embeddings voix + clustering → « Voix 1, Voix 2… » renommables
                                   ▼
                         projet .rythmo (JSON)
```

- Modèles téléchargés **une seule fois** depuis Hugging Face (public, sans compte) dans le cache local, puis hors ligne.
- GPU : build `--features cuda` (RTX 5070 / Blackwell → CUDA ≥ 12.8). CPU sinon.
- Entrée alternative : importer un `.srt` existant → texte fiable, seul l'alignement est calculé.

## Modèle de données (`rythmo-core`)

```
Project { media, audio_track, language, fps, speakers[], lines[], cuts[], style }
Line    { id, speaker_id, words[] }
Word    { text, start, end }            // secondes (f64)
Cut     { time }                        // changements de plan (détection ffmpeg scdet)
```

Toute la timeline est en secondes ; le rendu est **une fonction pure `render(project, style, t) -> image`**,
ce qui garantit aperçu == export.

## Rendu de la bande (`rythmo-render`)

- `tiny-skia` (raster CPU) + `ab_glyph` (police).
- La bande défile de droite à gauche à `pixels_per_second` (option « vitesse »).
- Le texte de chaque mot est **étiré horizontalement** pour occuper exactement sa durée → le mot passe sous la
  barre de synchro pile au moment où il est prononcé.
- Style « dynamique / fun » : une piste colorée par personnage, mots en pastilles arrondies, barre de synchro
  lumineuse, mot courant qui « pulse », repères de changements de plan, compte à rebours avant une réplique.

## Export

- Une seule passe de rendu des images de bande (RGBA) envoyées à ffmpeg :
  - **incrustée** : `overlay` sur la vidéo source → H.264 (NVENC si dispo, sinon x264), audio copié ;
  - **bande seule** : ProRes 4444 avec alpha (`.mov`) pour un logiciel de montage.
- Les deux sorties partagent le rendu → coût supplémentaire faible (encodage seulement).

## Architecture (workspace Cargo)

| crate            | rôle                                                  |
|------------------|-------------------------------------------------------|
| `rythmo-core`    | modèle de projet, (dé)sérialisation, utilitaires temps |
| `rythmo-render`  | rendu de la bande (pur, déterministe)                  |
| `rythmo-engine`  | ffmpeg, VAD, ASR, alignement, locuteurs, export        |
| `rythmo-cli`     | pipeline sans interface (tests, batch)                 |
| `rythmo-app`     | interface `egui` : lecteur, timeline, options, export  |

ffmpeg est appelé en sous-processus (binaire fourni avec l'installeur Windows).

## Jalons

1. **M1** — core + rendu + CLI : à partir d'un JSON de mots, produire un extrait vidéo avec bande. ✅ visé d'abord
2. **M2** — ASR Whisper + VAD → projet JSON à partir d'un film.
3. **M3** — alignement forcé CTC (précision mot) + détection des plans.
4. **M4** — application egui : lecture, timeline éditable, options, aperçu.
5. **M5** — export complet (2 sorties), locuteurs, séparation voix, packaging Windows/Linux.
